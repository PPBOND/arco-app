//! Drafts and send receipts of one host on disk.
//!
//! The file is the write-ahead record of every submit: the app hands a message to the connection
//! only after its `clientMessageId`, target and content are saved, so after a crash or a cold start
//! the phone can still ask the host about it instead of sending it twice. Each save replaces the
//! whole file atomically, and a file that cannot be read is set aside rather than overwritten.

use std::{
    collections::BTreeMap,
    fs, io,
    path::{Path, PathBuf},
};

use crate::session::Draft;

pub struct DraftStore {
    path: PathBuf,
}

impl DraftStore {
    /// The drafts of host `host_id` in the app's private directory `dir`.
    pub fn new(dir: &Path, host_id: &str) -> Self {
        Self {
            path: dir.join(format!("drafts-{host_id}.json")),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Reads the saved drafts, with a message when the file could not be used. An unreadable file
    /// is renamed to `*.unreadable` first, so the next save cannot overwrite what is left of it.
    pub fn load(&self) -> (BTreeMap<String, Draft>, Option<String>) {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Default::default(),
            Err(error) => {
                return (
                    BTreeMap::new(),
                    Some(format!("Could not read the saved drafts: {error}")),
                );
            }
        };
        match serde_json::from_slice(&bytes) {
            Ok(drafts) => (drafts, None),
            Err(error) => {
                let kept = self.path.with_extension("json.unreadable");
                let problem = match fs::rename(&self.path, &kept) {
                    Ok(()) => format!(
                        "The saved drafts were unreadable ({error}) and were kept as {}.",
                        kept.display()
                    ),
                    Err(rename) => {
                        format!("The saved drafts were unreadable ({error}): {rename}")
                    }
                };
                (BTreeMap::new(), Some(problem))
            }
        }
    }

    /// Replaces the file with `drafts`, or removes it when there are none. With `durable` the
    /// data reaches storage before the old file is replaced; receipts of new submits need that,
    /// plain typing does not.
    pub fn save(&self, drafts: &BTreeMap<String, Draft>, durable: bool) -> io::Result<()> {
        if drafts.is_empty() {
            return match fs::remove_file(&self.path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
                _ => Ok(()),
            };
        }
        let bytes = serde_json::to_vec(drafts).map_err(io::Error::other)?;
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let staging = self.path.with_extension("json.tmp");
        {
            let mut file = fs::File::create(&staging)?;
            io::Write::write_all(&mut file, &bytes)?;
            if durable {
                file.sync_all()?;
            }
        }
        fs::rename(&staging, &self.path)
    }

    /// Deletes the drafts of a host that was removed.
    pub fn remove(&self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drafts(text: &str) -> BTreeMap<String, Draft> {
        BTreeMap::from([(
            "fake:a".to_owned(),
            Draft {
                text: text.into(),
                ..Default::default()
            },
        )])
    }

    #[test]
    fn drafts_round_trip_and_an_empty_set_removes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let store = DraftStore::new(dir.path(), "abc");
        assert_eq!(store.load(), (BTreeMap::new(), None));
        store.save(&drafts("Hello"), true).unwrap();
        assert_eq!(store.load(), (drafts("Hello"), None));
        assert!(!store.path().with_extension("json.tmp").exists());
        store.save(&BTreeMap::new(), false).unwrap();
        assert!(!store.path().exists());
        store.remove().unwrap();
    }

    #[test]
    fn an_unreadable_file_is_kept_aside_and_reported() {
        let dir = tempfile::tempdir().unwrap();
        let store = DraftStore::new(dir.path(), "abc");
        fs::write(store.path(), b"{\"fake:a\": {\"text\": \"cut off").unwrap();
        let (loaded, problem) = store.load();
        assert!(loaded.is_empty());
        assert!(problem.unwrap().contains("unreadable"));
        let kept = store.path().with_extension("json.unreadable");
        assert_eq!(fs::read(&kept).unwrap(), b"{\"fake:a\": {\"text\": \"cut off");
        // Saving again leaves the damaged copy alone.
        store.save(&drafts("New"), false).unwrap();
        assert!(kept.exists());
        assert_eq!(store.load().0, drafts("New"));
    }

    #[test]
    fn a_failed_save_reports_the_error() {
        let dir = tempfile::tempdir().unwrap();
        // A directory where the staging file should go makes the write fail.
        let store = DraftStore::new(dir.path(), "abc");
        fs::create_dir_all(store.path().with_extension("json.tmp")).unwrap();
        assert!(store.save(&drafts("Lost?"), true).is_err());
        assert!(!store.path().exists());
    }
}
