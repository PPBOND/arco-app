//! Textures for the images a conversation shows. Decoding a phone photo takes tens of
//! milliseconds, so it happens on a background thread: a screen asks for an image by key, draws
//! nothing (or its marker) until the image arrives, and is redrawn when it does. Each image is
//! scaled down to the size it is shown at. GIF and WebP show their first frame.

use std::{
    collections::HashMap,
    hash::{DefaultHasher, Hash, Hasher},
    io::Cursor,
    num::NonZeroU64,
    sync::{
        Arc, Mutex, OnceLock, Weak,
        mpsc::{Sender, channel},
    },
};

use arco_mobile_core::media;
use makepad_widgets::{image_cache::ImageBuffer, *};

use crate::diagrams;

/// Thumbnails are scaled to at most this many pixels on the long side.
pub const THUMB_SIDE: usize = media::THUMB_SIDE as usize;
/// The viewer keeps at most this; phones send images at 1568 px.
pub const FULL_SIDE: usize = media::FULL_SIDE as usize;
/// Larger images are not decoded at all: their pixels alone would take over 100 MB.
pub const MAX_PIXELS: usize = 24_000_000;
/// Nor are payloads of more than this many base64 characters.
const MAX_PAYLOAD: usize = 40 * 1024 * 1024;
/// Encoded payloads held by the worker and its queue, across screens.
const WORK_BYTES: usize = 64 * 1024 * 1024;
const WORK_JOBS: usize = 8;
static IN_FLIGHT: Mutex<WorkBudget> = Mutex::new(WorkBudget { jobs: 0, bytes: 0 });
/// The first-frame decoders may hold both the frame and its canvas at once.
const MAX_FRAME_PIXELS: usize = 10_000_000;
/// Bound both metadata and texture pixels retained by one screen.
const CACHE_LIMIT: usize = 48;
const CACHE_PIXELS: usize = 6 * 1024 * 1024;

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

struct Cached {
    entry: Entry,
    used: u64,
}

struct WorkBudget {
    jobs: usize,
    bytes: usize,
}

struct Payload(String);

impl Payload {
    fn reserve(data: &str) -> Option<Self> {
        let mut budget = IN_FLIGHT.lock().unwrap();
        if budget.jobs >= WORK_JOBS || data.len() > WORK_BYTES - budget.bytes {
            return None;
        }
        budget.jobs += 1;
        budget.bytes += data.len();
        drop(budget);
        Some(Self(data.to_owned()))
    }
}

impl Drop for Payload {
    fn drop(&mut self) {
        let mut budget = IN_FLIGHT.lock().unwrap();
        budget.jobs -= 1;
        budget.bytes -= self.0.len();
    }
}

struct Job {
    key: String,
    payload: Payload,
    decode: Decode,
    lifetime: Weak<()>,
    done: ToUISender<Done>,
}

enum Decode {
    Photo(usize),
    Diagram(diagrams::Style, Arc<diagrams::Fonts>),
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
    entries: HashMap<String, Cached>,
    pixels: usize,
    clock: u64,
    retry: bool,
    lifetime: Arc<()>,
    arrived: ToUIReceiver<Done>,
}

