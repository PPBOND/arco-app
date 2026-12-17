//! Textures for the images a conversation shows. Decoding a phone photo takes tens of
//! milliseconds, so it happens on a background thread: a screen asks for an image by key, draws
//! nothing (or its marker) until the image arrives, and is redrawn when it does. Each image is
//! scaled down to the size it is shown at and kept until the screen moves on. Only JPEG and PNG
//! are decoded, and only up to [`MAX_PIXELS`]; other images keep their marker.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    sync::{
        OnceLock,
        mpsc::{SyncSender, TrySendError, sync_channel},
    },
};

use arco_mobile_core::media;
use makepad_widgets::{image_cache::ImageBuffer, *};

/// Thumbnails are scaled to at most this many pixels on the long side.
pub const THUMB_SIDE: usize = 480;
/// The viewer keeps at most this; phones send images at 1568 px.
pub const FULL_SIDE: usize = 2048;
/// Larger images are not decoded at all: their pixels alone would take over 100 MB.
pub const MAX_PIXELS: usize = 24_000_000;
/// Nor are payloads of more than this many base64 characters.
const MAX_PAYLOAD: usize = 40 * 1024 * 1024;
/// Decoded images one cache keeps before it starts over.
const CACHE_LIMIT: usize = 48;

#[derive(Clone)]
pub struct Decoded {
    pub texture: Texture,
    pub width: usize,
    pub height: usize,
}

enum Entry {
    Pending,
    Ready(Decoded),
    Failed,
}

struct Job {
    key: String,
    data: String,
    max_side: usize,
    done: ToUISender<Done>,
}

struct Done {
    key: String,
    image: Option<ImageBuffer>,
}

/// Decoded images by key. A key names the content, so a different image never takes another's
/// place: callers build it with [`content_key`]. A failed decode is remembered, so it is not
/// retried every frame.
#[derive(Default)]
pub struct Cache {
    entries: HashMap<String, Entry>,
    arrived: ToUIReceiver<Done>,
}

impl Cache {
    /// The image under `key`, or `None` while it decodes or when it cannot be shown. On a miss
    /// `data` gives the base64 payload to decode in the background; [`Cache::poll`] collects it.
    pub fn get(
        &mut self,
        key: &str,
        max_side: usize,
        data: impl FnOnce() -> Option<String>,
    ) -> Option<Decoded> {
        match self.entries.get(key) {
            Some(Entry::Ready(decoded)) => return Some(decoded.clone()),
            Some(Entry::Pending | Entry::Failed) => return None,
            None => {}
        }
        if self.entries.len() >= CACHE_LIMIT {
            self.entries
                .retain(|_, entry| matches!(entry, Entry::Pending));
        }
        let entry = match data().filter(|data| data.len() <= MAX_PAYLOAD) {
            Some(data) => {
                let job = Job {
                    key: key.to_owned(),
                    data,
                    max_side,
                    done: self.arrived.sender(),
                };
                if let Err(error) = worker().try_send(job) {
                    if matches!(error, TrySendError::Full(_)) {
                        return None;
                    }
                    Entry::Failed
                } else {
                    Entry::Pending
                }
            }
            None => Entry::Failed,
        };
        self.entries.insert(key.to_owned(), entry);
        None
    }

    /// Whether `key` is still being decoded.
    pub fn pending(&self, key: &str) -> bool {
        matches!(self.entries.get(key), Some(Entry::Pending))
    }

    /// Takes the images the background thread finished and makes their textures. Returns
    /// whether any arrived, so the screen redraws. Call it on [`Event::Signal`].
    pub fn poll(&mut self, cx: &mut Cx) -> bool {
        let mut arrived = false;
        while let Ok(done) = self.arrived.try_recv() {
            // Dropped meanwhile: the screen moved on.
            if !matches!(self.entries.get(&done.key), Some(Entry::Pending)) {
                continue;
            }
            let entry = match done.image {
                Some(buffer) => {
                    let (width, height) = (buffer.width, buffer.height);
                    Entry::Ready(Decoded {
                        texture: buffer.into_new_texture(cx),
                        width,
                        height,
                    })
                }
                None => Entry::Failed,
            };
            self.entries.insert(done.key, entry);
            arrived = true;
        }
        arrived
    }

    /// Drops every image and every decode under way, freeing their textures.
    pub fn clear(&mut self) {
        self.entries.clear();
    }
}

/// A cache key that changes with the content: `scope` says where the image is shown (host,
/// conversation, item and position). Equal-sized images often share headers and trailers.
pub fn content_key(scope: &str, data: &str) -> String {
    let mut hasher = DefaultHasher::new();
    data.hash(&mut hasher);
    format!("{scope}#{:016x}", hasher.finish())
}

