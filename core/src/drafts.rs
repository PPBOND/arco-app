//! Drafts and send receipts of one host on disk.
//!
//! The drafts file is the write-ahead record of every submit: the app hands a message to the
//! connection only after its `clientMessageId`, target and content are saved, so after a crash or a
//! cold start the phone can still ask the host about it instead of sending it twice. In the same
//! way an edit from a message (`threads.rollback`) and a queued message taken back
//! (`threads.editQueued`) leave only once the message is saved on its way back into its draft, so
//! what the host takes out of the conversation is never held in memory alone. Each save replaces
//! the whole file atomically, and a file that cannot be read is set aside rather than overwritten.
//!
//! Phone images stay out of that file. Each one is written once, under its ID, into a folder
//! beside it, and the drafts file only names it, so typing in a draft with images rewrites a few
//! kilobytes. An image file is written before the drafts file refers to it and deleted only after
//! no saved draft refers to it any more, so a crash at any point leaves every reference readable.

use std::{
    collections::{BTreeMap, HashSet},
    fs, io,
    path::{Path, PathBuf},
};

use serde::Deserialize;

use crate::{
    session::{Delivery, Draft, DraftImage, Target},
    trf,
};

/// A draft as saved. Up to 0.1.2 a message on its way stayed in the composer, locked until the
/// host confirmed it, and `attempt` held its receipt beside it.
#[derive(Deserialize)]
struct Saved {
    #[serde(flatten)]
    draft: Draft,
    #[serde(default)]
    attempt: Option<Receipt>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Receipt {
    client_message_id: String,
    target: Target,
    delivery: Delivery,
}

impl From<Saved> for Draft {
    fn from(saved: Saved) -> Self {
        let Saved { mut draft, attempt } = saved;
        if let Some(receipt) = attempt.filter(|_| draft.attempt.is_none()) {
            let sent = draft.hand_over(receipt.target);
            sent.client_message_id = receipt.client_message_id;
            sent.delivery = receipt.delivery;
        }
        draft
    }
}

pub struct DraftStore {
    path: PathBuf,
    images: PathBuf,
    /// Image IDs with a file on disk.
    stored: HashSet<String>,
    /// Image files known to have reached storage.
    synced: HashSet<String>,
    /// Why the saved drafts could not be read, while they could not. Until they are read in
    /// full nothing on disk is replaced or deleted: a file that is only busy for a moment, or a
    /// picture that cannot be opened right now, must not be taken for an empty set.
    held: Option<String>,
}

impl DraftStore {
    /// The drafts of host `host_id` in the app's private directory `dir`.
    pub fn new(dir: &Path, host_id: &str) -> Self {
        Self {
            path: dir.join(format!("drafts-{host_id}.json")),
            images: dir.join(format!("drafts-{host_id}.images")),
            stored: HashSet::new(),
            synced: HashSet::new(),
            held: None,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The saved drafts could not be read yet, so saving waits (see [`Self::reload`]).
    pub fn is_held(&self) -> bool {
        self.held.is_some()
    }

    /// Reads the saved drafts, with a message when something could not be used. A file that is
    /// not valid JSON is renamed to `*.unreadable`, its pictures' folder beside it, so the next
    /// save cannot overwrite what is left of them. Images whose file is gone are left out, and
    /// image files no draft names are deleted. A file or a picture that exists but cannot be
    /// read holds the store: nothing is cleaned up and [`Self::save`] refuses until
    /// [`Self::reload`] reads everything.
    pub fn load(&mut self) -> (BTreeMap<String, Draft>, Option<String>) {
        self.held = None;
        let (mut drafts, mut problem) = self.read_drafts();
        let mut missing = 0;
        let mut unreadable = None;
        let mut read = |image: &mut DraftImage| match self.read_image(&image.id) {
            Ok(data) => {
                image.data = data.into();
                true
            }
            Err(error) => {
                if error.kind() == io::ErrorKind::NotFound {
                    missing += 1;
                } else {
                    unreadable.get_or_insert(error.to_string());
                }
                false
            }
        };
        for draft in drafts.values_mut() {
            draft.images.retain_mut(&mut read);
            for back in &mut draft.returning {
                back.images.retain_mut(&mut read);
            }
            if let Some(sent) = &mut draft.attempt {
                sent.images.retain_mut(&mut read);
            }
        }
        if let Some(error) = unreadable
            && self.held.is_none()
        {
            self.held = Some(error.clone());
            problem = Some(trf!(
                "保存的草稿里有图片暂时读不到：{error}。能读到之前，这台手机不会改写保存的草稿。",
                "Some pictures of the saved drafts cannot be read right now: {error}. This phone changes nothing on disk until it can read them."
            ));
        }
        if missing > 0 && problem.is_none() {
            problem = Some(trf!(
                "保存的草稿里有 {missing} 张图片无法读取，已略去。",
                "{missing} attached image(s) of the saved drafts could not be read and were left out."
            ));
        }
        if self.held.is_none() {
            self.stored = referenced(&drafts);
            self.synced.clear();
            self.delete_unreferenced_files();
        }
        (drafts, problem)
    }

    /// Reads the saved drafts again while the store is held. Returns them, as [`Self::load`]
    /// does, once everything could be read; saving works again from then on.
    pub fn reload(&mut self) -> Option<(BTreeMap<String, Draft>, Option<String>)> {
        self.held.as_ref()?;
        let loaded = self.load();
        self.held.is_none().then_some(loaded)
    }

    fn read_drafts(&mut self) -> (BTreeMap<String, Draft>, Option<String>) {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Default::default(),
            Err(error) => {
                self.held = Some(error.to_string());
                return (
                    BTreeMap::new(),
                    Some(trf!(
                        "无法读取保存的草稿：{error}。能读到之前，这台手机不会改写它们。",
                        "Could not read the saved drafts: {error}. This phone changes nothing on disk until it can read them."
                    )),
                );
            }
        };
        match serde_json::from_slice::<BTreeMap<String, Saved>>(&bytes) {
            Ok(saved) => (
                saved.into_iter().map(|(key, saved)| (key, saved.into())).collect(),
                None,
            ),
            Err(error) => {
                let problem = match self.keep_aside() {
                    Ok(kept) => trf!(
                        "保存的草稿无法识别（{error}），已另存为 {}。",
                        "The saved drafts were unreadable ({error}) and were kept as {}.",
                        kept.display()
                    ),
                    Err(rename) => {
                        self.held = Some(rename.to_string());
                        trf!(
                            "保存的草稿无法识别（{error}），也没能另存：{rename}。这台手机不会改写它们。",
                            "The saved drafts were unreadable ({error}) and could not be kept aside: {rename}. This phone changes nothing on disk."
                        )
                    }
                };
                (BTreeMap::new(), Some(problem))
            }
        }
    }

    /// Moves an unreadable drafts file and its pictures' folder aside, as a pair under one
    /// unused name, so that neither the next save nor the clean-up after it touches them and an
    /// earlier pair stays as it was. The pictures go first and come back if the file cannot
    /// follow them: nothing is left half moved. Returns where the file went.
    fn keep_aside(&self) -> io::Result<PathBuf> {
        let mut tries = 1;
        let (kept, folder) = loop {
            let suffix = if tries == 1 {
                "unreadable".to_owned()
            } else {
                format!("unreadable-{tries}")
            };
            let kept = self.path.with_extension(format!("json.{suffix}"));
            let folder = self.images.with_extension(format!("images.{suffix}"));
            if !kept.exists() && !folder.exists() {
                break (kept, folder);
            }
            tries += 1;
        };
        let moved = match fs::rename(&self.images, &folder) {
            Ok(()) => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(error),
        };
        if let Err(error) = fs::rename(&self.path, &kept) {
            if moved {
                let _ = fs::rename(&folder, &self.images);
            }
            return Err(error);
        }
        Ok(kept)
    }

    fn read_image(&self, id: &str) -> io::Result<String> {
        if !is_image_id(id) {
            return Err(io::Error::new(io::ErrorKind::NotFound, "invalid image id"));
        }
        fs::read_to_string(self.images.join(id))
    }

    /// Replaces the drafts file with `drafts`, or removes it when there are none. With `durable`
    /// the data, images included, reaches storage before the old file is replaced; receipts of
    /// new submits need that, plain typing does not.
    pub fn save(&mut self, drafts: &BTreeMap<String, Draft>, durable: bool) -> io::Result<()> {
        if let Some(reason) = &self.held {
            return Err(io::Error::other(trf!(
                "保存的草稿还读不到（{reason}）",
                "the saved drafts cannot be read yet ({reason})"
            )));
        }
        for image in drafts.values().flat_map(draft_images) {
            self.keep_image(&image.id, &image.data, durable)?;
        }
        if drafts.is_empty() {
            match fs::remove_file(&self.path) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        } else {
            let bytes = serde_json::to_vec(drafts).map_err(io::Error::other)?;
            write_atomically(&self.path, &bytes, durable)?;
        }
        let keep = referenced(drafts);
        self.stored.retain(|id| keep.contains(id));
        self.synced.retain(|id| keep.contains(id));
        self.delete_unreferenced_files();
        Ok(())
    }

    /// Writes an image file the first time its ID is saved, and flushes it to storage once
    /// when a durable save needs it.
    fn keep_image(&mut self, id: &str, data: &str, durable: bool) -> io::Result<()> {
        if !is_image_id(id) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "invalid image id"));
        }
        let path = self.images.join(id);
        if !self.stored.contains(id) {
            fs::create_dir_all(&self.images)?;
            write_atomically(&path, data.as_bytes(), durable)?;
            self.stored.insert(id.to_owned());
            if durable {
                self.synced.insert(id.to_owned());
            }
        } else if durable && !self.synced.contains(id) {
            // Windows flushes only through a handle that may write; this one truncates nothing.
            fs::OpenOptions::new().write(true).open(&path)?.sync_all()?;
            self.synced.insert(id.to_owned());
        }
        Ok(())
    }

    /// Deletes image files that no saved draft names. A file that cannot be deleted now is
    /// tried again on the next load.
    fn delete_unreferenced_files(&self) {
        let Ok(entries) = fs::read_dir(&self.images) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            if !name.to_str().is_some_and(|id| self.stored.contains(id)) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }

    /// Deletes the drafts and images of a host that was removed.
    pub fn remove(&self) -> io::Result<()> {
        match fs::remove_file(&self.path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        match fs::remove_dir_all(&self.images) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

/// IDs come from `random::hex`; anything else never names a file.
fn is_image_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn referenced(drafts: &BTreeMap<String, Draft>) -> HashSet<String> {
    drafts
        .values()
        .flat_map(draft_images)
        .map(|image| image.id.clone())
        .collect()
}

/// A draft's own images, those of the messages on their way back into it, and those of the
/// message sent from it that is not settled.
fn draft_images(draft: &Draft) -> impl Iterator<Item = &DraftImage> {
    draft
        .images
        .iter()
        .chain(draft.returning.iter().flat_map(|back| &back.images))
        .chain(draft.attempt.iter().flat_map(|sent| &sent.images))
}

fn write_atomically(path: &Path, bytes: &[u8], durable: bool) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir)?;
    }
    let staging = path.with_extension("tmp");
    {
        let mut file = fs::File::create(&staging)?;
        io::Write::write_all(&mut file, bytes)?;
        if durable {
            file.sync_all()?;
        }
    }
    fs::rename(&staging, path)
}