impl Cache {
    /// The image under `key`, or `None` while it decodes or when it cannot be shown. On a miss
    /// `data` gives the base64 payload to decode in the background; [`Cache::poll`] collects it.
    pub fn get<'a>(
        &mut self,
        key: &str,
        max_side: usize,
        data: impl FnOnce() -> Option<&'a str>,
    ) -> Option<Decoded> {
        self.get_image(key, Decode::Photo(max_side.clamp(1, FULL_SIDE)), data)
    }

    pub fn get_diagram(
        &mut self,
        key: &str,
        source: &str,
        style: diagrams::Style,
        fonts: Arc<diagrams::Fonts>,
    ) -> Option<Decoded> {
        self.get_image(key, Decode::Diagram(style, fonts), || Some(source))
    }

    fn get_image<'a>(
        &mut self,
        key: &str,
        decode: Decode,
        data: impl FnOnce() -> Option<&'a str>,
    ) -> Option<Decoded> {
        self.clock += 1;
        if let Some(cached) = self.entries.get_mut(key) {
            cached.used = self.clock;
            return match &cached.entry {
                Entry::Ready(decoded) => Some(decoded.clone()),
                Entry::Pending | Entry::Failed => None,
            };
        }
        if self.entries.len() >= CACHE_LIMIT && !self.evict() {
            self.retry = true;
            return None;
        }
        let entry = match data().filter(|data| data.len() <= MAX_PAYLOAD) {
            Some(data) => {
                let Some(payload) = Payload::reserve(data) else {
                    self.retry = true;
                    return None;
                };
                let job = Job {
                    key: key.to_owned(),
                    payload,
                    decode,
                    lifetime: Arc::downgrade(&self.lifetime),
                    done: self.arrived.sender(),
                };
                if worker().send(job).is_ok() {
                    Entry::Pending
                } else {
                    Entry::Failed
                }
            }
            None => Entry::Failed,
        };
        self.entries.insert(
            key.to_owned(),
            Cached {
                entry,
                used: self.clock,
            },
        );
        None
    }

    /// Whether `key` is still being decoded.
    pub fn pending(&self, key: &str) -> bool {
        self.entries
            .get(key)
            .map_or(self.retry, |cached| matches!(cached.entry, Entry::Pending))
    }

    fn evict(&mut self) -> bool {
        let oldest = self
            .entries
            .iter()
            .filter(|(_, cached)| !matches!(cached.entry, Entry::Pending))
            .min_by_key(|(_, cached)| cached.used)
            .map(|(key, _)| key.clone());
        let Some(key) = oldest else { return false };
        if let Some(Cached {
            entry: Entry::Ready(decoded),
            ..
        }) = self.entries.remove(&key)
        {
            self.pixels -= decoded.width * decoded.height;
        }
        true
    }

    /// Collects finished images and reports when a redraw can show or request a picture.
    /// Call on [`Event::Signal`].
    pub fn poll(&mut self, cx: &mut Cx) -> bool {
        let mut redraw = std::mem::take(&mut self.retry);
        while let Ok(done) = self.arrived.try_recv() {
            if !self.pending(&done.key) {
                continue;
            }
            let entry = match done.image {
                Some(buffer) => {
                    let (width, height) = (buffer.width, buffer.height);
                    let pixels = width * height;
                    while self.pixels + pixels > CACHE_PIXELS && self.evict() {}
                    self.pixels += pixels;
                    Entry::Ready(Decoded {
                        texture: buffer.into_new_texture(cx),
                        width,
                        height,
                    })
                }
                None => Entry::Failed,
            };
            self.entries.get_mut(&done.key).unwrap().entry = entry;
            redraw = true;
        }
        redraw
    }

    /// Drops the textures, skips queued decodes and discards results from this view.
    pub fn clear(&mut self) {
        *self = Self::default();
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
fn worker() -> &'static Sender<Job> {
    static WORKER: OnceLock<Sender<Job>> = OnceLock::new();
    WORKER.get_or_init(|| {
        let (jobs, queue) = channel::<Job>();
        std::thread::Builder::new()
            .name("arco-images".into())
            .spawn(move || {
                for Job {
                    key,
                    payload,
                    decode: kind,
                    lifetime,
                    done,
                } in queue
                {
                    let image = if lifetime.strong_count() > 0 {
                        match kind {
                            Decode::Photo(max_side) => {
                                decode(&payload.0).map(|buffer| shrink(buffer, max_side))
                            }
                            Decode::Diagram(style, fonts) => diagrams::render(&payload.0, style, &fonts),
                        }
                    } else {
                        None
                    };
                    // Free queue capacity before waking any screens waiting for it.
                    drop(payload);
                    let _ = done.send(Done { key, image });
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
    if data.len() > MAX_PAYLOAD {
        return None;
    }
    let bytes = media::decode(data)?;
    if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        return decode_gif(&bytes);
    }
    if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        return decode_webp(&bytes);
    }
    let (width, height) = dimensions(&bytes)?;
    pixel_count(width, height, MAX_PIXELS)?;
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
    (pixel_count(buffer.width, buffer.height, MAX_PIXELS)? == buffer.data.len()).then_some(buffer)
}

fn pixel_count(width: usize, height: usize, limit: usize) -> Option<usize> {
    width
        .checked_mul(height)
        .filter(|&size| size > 0 && size <= limit)
}

fn decode_gif(bytes: &[u8]) -> Option<ImageBuffer> {
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    options.set_memory_limit(gif::MemoryLimit::Bytes(NonZeroU64::new(
        MAX_FRAME_PIXELS as u64 * 4,
    )?));
    options.check_frame_consistency(true);
    let mut decoder = options.read_info(bytes).ok()?;
    let (width, height) = (usize::from(decoder.width()), usize::from(decoder.height()));
    let pixels = pixel_count(width, height, MAX_FRAME_PIXELS)?;
    let frame = decoder.read_next_frame().ok()??;
    let (w, h) = (usize::from(frame.width), usize::from(frame.height));
    let (left, top) = (usize::from(frame.left), usize::from(frame.top));
    let frame_pixels = pixel_count(w, h, MAX_FRAME_PIXELS)?;
    if left + w > width || top + h > height || frame.buffer.len() != frame_pixels * 4 {
        return None;
    }

    // The first GIF frame can cover just part of its logical screen.
    let mut data = vec![0; pixels];
    for (y, row) in frame.buffer.chunks_exact(w * 4).enumerate() {
        let start = (top + y) * width + left;
        let (pixels, _) = row.as_chunks::<4>();
        for (out, &[r, g, b, a]) in data[start..start + w].iter_mut().zip(pixels) {
            *out = u32::from_be_bytes([a, r, g, b]);
        }
    }
    Some(ImageBuffer {
        width,
        height,
        data,
        animation: None,
    })
}

fn decode_webp(bytes: &[u8]) -> Option<ImageBuffer> {
    let size = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
    let bytes = bytes.get(..size.checked_add(8)?)?;
    let mut decoder = image_webp::WebPDecoder::new(Cursor::new(bytes)).ok()?;
    let (width, height) = decoder.dimensions();
    let (width, height) = (width as usize, height as usize);
    let pixels = pixel_count(width, height, MAX_FRAME_PIXELS)?;
    check_webp_frame(bytes.get(12..)?, (width, height), decoder.is_animated())?;
    let channels = if decoder.has_alpha() { 4 } else { 3 };
    let mut frame = vec![0; pixels * channels];
    decoder.read_image(&mut frame).ok()?;
    ImageBuffer::new(&frame, width, height).ok()
}

fn webp_chunk<'a>(bytes: &mut &'a [u8]) -> Option<(&'a [u8; 4], &'a [u8])> {
    let kind = bytes.get(..4)?.try_into().ok()?;
    let len = u32::from_le_bytes(bytes.get(4..8)?.try_into().ok()?) as usize;
    let payload = bytes.get(8..)?;
    let chunk = payload.get(..len)?;
    *bytes = payload.get(len.checked_add(len & 1)?..)?;
    Some((kind, chunk))
}

// In extended WebP, the VP8 stream can declare different dimensions from the outer canvas or
// animation frame. Check both before the decoder allocates memory for the inner stream.
fn check_webp_frame(mut chunks: &[u8], canvas: (usize, usize), animated: bool) -> Option<()> {
    let (kind, chunk) = webp_chunk(&mut chunks)?;
    if kind != b"VP8X" {
        return (webp_coded_dimensions(kind, chunk)? == canvas).then_some(());
    }
    while let Some((kind, chunk)) = webp_chunk(&mut chunks) {
        if animated && kind == b"ANMF" {
            let le24 = |at: usize| {
                Some(u32::from_le_bytes([
                    *chunk.get(at)?,
                    *chunk.get(at + 1)?,
                    *chunk.get(at + 2)?,
                    0,
                ]) as usize)
            };
            let frame_size = (le24(6)? + 1, le24(9)? + 1);
            let mut chunks = chunk.get(16..)?;
            let (mut kind, mut coded) = webp_chunk(&mut chunks)?;
            if kind == b"ALPH" {
                (kind, coded) = webp_chunk(&mut chunks)?;
                if kind != b"VP8 " {
                    return None;
                }
            }
            return (frame_size.0 <= canvas.0
                && frame_size.1 <= canvas.1
                && webp_coded_dimensions(kind, coded)? == frame_size)
                .then_some(());
        }
        if !animated && matches!(kind, b"VP8 " | b"VP8L") {
            return (webp_coded_dimensions(kind, chunk)? == canvas).then_some(());
        }
    }
    None
}

fn webp_coded_dimensions(kind: &[u8; 4], chunk: &[u8]) -> Option<(usize, usize)> {
    match kind {
        b"VP8 " if chunk.get(3..6)? == [0x9d, 0x01, 0x2a] => {
            let width = u16::from_le_bytes(chunk.get(6..8)?.try_into().ok()?) & 0x3fff;
            let height = u16::from_le_bytes(chunk.get(8..10)?.try_into().ok()?) & 0x3fff;
            Some((usize::from(width), usize::from(height)))
        }
        b"VP8L" if chunk.first() == Some(&0x2f) => {
            let header = u32::from_le_bytes(chunk.get(1..5)?.try_into().ok()?);
            Some((
                (header as usize & 0x3fff) + 1,
                ((header as usize >> 14) & 0x3fff) + 1,
            ))
        }
        _ => None,
    }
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

    const ANIMATED_GIF: &str = "R0lGODlhAgACAIEAAP8AAAAAAAAAAAAAACH/C05FVFNDQVBFMi4wAwEAAAAh+QQACgAAACwAAAAAAgACAAAIBgABCAQQEAAh+QQBCgABACwAAAAAAgACAIEAAP8AAAAAAAAAAAAIBgABCAQQEAA7";
    const ANIMATED_WEBP: &str = "UklGRoQAAABXRUJQVlA4WAoAAAACAAAAAQAAAQAAQU5JTQYAAAAAAAAAAABBTk1GKAAAAAAAAAAAAAEAAAEAAGQAAAJWUDhMDwAAAC8BQAAABxD9j/4HIqL/AQBBTk1GKAAAAAAAAAAAAAEAAAEAAGQAAABWUDhMDwAAAC8BQAAABxDR//4HIqL/AQA=";
    const ALPHA_WEBP: &str = "UklGRlgAAABXRUJQVlA4WAoAAAAQAAAAAQAAAQAAQUxQSAUAAAAAkJCQkABWUDggLAAAAJABAJ0BKgIAAgABQCYloAJ0ugADmAD+6tR+3Yu3Vb/8Cd/8Cd/8Cd/4AAAA";

    #[test]
    fn animated_images_show_the_first_frame() {
        let still_webp = "UklGRhwAAABXRUJQVlA4TA8AAAAvAUAAAAcQ/Y/+ByKi/wEA";
        for data in [ANIMATED_GIF, ANIMATED_WEBP, still_webp] {
            let buffer = decode(data).unwrap();
            assert_eq!((buffer.width, buffer.height), (2, 2));
            assert_eq!(buffer.data, [0xFFFF0000; 4]);
            assert!(buffer.animation.is_none());
        }
        let buffer = decode(ALPHA_WEBP).unwrap();
        assert!(buffer.data.iter().all(|pixel| pixel >> 24 == 0x90));
    }

    #[test]
    fn frame_decoders_check_canvas_and_coded_sizes() {
        let mut gif = media::decode(ANIMATED_GIF).unwrap();
        gif[6..10].copy_from_slice(&[0, 16, 0, 16]);
        assert!(decode_gif(&gif).is_none());

        let mut webp = media::decode(ANIMATED_WEBP).unwrap();
        webp[24..30].copy_from_slice(&[255, 15, 0, 255, 15, 0]);
        assert!(decode_webp(&webp).is_none());

        let mut webp = media::decode(ALPHA_WEBP).unwrap();
        let vp8 = webp.windows(4).position(|chunk| chunk == b"VP8 ").unwrap();
        // An extended 2 × 2 canvas cannot contain the mismatched VP8 stream.
        webp[vp8 + 14..vp8 + 18].copy_from_slice(&[255, 63, 255, 63]);
        assert!(decode_webp(&webp).is_none());
    }

    #[test]
    fn the_cache_keeps_recent_entries_and_deduplicates_requests() {
        let mut cache = Cache::default();
        for index in 0..CACHE_LIMIT {
            cache.get(&index.to_string(), THUMB_SIDE, || None);
        }
        cache.get("0", THUMB_SIDE, || panic!("cached failure was retried"));
        cache.get("new", THUMB_SIDE, || None);
        assert!(cache.entries.contains_key("0"));
        assert!(!cache.entries.contains_key("1"));
        assert_eq!(cache.entries.len(), CACHE_LIMIT);
    }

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
