//! The pictures of the open conversation that the host sends on request: files of the project, and
//! images that a page left out. A page would otherwise carry every screenshot whole, and nothing
//! else gets through until it has arrived. The conversation shows small copies, which the host
//! scales, and keeps them while it stays open. The viewer reads the one it shows in full.
//!
//! This is a child module of [`crate::session`], so it reads the session's own state directly.

use std::{
    collections::HashMap,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use arco_proto::{
    Item,
    rpc::{FilePreviewContent, ThreadImageParams, WorkspaceFileParams},
};

use super::{IMAGE_TYPES, MAX_IMAGE_BYTES, OpenThread, Pending, Session};
use crate::{
    media,
    rpc::{Failure, Reply, ReplyKind},
    timeline::Timeline,
};

/// Copies on their way at once. Several share the round trips of a slow link, and the host scales
/// two at a time.
const READS: usize = 4;
/// Pictures in view that are read. No screen has room for more.
const IN_VIEW: usize = 32;
/// Copies kept for pictures out of view.
const KEPT: usize = 256;
const KEPT_BYTES: usize = 8 * 1024 * 1024;
/// The agent may have written a file again by the time it comes back into view.
const FRESH: Duration = Duration::from_secs(30);

/// A picture the host sends on request.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PictureKey {
    /// A file, by its path in the project.
    Project(String),
    /// The `index`-th image of an item, which its page left out.
    Item { item_id: String, index: usize },
}

#[derive(Debug, Clone)]
pub enum ChatPicture {
    Loading,
    /// `id` names the data, across sessions too. `reduced` when the host has a larger picture.
    Ready {
        id: u64,
        data: Arc<str>,
        reduced: bool,
    },
    Missing,
    TooLarge,
}

impl ChatPicture {
    fn is_ready(&self) -> bool {
        matches!(self, Self::Ready { .. })
    }

    fn read(result: Result<Reply, Failure>) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let (size, content) = match result {
            Ok(Reply::File(file)) => (file.size_bytes, file.content),
            Ok(Reply::Image(content)) => (0, *content),
            _ => return Self::Missing,
        };
        match image(content) {
            Some((_, data, reduced)) => Self::Ready {
                id: NEXT.fetch_add(1, Ordering::Relaxed),
                data: data.into(),
                reduced,
            },
            None if size > MAX_IMAGE_BYTES as u64 => Self::TooLarge,
            None => Self::Missing,
        }
    }
}

/// The type and base64 of an answer this app can show, and whether it is a smaller copy.
pub(super) fn image(content: FilePreviewContent) -> Option<(String, String, bool)> {
    let FilePreviewContent::Image {
        mime_type,
        base64,
        full_size,
    } = content
    else {
        return None;
    };
    (IMAGE_TYPES.contains(&mime_type.as_str())
        && !base64.is_empty()
        && base64.len() <= MAX_IMAGE_BYTES.div_ceil(3) * 4)
        .then_some((mime_type, base64, full_size.is_some()))
}

#[derive(Debug, Clone)]
struct Entry {
    picture: ChatPicture,
    /// The request on its way.
    asked: Option<u64>,
    read_at: Instant,
    /// To be read again, with the old copy on screen meanwhile.
    stale: bool,
    /// Out of view when the screen last asked for pictures.
    away: bool,
    seen: u64,
}

impl Entry {
    fn new() -> Self {
        Self {
            picture: ChatPicture::Loading,
            asked: None,
            read_at: Instant::now(),
            stale: true,
            away: false,
            seen: 0,
        }
    }

    fn due(&self, key: &PictureKey) -> bool {
        let old =
            matches!(key, PictureKey::Project(_)) && self.away && self.read_at.elapsed() > FRESH;
        self.asked.is_none() && (self.stale || old)
    }

    fn ask(&mut self, id: u64) {
        self.asked = Some(id);
        self.stale = false;
        if !self.picture.is_ready() {
            self.picture = ChatPicture::Loading;
        }
    }

    fn finish(&mut self, result: Result<Reply, Failure>) {
        self.asked = None;
        self.read_at = Instant::now();
        if matches!(result, Err(Failure::Disconnected | Failure::NotSent)) {
            self.stale = true;
            return;
        }
        let read = ChatPicture::read(result);
        // A new ID for the same data would decode it again, and the picture would flash.
        if let (ChatPicture::Ready { data: shown, .. }, ChatPicture::Ready { data, .. }) =
            (&self.picture, &read)
            && shown == data
        {
            return;
        }
        self.picture = read;
    }

