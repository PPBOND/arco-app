//! Takes a file of a project from the computer to the phone, piece by piece. A child of `session`,
//! like `session_work.rs`. The host checks the file with every piece and refuses to go on once it
//! changed, so what arrives is one version of it.

use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};

use arco_proto::rpc::{WorkspaceDownloadParams, WorkspaceDownloadResult};

use super::*;
use crate::workbench::{WorkKind, WorkReply};

/// More than a phone should fetch over a mobile network by accident.
pub const MAX_DOWNLOAD: u64 = 200 << 20;
/// Another app may still read a file that was shared with it.
const KEPT: Duration = Duration::from_secs(24 * 3600);

/// A file on its way.
#[derive(Debug)]
pub struct Download {
    pub name: String,
    pub done: u64,
    /// Known with the first piece.
    pub size: Option<u64>,
    cwd: String,
    path: String,
    snapshot: Option<String>,
    place: PathBuf,
    file: File,
    generation: u64,
}

/// What a reply of this module answers.
#[derive(Debug, Clone)]
pub(super) struct DownloadPending {
    generation: u64,
}

/// A name for the file of `path` that every system accepts.
pub fn file_name(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    let name: String = name
        .chars()
        .map(|ch| match ch {
            ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            ch if ch.is_control() => '_',
            ch => ch,
        })
        .collect();
    match name.trim() {
        "" | "." | ".." => "file".to_owned(),
        name => name.to_owned(),
    }
}

/// Makes the folder that holds what is handed to other apps, and clears what nobody reads any more.
pub fn exchange_folder(folder: &Path) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    let old = |file: &fs::DirEntry| {
        let changed = file.metadata().and_then(|data| data.modified()).ok()?;
        SystemTime::now().duration_since(changed).ok()
    };
    for file in fs::read_dir(folder)?.flatten() {
        if old(&file).is_some_and(|age| age > KEPT) {
            let _ = fs::remove_file(file.path());
        }
    }
    Ok(())
}

impl Session {
    /// Fetches the file at `path` of the project `cwd` into `folder`. One at a time.
    pub fn download_file(&mut self, cwd: &str, path: &str, folder: &Path) -> Result<(), Refusal> {
        self.ready()?;
        if self.download.is_some() {
            return Err(Refusal::Busy);
        }
        let name = file_name(path);
        let place = folder.join(&name);
        let file = match exchange_folder(folder).and_then(|()| File::create(&place)) {
            Ok(file) => file,
            Err(error) => {
                self.downloaded = Some(Err(error.to_string()));
                self.touch();
                return Ok(());
            }
        };
        self.download_generation += 1;
        self.download = Some(Download {
            name,
            done: 0,
            size: None,
            cwd: cwd.to_owned(),
            path: path.to_owned(),
            snapshot: None,
            place,
            file,
            generation: self.download_generation,
        });
        self.ask_piece();
        Ok(())
    }

    fn ask_piece(&mut self) {
        let Some(download) = &self.download else {
            return;
        };
        let params = WorkspaceDownloadParams {
            cwd: download.cwd.clone(),
            path: download.path.clone(),
            offset: download.done,
            snapshot: download.snapshot.clone(),
        };
        let pending = DownloadPending {
            generation: download.generation,
        };
        self.request(
            "workspace.downloadFile",
            &params,
            ReplyKind::Work(WorkKind::Download),
            Pending::Download(pending),
        );
        self.touch();
    }

    /// The file that arrived since the last call, or why it did not.
    pub fn take_downloaded(&mut self) -> Option<Result<PathBuf, String>> {
        self.downloaded.take()
    }

    pub(super) fn on_piece(&mut self, pending: DownloadPending, result: Result<Reply, Failure>) {
        let current = self.download.as_ref().map(|download| download.generation);
        if current != Some(pending.generation) {
            return;
        }
        let piece = match result {
            Ok(Reply::Work(reply)) => match *reply {
                WorkReply::Download(piece) => self.keep_piece(&piece),
                _ => Err(Failure::Malformed("download".into()).to_string()),
            },
            Ok(_) => Err(Failure::Malformed("download".into()).to_string()),
            Err(failure) => Err(failure.to_string()),
        };
        match piece {
            Ok(false) => self.ask_piece(),
            Ok(true) => {
                let place = self.download.take().map(|download| download.place);
                self.downloaded = place.map(Ok);
            }
            Err(reason) => {
                if let Some(download) = self.download.take() {
                    let _ = fs::remove_file(&download.place);
                }
                self.downloaded = Some(Err(reason));
            }
        }
    }

