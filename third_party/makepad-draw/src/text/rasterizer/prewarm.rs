use super::{
    rasterize_outline, sdfer, GlyphImageKey, GlyphOutline, Image, Sdfer, Size, SubimageMut, R,
};
use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{self, Receiver, SyncSender, TrySendError},
        Arc, OnceLock,
    },
    thread,
};

const MAX_PENDING: usize = 128;
const MAX_ENTRIES: usize = 384;
pub(super) const MAX_IMAGE_SIDE: usize = 128;

/// The UI owns the keys and the eviction order. The thread receives only an
/// owned outline and the cell where it can publish the finished pixels.
#[derive(Debug)]
pub(super) struct Worker {
    jobs: SyncSender<Job>,
    pending: Arc<AtomicUsize>,
    entries: HashMap<GlyphImageKey, Entry>,
    insertion_order: BTreeMap<u64, GlyphImageKey>,
    next_sequence: u64,
}

#[derive(Debug)]
struct Entry {
    sequence: u64,
    image: Arc<OnceLock<Image<R>>>,
}

struct Job {
    outline: GlyphOutline,
    coverage_size: Size<usize>,
    size: Size<usize>,
    image: Arc<OnceLock<Image<R>>>,
}

impl Job {
    fn run(self, sdfer: &mut Sdfer) {
        // A draw that could not use the result, or eviction, drops the UI's
        // reference. Skip work for a job whose pixels are no longer wanted.
        if Arc::strong_count(&self.image) == 1 {
            return;
        }
        let mut image = Image::new(self.size);
        rasterize_outline(
            sdfer,
            &self.outline,
            self.coverage_size,
            &mut image.subimage_mut(self.size.into()),
        );
        let _ = self.image.set(image);
    }
}

impl Worker {
    pub(super) fn start(settings: sdfer::Settings) -> Option<Self> {
        let (worker, jobs) = Self::queue();
        let pending = Arc::clone(&worker.pending);
        // Dropping the sender closes the queue. There is no join or blocking
        // result channel during teardown.
        thread::Builder::new()
            .name("makepad-glyph-warm".into())
            .spawn(move || {
                let mut sdfer = Sdfer::new(settings);
                for job in jobs {
                    job.run(&mut sdfer);
                    pending.fetch_sub(1, Ordering::Relaxed);
                }
            })
            .ok()?;
        Some(worker)
    }

    fn queue() -> (Self, Receiver<Job>) {
        let (sender, receiver) = mpsc::sync_channel(MAX_PENDING);
        (
            Self {
                jobs: sender,
                pending: Arc::new(AtomicUsize::new(0)),
                entries: HashMap::new(),
                insertion_order: BTreeMap::new(),
                next_sequence: 0,
            },
            receiver,
        )
    }

    pub(super) fn enqueue(
        &mut self,
        key: GlyphImageKey,
        coverage_size: Size<usize>,
        outline: impl FnOnce() -> Option<GlyphOutline>,
    ) -> bool {
        if let Some(entry) = self.entries.get_mut(&key) {
            self.insertion_order.remove(&entry.sequence);
            entry.sequence = self.next_sequence;
            self.next_sequence += 1;
            self.insertion_order.insert(entry.sequence, key);
            return true;
        }
        // This counts the active job as well as the jobs still in the channel.
        if self.pending.load(Ordering::Relaxed) >= MAX_PENDING {
            return false;
        }
        let Some(outline) = outline() else {
            return true;
        };
        let image = Arc::new(OnceLock::new());
        let job = Job {
            outline,
            coverage_size,
            size: key.size,
            image: Arc::clone(&image),
        };
        // The cap includes queued entries, so completed fields cannot accumulate
        // in a separate queue. Keep the fields the UI asked for most recently.
        if self.entries.len() == MAX_ENTRIES {
            let (_, oldest) = self.insertion_order.pop_first().unwrap();
            self.entries.remove(&oldest);
        }
        self.pending.fetch_add(1, Ordering::Relaxed);
        if let Err(error) = self.jobs.try_send(job) {
            self.pending.fetch_sub(1, Ordering::Relaxed);
            return matches!(error, TrySendError::Disconnected(_));
        }

        let sequence = self.next_sequence;
        self.next_sequence += 1;
        self.insertion_order.insert(sequence, key.clone());
        self.entries.insert(key, Entry { sequence, image });
        true
    }

    pub(super) fn cancel_pending(&mut self) {
        let order = &mut self.insertion_order;
        self.entries.retain(|_, entry| {
            if entry.image.get().is_some() {
                true
            } else {
                order.remove(&entry.sequence);
                false
            }
        });
    }