    fn bytes(&self) -> usize {
        match &self.picture {
            ChatPicture::Ready { data, .. } => data.len(),
            _ => 0,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(super) struct Pictures {
    copies: HashMap<PictureKey, Entry>,
    /// The picture in the viewer, in full.
    viewed: Option<(PictureKey, Entry)>,
    clock: u64,
}

impl Pictures {
    /// A new snapshot took the place of `old`. An image stays with its item while that is the same.
    /// A file may have changed, so its copy is read again.
    pub(super) fn on_snapshot(&mut self, old: Option<&Timeline>, new: &Timeline) {
        let stays = |key: &PictureKey, entry: &mut Entry| match key {
            PictureKey::Project(_) => {
                entry.stale = true;
                true
            }
            PictureKey::Item { item_id, .. } => {
                entry.stale |= !entry.picture.is_ready();
                new.item(item_id)
                    .is_some_and(|item| old.and_then(|old| old.item(item_id)) == Some(item))
            }
        };
        self.copies.retain(stays);
        if let Some((key, whole)) = self.viewed.as_mut()
            && !stays(key, whole)
        {
            self.viewed = None;
        }
    }

    /// The conversation moved to another folder.
    pub(super) fn forget_files(&mut self) {
        self.forget(|key| matches!(key, PictureKey::Project(_)));
    }

    /// The item changed, and its images may have.
    pub(super) fn forget_item(&mut self, id: &str) {
        self.forget(|key| matches!(key, PictureKey::Item { item_id, .. } if item_id == id));
    }

    fn forget(&mut self, gone: impl Fn(&PictureKey) -> bool) {
        self.copies.retain(|key, _| !gone(key));
        if self.viewed.as_ref().is_some_and(|(key, _)| gone(key)) {
            self.viewed = None;
        }
    }

    /// Whether any picture belongs to this item.
    pub(super) fn has_item(&self, id: &str) -> bool {
        self.copies
            .keys()
            .chain(self.viewed.as_ref().map(|(key, _)| key))
            .any(|key| matches!(key, PictureKey::Item { item_id, .. } if item_id == id))
    }

    fn wanted<'a>(
        &self,
        timeline: Option<&Timeline>,
        in_view: &'a [PictureKey],
    ) -> Vec<&'a PictureKey> {
        let reading = self.copies.values().filter(|copy| copy.asked.is_some());
        in_view
            .iter()
            .take(IN_VIEW)
            .filter(|key| self.copies.get(key).is_none_or(|copy| copy.due(key)))
            .filter(|key| place(timeline, key).is_some())
            .take(READS.saturating_sub(reading.count()))
            .collect()
    }

    /// Notes what is in view and makes room for it.
    fn look(&mut self, in_view: &[PictureKey]) {
        self.clock += 1;
        for copy in self.copies.values_mut() {
            copy.away = true;
        }
        for key in in_view.iter().take(IN_VIEW) {
            if let Some(copy) = self.copies.get_mut(key) {
                copy.away = false;
                copy.seen = self.clock;
            }
        }
        self.trim();
    }

    fn trim(&mut self) {
        let mut bytes: usize = self.copies.values().map(Entry::bytes).sum();
        while bytes > KEPT_BYTES || self.copies.len() > KEPT {
            let oldest = self
                .copies
                .iter()
                .filter(|(_, copy)| copy.away && copy.asked.is_none())
                .min_by_key(|(_, copy)| copy.seen)
                .map(|(key, _)| key.clone());
            let Some(copy) = oldest.and_then(|key| self.copies.remove(&key)) else {
                return;
            };
            bytes -= copy.bytes();
        }
    }
}

/// Where the host finds a picture.
enum Place {
    File(String),
    Item { ordinal: u64, index: u32 },
}

fn place(timeline: Option<&Timeline>, key: &PictureKey) -> Option<Place> {
    match key {
        PictureKey::Project(path) => media::relative_image(path).then(|| Place::File(path.clone())),
        PictureKey::Item { item_id, index } => {
            let item: &Item = timeline?.item(item_id)?;
            Some(Place::Item {
                ordinal: item.ordinal,
                index: media::left_out_image(item, *index)?,
            })
        }
    }
}

impl OpenThread {
    /// The small copy of a picture. `None` until the screen asks for it.
    pub fn picture(&self, key: &PictureKey) -> Option<&ChatPicture> {
        self.pictures.copies.get(key).map(|copy| &copy.picture)
    }

    /// A picture in the viewer: in full once that is here, its small copy until then.
    pub fn viewed_picture(&self, key: &PictureKey) -> Option<&ChatPicture> {
        let viewed = self
            .pictures
            .viewed
            .as_ref()
            .filter(|(viewed, _)| viewed == key)
            .map(|(_, whole)| &whole.picture);
        let copy = self.picture(key);
        viewed
            .filter(|whole| whole.is_ready())
            .or(copy.filter(|copy| copy.is_ready()))
            .or(viewed)
            .or(copy)
    }
}

impl Session {
    /// Whether a picture in view is to be read now.
    pub fn wants_pictures(&self, in_view: &[PictureKey]) -> bool {
        self.ready().is_ok()
            && self.thread.as_ref().is_some_and(|thread| {
                !thread.loading
                    && !thread
                        .pictures
                        .wanted(thread.timeline.as_ref(), in_view)
                        .is_empty()
            })
    }