/// The one background thread that decodes images for every cache.
fn worker() -> &'static SyncSender<Job> {
    static WORKER: OnceLock<SyncSender<Job>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (jobs, queue) = sync_channel::<Job>(8);
        std::thread::Builder::new()
            .name("arco-images".into())
            .spawn(move || {
                for job in queue {
                    let image = decode(&job.data).map(|buffer| shrink(buffer, job.max_side));
                    let _ = job.done.send(Done {
                        key: job.key,
                        image,
                    });
                }
            })
            .expect("start the image thread");
        jobs
    })
}

// Reject animation before Makepad allocates a frame strip. Chunk boundaries matter:
// the same byte sequence can occur inside compressed image data.
fn static_png(bytes: &[u8]) -> bool {
    let mut at = 8;
    while let Some(header) = bytes.get(at..).and_then(|rest| rest.get(..8)) {
        let len = u32::from_be_bytes(header[..4].try_into().unwrap()) as usize;
        let Some(next) = at
            .checked_add(12)
            .and_then(|n| n.checked_add(len))
            .filter(|end| *end <= bytes.len())
        else {
            return false;
        };
        match &header[4..] {
            b"acTL" | b"fcTL" | b"fdAT" => return false,
            b"IEND" => return len == 0 && next == bytes.len(),
            _ => at = next,
        }
    }
    false
}

fn decode(data: &str) -> Option<ImageBuffer> {
    let bytes = media::decode(data)?;
    let (width, height) = dimensions(&bytes)?;
    if width == 0 || height == 0 || width.saturating_mul(height) > MAX_PIXELS {
        return None;
    }
    // The bytes decide, not the declared type.
    let buffer = if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        if !static_png(&bytes) {
            return None;
        }
        ImageBuffer::from_png(&bytes).ok()?
    } else {
        ImageBuffer::from_jpg(&bytes).ok()?
    };
    // Bound the decoded output as well as the declared dimensions.
    (buffer.data.len() <= MAX_PIXELS && buffer.width > 0 && buffer.height > 0).then_some(buffer)
}

/// The width and height a PNG or JPEG declares, read before decoding it.
fn dimensions(bytes: &[u8]) -> Option<(usize, usize)> {
    let be16 = |at: usize| -> Option<usize> {
        Some(u16::from_be_bytes([*bytes.get(at)?, *bytes.get(at + 1)?]) as usize)
    };
    let be32 = |at: usize| -> Option<usize> {
        Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize)
    };
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR") {
        return Some((be32(16)?, be32(20)?));
    }
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return None;
    }
    // Walk the JPEG segments to the frame header.
    let mut at = 2;
    loop {
        while *bytes.get(at)? != 0xFF {
            at += 1;
        }
        let marker = *bytes.get(at + 1)?;
        if marker == 0xFF || marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            at += if marker == 0xFF { 1 } else { 2 };
            continue;
        }
        let length = be16(at + 2)?;
        let frame = matches!(marker, 0xC0..=0xCF) && !matches!(marker, 0xC4 | 0xC8 | 0xCC);
        if frame {
            return Some((be16(at + 7)?, be16(at + 5)?));
        }
        at += 2 + length;
    }
}

/// Averages blocks of pixels until the long side fits `max_side`. Blocks at the right and
/// bottom edges take only the pixels that exist.
fn shrink(buffer: ImageBuffer, max_side: usize) -> ImageBuffer {
    let longest = buffer.width.max(buffer.height);
    if longest <= max_side || buffer.animation.is_some() || buffer.width == 0 {
        return buffer;
    }
    let factor = longest.div_ceil(max_side);
    let width = buffer.width.div_ceil(factor);
    let height = buffer.height.div_ceil(factor);
    let mut data = Vec::with_capacity(width * height);
    for y in 0..height {
        let rows = y * factor..((y + 1) * factor).min(buffer.height);
        for x in 0..width {
            let columns = x * factor..((x + 1) * factor).min(buffer.width);
            let mut sums = [0u32; 4];
            let mut count = 0u32;
            for row in rows.clone() {
                let start = row * buffer.width;
                for pixel in &buffer.data[start + columns.start..start + columns.end] {
                    for (channel, sum) in sums.iter_mut().enumerate() {
                        *sum += (pixel >> (channel * 8)) & 0xFF;
                    }
                    count += 1;
                }
            }
            let count = count.max(1);
            let pixel = sums.iter().enumerate().fold(0u32, |pixel, (channel, sum)| {
                pixel | ((sum / count) << (channel * 8))
            });
            data.push(pixel);
        }
    }
    ImageBuffer {
        width,
        height,
        data,
        animation: None,
    }
}