    /// Writes a piece down. True once the file is whole.
    fn keep_piece(&mut self, piece: &WorkspaceDownloadResult) -> Result<bool, String> {
        let Some(download) = self.download.as_mut() else {
            return Ok(true);
        };
        if piece.size_bytes > MAX_DOWNLOAD {
            return Err(trf!(
                "文件有 {} MB，超过了手机一次能取的 {} MB。",
                "The file has {} MB, more than the {} MB the phone takes at once.",
                piece.size_bytes >> 20,
                MAX_DOWNLOAD >> 20
            ));
        }
        let bytes = BASE64_STANDARD
            .decode(&piece.base64)
            .map_err(|error| error.to_string())?;
        let done = download.done + bytes.len() as u64;
        // A piece without a byte would be asked for again and again.
        let whole = done == piece.size_bytes;
        if piece.offset != download.done
            || done > piece.size_bytes
            || download.size.is_some_and(|size| size != piece.size_bytes)
            || download
                .snapshot
                .as_ref()
                .is_some_and(|snapshot| snapshot != &piece.snapshot)
            || (bytes.is_empty() && !whole)
        {
            return Err(Failure::Malformed("offset".into()).to_string());
        }
        download
            .file
            .write_all(&bytes)
            .map_err(|error| error.to_string())?;
        download.done = done;
        download.size = Some(piece.size_bytes);
        download.snapshot = Some(piece.snapshot.clone());
        Ok(whole)
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::ready, *};

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let folder = format!("arco-download-{name}-{}", std::process::id());
            let folder = std::env::temp_dir().join(folder);
            let _ = fs::remove_dir_all(&folder);
            Self(folder)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn asked(session: &mut Session) -> (u64, WorkspaceDownloadParams) {
        let mut requests = session.take_outbox();
        requests.retain(|request| request.method == "workspace.downloadFile");
        assert_eq!(requests.len(), 1);
        let request = requests.remove(0);
        (request.id, serde_json::from_value(request.params).unwrap())
    }

    fn piece(session: &mut Session, id: u64, offset: u64, size: u64, bytes: &[u8]) {
        let piece = WorkspaceDownloadResult {
            snapshot: "s1".into(),
            offset,
            size_bytes: size,
            base64: BASE64_STANDARD.encode(bytes),
        };
        session.on_net(NetEvent::Reply {
            id,
            result: Ok(Reply::Work(Box::new(WorkReply::Download(piece)))),
        });
    }

    #[test]
    fn a_file_arrives_in_pieces_of_one_version() {
        let folder = Folder::new("pieces");
        let mut session = ready();
        session.take_outbox();
        session
            .download_file("/w", "target/app.log", &folder.0)
            .unwrap();
        assert_eq!(
            session.download_file("/w", "other", &folder.0),
            Err(Refusal::Busy)
        );
        let (id, params) = asked(&mut session);
        assert_eq!((params.offset, params.snapshot), (0, None));
        piece(&mut session, id, 0, 8, b"hello");
        let download = session.download.as_ref().unwrap();
        assert_eq!((download.done, download.size), (5, Some(8)));
        assert!(session.take_downloaded().is_none());
        let (id, params) = asked(&mut session);
        assert_eq!((params.offset, params.snapshot.as_deref()), (5, Some("s1")));
        piece(&mut session, id, 5, 8, b" me");
        let file = session.take_downloaded().unwrap().unwrap();
        assert_eq!(file, folder.0.join("app.log"));
        assert_eq!(fs::read(file).unwrap(), b"hello me");
        assert!(session.download.is_none());
    }

    #[test]
    fn a_broken_or_huge_file_leaves_nothing_behind() {
        let folder = Folder::new("broken");
        let mut session = ready();
        for (offset, size, bytes) in [
            (3, 8, &b"abc"[..]),
            (0, 8, b""),
            (0, MAX_DOWNLOAD + 1, b"a"),
            (0, 2, b"abc"),
        ] {
            session.take_outbox();
            session.download_file("/w", "a.bin", &folder.0).unwrap();
            let (id, _) = asked(&mut session);
            piece(&mut session, id, offset, size, bytes);
            assert!(session.take_downloaded().unwrap().is_err());
            assert!(!folder.0.join("a.bin").exists());
        }
        session.download_file("/w", "a.bin", &folder.0).unwrap();
        let (id, _) = asked(&mut session);
        piece(&mut session, id, 0, 8, b"abc");
        let (id, _) = asked(&mut session);
        piece(&mut session, id, 3, 6, b"def");
        assert!(session.take_downloaded().unwrap().is_err());
        assert!(!folder.0.join("a.bin").exists());
        // The host lost the connection, or the file changed on it.
        session.take_outbox();
        session.download_file("/w", "a.bin", &folder.0).unwrap();
        let (id, _) = asked(&mut session);
        session.on_net(NetEvent::Reply {
            id,
            result: Err(Failure::Disconnected),
        });
        assert!(session.take_downloaded().unwrap().is_err());
        // An empty file is whole at once.
        session.take_outbox();
        session.download_file("/w", "empty", &folder.0).unwrap();
        let (id, _) = asked(&mut session);
        piece(&mut session, id, 0, 0, b"");
        assert!(session.take_downloaded().unwrap().unwrap().is_file());
    }

    #[test]
    fn names_fit_every_system_and_stay_in_their_folder() {
        for (path, name) in [
            ("src/app.rs", "app.rs"),
            ("C:\\work\\日志.txt", "日志.txt"),
            (".gitignore", ".gitignore"),
            ("a/what?.md", "what_.md"),
            ("a/..", "file"),
            ("", "file"),
        ] {
            assert_eq!(file_name(path), name);
        }
    }
}