    /// Reads small copies of the pictures in view that are missing or may have changed. `cwd` is
    /// the project folder that their paths are in.
    pub fn load_pictures(&mut self, thread_id: &str, cwd: Option<&str>, in_view: &[PictureKey]) {
        if !self.wants_pictures(in_view) {
            return;
        }
        let Some(thread) = self
            .thread
            .as_mut()
            .filter(|thread| thread.id == thread_id && thread.cwd() == cwd)
        else {
            return;
        };
        let wanted: Vec<PictureKey> = thread
            .pictures
            .wanted(thread.timeline.as_ref(), in_view)
            .into_iter()
            .cloned()
            .collect();
        thread.pictures.look(in_view);
        for key in wanted {
            let id = self.read_picture(&key, false);
            if let (Some(id), Some(thread)) = (id, self.thread.as_mut()) {
                let seen = thread.pictures.clock;
                let copy = thread.pictures.copies.entry(key).or_insert_with(Entry::new);
                copy.seen = seen;
                copy.ask(id);
            }
        }
    }

    /// Reads a picture in full for the viewer, unless the copy here is all there is or the
    /// conversation holds the picture itself.
    pub fn view_picture(&mut self, key: PictureKey) {
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        if thread
            .pictures
            .viewed
            .as_ref()
            .is_some_and(|(viewed, _)| *viewed == key)
        {
            return;
        }
        let whole = matches!(
            thread.picture(&key),
            Some(ChatPicture::Ready { reduced: false, .. })
        );
        thread.pictures.viewed = (!whole && place(thread.timeline.as_ref(), &key).is_some())
            .then(|| (key, Entry::new()));
        self.read_viewed();
    }

    /// The viewer closed. A picture in full takes megabytes.
    pub fn close_picture(&mut self) {
        if let Some(thread) = self.thread.as_mut() {
            thread.pictures.viewed = None;
        }
    }

    /// Asks for the picture in the viewer, also after a lost connection.
    pub(super) fn read_viewed(&mut self) {
        let Some((key, whole)) = self
            .thread
            .as_ref()
            .filter(|thread| !thread.loading)
            .and_then(|thread| thread.pictures.viewed.as_ref())
        else {
            return;
        };
        if self.ready().is_err() || !whole.due(key) {
            return;
        }
        let key = key.clone();
        let id = self.read_picture(&key, true);
        if let (Some(id), Some((_, whole))) = (
            id,
            self.thread
                .as_mut()
                .and_then(|thread| thread.pictures.viewed.as_mut()),
        ) {
            whole.ask(id);
        }
    }

    /// Sends the request for a picture and returns its ID.
    fn read_picture(&mut self, key: &PictureKey, whole: bool) -> Option<u64> {
        let id = self.next_id;
        let thread = self.thread.as_ref()?;
        let edge = Some(if whole {
            media::FULL_SIDE
        } else {
            media::THUMB_SIDE
        });
        let thread_id = thread.id.clone();
        let pending = Pending::Picture {
            thread_id: thread_id.clone(),
            key: key.clone(),
            whole,
        };
        match place(thread.timeline.as_ref(), key)? {
            Place::File(path) => {
                let cwd = thread.cwd()?.to_owned();
                let params = WorkspaceFileParams {
                    cwd,
                    path,
                    edge,
                    known_snapshot: None,
                };
                self.request("workspace.readFile", &params, ReplyKind::File, pending);
            }
            Place::Item { ordinal, index } => {
                let params = ThreadImageParams {
                    thread_id,
                    ordinal,
                    index,
                    edge,
                };
                self.request("threads.readImage", &params, ReplyKind::Image, pending);
            }
        }
        Some(id)
    }

    pub(super) fn on_picture(
        &mut self,
        id: u64,
        thread_id: &str,
        key: &PictureKey,
        whole: bool,
        result: Result<Reply, Failure>,
    ) {
        let Some(thread) = self.thread.as_mut().filter(|thread| thread.id == thread_id) else {
            return;
        };
        let pictures = &mut thread.pictures;
        let entry = if whole {
            pictures
                .viewed
                .as_mut()
                .filter(|(viewed, _)| viewed == key)
                .map(|(_, entry)| entry)
        } else {
            pictures.copies.get_mut(key)
        };
        // Another opening of the conversation asks for its own.
        let Some(entry) = entry.filter(|entry| entry.asked == Some(id)) else {
            return;
        };
        let lost = matches!(result, Err(Failure::Disconnected | Failure::NotSent));
        if lost && !whole && !entry.picture.is_ready() {
            pictures.copies.remove(key);
            return;
        }
        entry.finish(result);
        pictures.trim();
    }
}

#[cfg(test)]
#[path = "pictures_tests.rs"]
mod tests;