    pub(super) fn copy_ready(
        &mut self,
        key: &GlyphImageKey,
        output: &mut SubimageMut<'_, R>,
    ) -> bool {
        let Some(entry) = self.entries.remove(key) else {
            return false;
        };
        self.insertion_order.remove(&entry.sequence);
        // An atlas allocation occurs only while drawing. If the job has not
        // finished, the caller renders synchronously and the cell is discarded.
        let Some(image) = entry.image.get() else {
            return false;
        };
        output.copy_from_image(image);
        true
    }

    #[cfg(test)]
    pub(super) fn is_ready(&self, key: &GlyphImageKey) -> bool {
        self.entries
            .get(key)
            .is_some_and(|entry| entry.image.get().is_some())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::{
        font::FontId,
        geom::{Point, Rect},
        glyph_outline,
    };
    use makepad_rustybuzz::ttf_parser::OutlineBuilder;

    const COVERAGE_SIZE: Size<usize> = Size::new(4, 4);
    const IMAGE_SIZE: Size<usize> = Size::new(6, 6);

    fn key(glyph_id: u16) -> GlyphImageKey {
        GlyphImageKey {
            font_id: FontId::from(1_u64),
            glyph_id,
            size: IMAGE_SIZE,
        }
    }

    fn outline() -> Option<GlyphOutline> {
        let mut builder = glyph_outline::Builder::new();
        builder.move_to(0.0, 0.0);
        builder.line_to(4.0, 0.0);
        builder.line_to(4.0, 4.0);
        builder.close();
        Some(builder.finish(Rect::new(Point::new(0.0, 0.0), Size::new(4.0, 4.0)), 64.0))
    }

    fn test_sdfer() -> Sdfer {
        Sdfer::new(sdfer::Settings {
            padding: 1,
            radius: 4.0,
            cutoff: 0.25,
        })
    }

    #[test]
    fn queue_counts_active_jobs_and_deduplicates() {
        let (mut worker, jobs) = Worker::queue();
        for id in 0..MAX_PENDING as u16 {
            assert!(worker.enqueue(key(id), COVERAGE_SIZE, outline));
        }
        let active = jobs.try_recv().unwrap();
        assert!(worker.enqueue(key(0), COVERAGE_SIZE, || panic!("duplicate outline")));
        assert!(
            !worker.enqueue(key(MAX_PENDING as u16), COVERAGE_SIZE, || panic!(
                "queue full"
            ))
        );

        let mut image = Image::new(IMAGE_SIZE);
        assert!(!worker.copy_ready(&key(0), &mut image.subimage_mut(IMAGE_SIZE.into())));
        assert_eq!(Arc::strong_count(&active.image), 1);
        active.run(&mut test_sdfer());
        worker.pending.fetch_sub(1, Ordering::Relaxed);
        assert!(worker.enqueue(key(MAX_PENDING as u16), COVERAGE_SIZE, outline));
    }

    #[test]
    fn recently_requested_field_survives_eviction() {
        let (mut worker, jobs) = Worker::queue();
        let mut sdfer = test_sdfer();
        for id in 0..(MAX_ENTRIES as u16) {
            assert!(worker.enqueue(key(id), COVERAGE_SIZE, outline));
            jobs.try_recv().unwrap().run(&mut sdfer);
            worker.pending.fetch_sub(1, Ordering::Relaxed);
        }
        assert!(worker.enqueue(key(0), COVERAGE_SIZE, || panic!("duplicate outline")));
        assert!(worker.enqueue(key(MAX_ENTRIES as u16), COVERAGE_SIZE, outline));
        jobs.try_recv().unwrap().run(&mut sdfer);
        assert_eq!(worker.entries.len(), MAX_ENTRIES);
        assert_eq!(worker.insertion_order.len(), MAX_ENTRIES);
        assert!(worker.is_ready(&key(0)));
        assert!(!worker.entries.contains_key(&key(1)));
        assert!(worker.is_ready(&key(MAX_ENTRIES as u16)));
    }

    #[test]
    fn canceling_pending_work_keeps_finished_fields() {
        let (mut worker, jobs) = Worker::queue();
        assert!(worker.enqueue(key(0), COVERAGE_SIZE, outline));
        assert!(worker.enqueue(key(1), COVERAGE_SIZE, outline));
        jobs.try_recv().unwrap().run(&mut test_sdfer());
        worker.pending.fetch_sub(1, Ordering::Relaxed);

        worker.cancel_pending();

        assert_eq!(Arc::strong_count(&jobs.try_recv().unwrap().image), 1);
        assert!(worker.is_ready(&key(0)));
        assert!(!worker.entries.contains_key(&key(1)));
        assert_eq!(worker.insertion_order.len(), 1);
    }
}