/// The size, in layout units, to show an image of `width` × `height` pixels within
/// `max_width` × `max_height`, keeping its shape. Small images grow at most twofold.
pub fn fit(width: usize, height: usize, max_width: f64, max_height: f64) -> (f64, f64) {
    let (width, height) = (width.max(1) as f64, height.max(1) as f64);
    let scale = (max_width / width).min(max_height / height).min(2.0);
    (
        (width * scale).round().max(1.0),
        (height * scale).round().max(1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image(width: usize, height: usize) -> ImageBuffer {
        ImageBuffer {
            width,
            height,
            data: (0..width * height)
                .map(|at| 0xFF000000 | (at as u32 % 256))
                .collect(),
            animation: None,
        }
    }

    #[test]
    fn shrinking_averages_whole_blocks() {
        let buffer = ImageBuffer {
            width: 4,
            height: 2,
            data: vec![
                0xFF000000, 0xFF0000FF, 0xFF00FF00, 0xFF00FF00, // first row
                0xFF000000, 0xFF0000FF, 0xFF00FF00, 0xFF00FF00,
            ],
            animation: None,
        };
        let small = shrink(buffer, 2);
        assert_eq!((small.width, small.height), (2, 1));
        assert_eq!(small.data, [0xFF00007F, 0xFF00FF00]);
    }

    #[test]
    fn thin_and_odd_images_shrink_without_reading_past_them() {
        for (width, height) in [
            (481, 1),
            (1, 482),
            (961, 3),
            (5, 999),
            (481, 481),
            (1000, 7),
        ] {
            let small = shrink(image(width, height), 480);
            assert!(
                small.width <= 480 && small.height <= 480,
                "{width}x{height}"
            );
            assert_eq!(small.data.len(), small.width * small.height);
            assert!(small.width >= 1 && small.height >= 1);
        }
        // An edge block averages only the pixels it covers.
        let edge = shrink(
            ImageBuffer {
                width: 3,
                height: 1,
                data: vec![0xFF000010, 0xFF000010, 0xFF000040],
                animation: None,
            },
            2,
        );
        assert_eq!(edge.data, [0xFF000010, 0xFF000040]);
    }

    #[test]
    fn animation_is_rejected_before_makepad_allocates_frames() {
        let mut png = vec![0; 8];
        png.extend_from_slice(b"\0\0\0\x04IDATacTL0000\0\0\0\0IEND0000");
        assert!(static_png(&png));
        png[12..16].copy_from_slice(b"acTL");
        assert!(!static_png(&png));
        assert!(!static_png(&png[..15]));
    }

    #[test]
    fn wide_animated_png_and_unsupported_images_never_reach_texture_upload() {
        let still = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jRZkAAAAASUVORK5CYII=";
        assert!(decode(still).is_some());
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&4097u32.to_be_bytes());
        png.extend_from_slice(&1u32.to_be_bytes());
        png.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        png.extend_from_slice(b"\0\0\0\x08acTL\xff\xff\xff\xff\0\0\0\0aaaa\0\0\0\0IENDaaaa");
        assert_eq!(dimensions(&png), Some((4097, 1)));
        assert!(!static_png(&png));
        for data in ["R0lGODlh", "UklGRg==", "AAAA", "not-base64"] {
            assert!(decode(data).is_none());
        }
    }

    #[test]
    fn headers_give_the_size_before_decoding() {
        let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
        png.extend_from_slice(b"IHDR");
        png.extend_from_slice(&6000u32.to_be_bytes());
        png.extend_from_slice(&5000u32.to_be_bytes());
        assert_eq!(dimensions(&png), Some((6000, 5000)));
        // An APP0 segment, then the baseline frame header with height 300 and width 400.
        let jpeg = [
            0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x04, 0x00, 0x00, 0xFF, 0xC0, 0x00, 0x11, 0x08, 0x01,
            0x2C, 0x01, 0x90,
        ];
        assert_eq!(dimensions(&jpeg), Some((400, 300)));
        assert_eq!(dimensions(b"GIF89a"), None);
        assert_eq!(dimensions(&[0xFF, 0xD8, 0xFF]), None);
    }

    #[test]
    fn keys_follow_the_content() {
        let edge = "a".repeat(512);
        assert_ne!(
            content_key("x", &format!("{edge}b{edge}")),
            content_key("x", &format!("{edge}c{edge}"))
        );
        let a = content_key("h/t/i#0", "AAAA");
        assert_eq!(a, content_key("h/t/i#0", "AAAA"));
        assert_ne!(a, content_key("h/t/i#0", "AAAB"));
        assert_ne!(a, content_key("h/t/i#1", "AAAA"));
    }

    #[test]
    fn fitting_keeps_the_shape_and_limits_growth() {
        assert_eq!(fit(400, 200, 200.0, 200.0), (200.0, 100.0));
        assert_eq!(fit(100, 400, 200.0, 200.0), (50.0, 200.0));
        assert_eq!(fit(10, 10, 200.0, 200.0), (20.0, 20.0));
    }
}