#[cfg(test)]
mod tests {
    use std::time::SystemTime;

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

    fn image(id: &str, data: &str) -> DraftImage {
        DraftImage {
            mime_type: "image/jpeg".into(),
            id: id.into(),
            data: data.into(),
        }
    }

    fn image_files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir.join("drafts-abc.images"))
            .map(|entries| {
                entries
                    .flatten()
                    .map(|entry| entry.file_name().to_string_lossy().into_owned())
                    .collect()
            })
            .unwrap_or_default();
        names.sort();
        names
    }

    #[test]
    fn drafts_round_trip_and_an_empty_set_removes_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = DraftStore::new(dir.path(), "abc");
        assert_eq!(store.load(), (BTreeMap::new(), None));
        store.save(&drafts("Hello"), true).unwrap();
        assert_eq!(store.load(), (drafts("Hello"), None));
        assert!(!store.path().with_extension("tmp").exists());
        store.save(&BTreeMap::new(), false).unwrap();
        assert!(!store.path().exists());
        store.remove().unwrap();
    }

    #[test]
    fn an_unreadable_file_is_kept_aside_and_reported() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = DraftStore::new(dir.path(), "abc");
        fs::write(store.path(), b"{\"fake:a\": {\"text\": \"cut off").unwrap();
        let (loaded, problem) = store.load();
        assert!(loaded.is_empty());
        assert!(problem.unwrap().contains("无法识别"));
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
        let mut store = DraftStore::new(dir.path(), "abc");
        fs::create_dir_all(store.path().with_extension("tmp")).unwrap();
        assert!(store.save(&drafts("Lost?"), true).is_err());
        assert!(!store.path().exists());
    }

    /// Typing in a draft with images rewrites the small drafts file, never the images.
    #[test]
    fn images_live_beside_the_drafts_file_and_are_written_once() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = DraftStore::new(dir.path(), "abc");
        let photo = "A".repeat(400 * 1024);
        let mut saved = drafts("Look");
        saved.get_mut("fake:a").unwrap().images =
            vec![image("aa11", &photo), image("bb22", "Qk1Q")];
        store.save(&saved, false).unwrap();
        assert_eq!(image_files(dir.path()), ["aa11", "bb22"]);
        let file = fs::read_to_string(store.path()).unwrap();
        assert!(file.len() < 300, "{} bytes", file.len());
        assert!(!file.contains("AAAA"));
        let written = |id: &str| -> SystemTime {
            fs::metadata(dir.path().join("drafts-abc.images").join(id))
                .unwrap()
                .modified()
                .unwrap()
        };
        let first = written("aa11");
        std::thread::sleep(std::time::Duration::from_millis(20));
        for text in ["Look a", "Look at", "Look at this"] {
            saved.get_mut("fake:a").unwrap().text = text.into();
            store.save(&saved, false).unwrap();
        }
        assert_eq!(written("aa11"), first, "the image file was not rewritten");
        let (loaded, problem) = DraftStore::new(dir.path(), "abc").load();
        assert_eq!(problem, None);
        assert_eq!(loaded, saved);
        assert_eq!(&*loaded["fake:a"].images[0].data, photo.as_str());
    }

    /// A message on its way keeps its pictures in files of their own, beside those of the next one.
    #[test]
    fn a_message_on_its_way_keeps_its_pictures_beside_the_next_one() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = DraftStore::new(dir.path(), "abc");
        let mut saved = drafts("What is this?");
        let draft = saved.get_mut("fake:a").unwrap();
        draft.images = vec![image("cc33", "iVBORw==")];
        draft.hand_over(Target::Send {
            thread_id: "fake:a".into(),
        });
        draft.text = "The next one".into();
        draft.images = vec![image("dd44", "RA==")];
        store.save(&saved, true).unwrap();
        assert_eq!(image_files(dir.path()), ["cc33", "dd44"]);
        assert!(!fs::read_to_string(store.path()).unwrap().contains("iVBORw=="));
        let (loaded, problem) = DraftStore::new(dir.path(), "abc").load();
        assert_eq!((&loaded, problem), (&saved, None));
        let sent = loaded["fake:a"].attempt.as_ref().unwrap();
        assert_eq!(&*sent.images[0].data, "iVBORw==");
        // Confirmed: its pictures go, those of the next message stay.
        saved.get_mut("fake:a").unwrap().attempt = None;
        store.save(&saved, false).unwrap();
        assert_eq!(image_files(dir.path()), ["dd44"]);
    }

    /// Version 0.1.2 kept a message on its way in a locked composer. After the update the message
    /// waits beside the composer, with its receipt and its picture, and the composer is free.
    #[test]
    fn a_composer_locked_by_an_earlier_version_is_free_again() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = DraftStore::new(dir.path(), "abc");
        fs::create_dir_all(dir.path().join("drafts-abc.images")).unwrap();
        fs::write(dir.path().join("drafts-abc.images").join("cc33"), "iVBORw==").unwrap();
        fs::write(
            store.path(),
            r#"{"fake:a":{"text":"Look @a.rs ","files":["a.rs"],"inserted":["a.rs"],
                "images":[{"mimeType":"image/jpeg","id":"cc33"}],
                "attempt":{"clientMessageId":"m1","content":[{"type":"text","text":"Look @a.rs "},
                    {"type":"file","path":"a.rs","name":"a.rs"},
                    {"type":"image","mimeType":"image/jpeg","uri":"arco-draft-image:cc33"}],
                    "target":{"type":"send","threadId":"fake:a"},"delivery":"unknown"}},
              "fake:b":{"text":"Only typed","files":[],"attempt":null}}"#,
        )
        .unwrap();
        let (loaded, problem) = store.load();
        assert_eq!(problem, None);
        let draft = &loaded["fake:a"];
        assert!(draft.is_blank() && draft.inserted.is_empty());
        let sent = draft.attempt.as_ref().unwrap();
        assert_eq!(
            (sent.client_message_id.as_str(), sent.text.as_str(), sent.delivery),
            ("m1", "Look @a.rs ", Delivery::Unknown)
        );
        assert_eq!((&sent.files, &sent.inserted), (&vec!["a.rs".to_owned()], &vec!["a.rs".to_owned()]));
        assert_eq!(&*sent.images[0].data, "iVBORw==");
        assert_eq!(loaded["fake:b"], drafts("Only typed")["fake:a"]);
        // Saved and read again it is the same.
        store.save(&loaded, true).unwrap();
        assert_eq!(image_files(dir.path()), ["cc33"]);
        assert_eq!(DraftStore::new(dir.path(), "abc").load(), (loaded, None));
    }

    /// A message on its way back keeps its pictures in files like the draft's own, so a restart
    /// that lost its answer can still put them back.
    #[test]
    fn messages_on_their_way_back_keep_their_pictures_beside_the_drafts_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = DraftStore::new(dir.path(), "abc");
        let mut saved = drafts("typed");
        saved.get_mut("fake:a").unwrap().returning = vec![crate::session::Returning {
            token: "t1".into(),
            text: "Taken back".into(),
            files: vec!["src/main.rs".into()],
            images: vec![image("ee55", "iVBORw==")],
            lost: 1,
        }];
        store.save(&saved, true).unwrap();
        assert_eq!(image_files(dir.path()), ["ee55"]);
        let file = fs::read_to_string(store.path()).unwrap();
        assert!(file.contains("Taken back"));
        assert!(!file.contains("iVBORw=="));
        let (loaded, problem) = DraftStore::new(dir.path(), "abc").load();
        assert_eq!(problem, None);
        assert_eq!(loaded, saved);
        assert_eq!(&*loaded["fake:a"].returning[0].images[0].data, "iVBORw==");
        // Once it is back in the draft, its file goes with the draft's images.
        saved.get_mut("fake:a").unwrap().returning.clear();
        store.save(&saved, false).unwrap();
        assert!(image_files(dir.path()).is_empty());
    }

    #[test]
    fn image_files_go_once_no_saved_draft_names_them() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = DraftStore::new(dir.path(), "abc");
        let mut saved = drafts("Two");
        saved.get_mut("fake:a").unwrap().images = vec![image("aa11", "QQ=="), image("bb22", "Qg==")];
        store.save(&saved, false).unwrap();
        saved.get_mut("fake:a").unwrap().images.remove(0);
        store.save(&saved, false).unwrap();
        assert_eq!(image_files(dir.path()), ["bb22"]);
        // A file left by a crash between the two writes is cleaned up on the next start.
        fs::write(dir.path().join("drafts-abc.images").join("dd44"), "QQ==").unwrap();
        let (loaded, _) = DraftStore::new(dir.path(), "abc").load();
        assert_eq!(loaded, saved);
        assert_eq!(image_files(dir.path()), ["bb22"]);
        // An image whose file is gone is left out and reported.
        fs::remove_file(dir.path().join("drafts-abc.images").join("bb22")).unwrap();
        let (loaded, problem) = DraftStore::new(dir.path(), "abc").load();
        assert!(loaded["fake:a"].images.is_empty());
        assert!(problem.unwrap().contains("有 1 张图片"));
        DraftStore::new(dir.path(), "abc").remove().unwrap();
        assert!(!dir.path().join("drafts-abc.images").exists());
    }

    /// A drafts file that exists but cannot be read for a while is not taken for an empty set:
    /// its pictures stay, nothing is written over it, and once it reads again the drafts come
    /// back and saving works.
    #[test]
    fn a_drafts_file_that_cannot_be_read_yet_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = DraftStore::new(dir.path(), "abc");
        let mut saved = drafts("Keep me");
        saved.get_mut("fake:a").unwrap().images = vec![image("aa11", "QQ==")];
        store.save(&saved, true).unwrap();
        // A folder in its place makes the read fail with something other than "not found".
        let aside = dir.path().join("aside.json");
        fs::rename(store.path(), &aside).unwrap();
        fs::create_dir(store.path()).unwrap();
        let mut later = DraftStore::new(dir.path(), "abc");
        let (loaded, problem) = later.load();
        assert!(loaded.is_empty());
        assert!(problem.unwrap().contains("不会改写"));
        assert!(later.is_held());
        assert_eq!(image_files(dir.path()), ["aa11"], "the pictures stay");
        assert!(later.save(&BTreeMap::new(), false).is_err());
        assert!(later.reload().is_none(), "still unreadable");
        // Readable again: everything comes back, and saving works.
        fs::remove_dir(store.path()).unwrap();
        fs::rename(&aside, store.path()).unwrap();
        let (loaded, problem) = later.reload().unwrap();
        assert_eq!((loaded, problem), (saved.clone(), None));
        assert!(!later.is_held());
        later.save(&saved, false).unwrap();
    }

    /// A picture that cannot be opened right now keeps its file and holds the store, instead
    /// of being dropped from the draft and deleted by the next save.
    #[test]
    fn a_picture_that_cannot_be_read_yet_keeps_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = DraftStore::new(dir.path(), "abc");
        let mut saved = drafts("Look");
        saved.get_mut("fake:a").unwrap().images = vec![image("bb22", "Qg==")];
        store.save(&saved, false).unwrap();
        let file = dir.path().join("drafts-abc.images").join("bb22");
        let aside = dir.path().join("bb22.aside");
        fs::rename(&file, &aside).unwrap();
        fs::create_dir(&file).unwrap();
        let mut later = DraftStore::new(dir.path(), "abc");
        let (_, problem) = later.load();
        assert!(later.is_held());
        assert!(problem.unwrap().contains("暂时读不到"));
        assert!(later.save(&drafts("Look"), false).is_err());
        assert!(file.exists(), "nothing was cleaned up");
        fs::remove_dir(&file).unwrap();
        fs::rename(&aside, &file).unwrap();
        let (loaded, _) = later.reload().unwrap();
        assert_eq!(&*loaded["fake:a"].images[0].data, "Qg==");
    }

    /// A file that is not valid JSON is kept aside with its pictures' folder, so the next save
    /// and its clean-up cannot take them.
    #[test]
    fn an_unreadable_file_keeps_its_pictures_aside_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = DraftStore::new(dir.path(), "abc");
        let mut saved = drafts("Picture");
        saved.get_mut("fake:a").unwrap().images = vec![image("cc33", "Qw==")];
        store.save(&saved, false).unwrap();
        fs::write(store.path(), b"{ cut off").unwrap();
        let mut later = DraftStore::new(dir.path(), "abc");
        let (loaded, problem) = later.load();
        assert!(loaded.is_empty());
        assert!(problem.unwrap().contains("另存"));
        assert!(!later.is_held());
        let kept = dir.path().join("drafts-abc.images.unreadable");
        assert_eq!(fs::read_to_string(kept.join("cc33")).unwrap(), "Qw==");
        later.save(&drafts("New"), false).unwrap();
        assert!(kept.join("cc33").exists());
    }

    /// Pictures read back from disk are flushed again through a handle that may write: on
    /// Windows a read-only one refuses, which stopped every durable save after a restart.
    #[test]
    fn a_durable_save_flushes_pictures_read_back_from_disk() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = DraftStore::new(dir.path(), "abc");
        let mut saved = drafts("Again");
        saved.get_mut("fake:a").unwrap().images = vec![image("dd44", "RA==")];
        store.save(&saved, false).unwrap();
        let mut later = DraftStore::new(dir.path(), "abc");
        let (mut loaded, _) = later.load();
        loaded.get_mut("fake:a").unwrap().text = "Again!".into();
        later.save(&loaded, true).unwrap();
        assert_eq!(fs::read_to_string(dir.path().join("drafts-abc.images").join("dd44")).unwrap(), "RA==");
    }

    /// Each unreadable file is kept aside with its pictures under a name of its own, so a second
    /// one never takes the place of the first.
    #[test]
    fn unreadable_files_are_kept_aside_in_pairs_that_never_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        for (round, data) in [(1, "QQ=="), (2, "Qg==")] {
            let mut store = DraftStore::new(dir.path(), "abc");
            let mut saved = drafts("Pair");
            saved.get_mut("fake:a").unwrap().images = vec![image("ee55", data)];
            store.save(&saved, false).unwrap();
            fs::write(store.path(), format!("{{ broken {round}")).unwrap();
            let (_, problem) = DraftStore::new(dir.path(), "abc").load();
            assert!(problem.unwrap().contains("另存"));
        }
        let first = dir.path().join("drafts-abc.json.unreadable");
        let second = dir.path().join("drafts-abc.json.unreadable-2");
        assert_eq!(fs::read_to_string(first).unwrap(), "{ broken 1");
        assert_eq!(fs::read_to_string(second).unwrap(), "{ broken 2");
        let pictures = |suffix: &str| {
            fs::read_to_string(dir.path().join(format!("drafts-abc.images.{suffix}")).join("ee55")).unwrap()
        };
        assert_eq!(pictures("unreadable"), "QQ==");
        assert_eq!(pictures("unreadable-2"), "Qg==");
    }
}
