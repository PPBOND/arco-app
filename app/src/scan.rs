//! Scanning the pairing QR code with the phone camera.
//!
//! Makepad delivers camera frames on its capture thread: the luminance plane on Android (YUV
//! 4:2:0) and packed YUYV on iOS, whatever format was chosen. Every fourth frame is searched for a
//! QR code; every third becomes a small grey preview. Only a code that holds a relay invitation,
//! or a pairing link with a pairing code, counts. It then fills the pairing form, where the user still sees the address
//! the code goes to and confirms, exactly as for a pasted link.

use std::sync::{Arc, Mutex};

use arco_mobile_core::{pairing, relay};
use makepad_widgets::*;

/// The long side the decoder looks at. Larger frames are sampled down to it.
const DECODE_SIDE: usize = 800;
/// The long side of the preview on screen.
const PREVIEW_SIDE: usize = 360;
/// A camera format near this width keeps the code sharp without slowing the decoder.
const PREFERRED_WIDTH: usize = 1280;

/// The grey brightness of one frame: `data[y * stride + x * step]` for each pixel.
#[derive(Debug, Clone, Copy)]
pub struct Luma<'a> {
    pub data: &'a [u8],
    pub width: usize,
    pub height: usize,
    pub stride: usize,
    pub step: usize,
}

impl Luma<'_> {
    fn at(&self, x: usize, y: usize) -> u8 {
        self.data[y * self.stride + x * self.step]
    }
}

/// A preview frame in BGRA, upright for a portrait phone.
#[derive(Debug, Clone, PartialEq)]
pub struct Preview {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u32>,
}

/// Finds the brightness plane in one camera frame. `packed_yuyv` is true on Apple platforms,
/// where Makepad always asks AVFoundation for YUYV.
pub fn luma(bytes: &[u8], width: usize, height: usize, packed_yuyv: bool) -> Option<Luma<'_>> {
    if width == 0 || height == 0 {
        return None;
    }
    if packed_yuyv {
        let stride = bytes.len() / height;
        return (stride >= width * 2).then_some(Luma {
            data: bytes,
            width,
            height,
            stride,
            step: 2,
        });
    }
    // Android hands over plane 0 alone. Rows may be padded, and the last one often is not, so
    // the plane is `stride * (height - 1) + width` or `stride * height` bytes long.
    let stride = (width..=width + 256).find(|&stride| {
        bytes.len() == stride * (height - 1) + width || bytes.len() == stride * height
    })?;
    Some(Luma {
        data: bytes,
        width,
        height,
        stride,
        step: 1,
    })
}

/// The relay invitation or pairing link in a QR code of the frame, if there is one.
pub fn find_pairing_link(luma: &Luma) -> Option<String> {
    let factor = luma.width.max(luma.height).div_ceil(DECODE_SIDE).max(1);
    let (width, height) = (luma.width / factor, luma.height / factor);
    let mut image = rqrr::PreparedImage::prepare_from_greyscale(width, height, |x, y| {
        luma.at(x * factor, y * factor)
    });
    image.detect_grids().into_iter().find_map(|grid| {
        let (_, text) = grid.decode().ok()?;
        let text = text.trim();
        // A relay invitation is checked in full, expiry included, on the pairing screen.
        if relay::invitation_text(text).is_some() {
            return Some(text.to_owned());
        }
        let link = pairing::parse_link(text).ok()?;
        link.code.is_some().then(|| text.to_owned())
    })
}

/// A small grey picture of the frame. Phone cameras deliver landscape frames, so a landscape
/// frame is turned a quarter clockwise to match the portrait screen.
pub fn preview(luma: &Luma) -> Preview {
    let factor = luma.width.max(luma.height).div_ceil(PREVIEW_SIDE).max(1);
    let (width, height) = (luma.width / factor, luma.height / factor);
    let grey = |x: usize, y: usize| {
        let value = u32::from(luma.at(x * factor, y * factor));
        0xFF00_0000 | (value << 16) | (value << 8) | value
    };
    if width <= height {
        let pixels = (0..height)
            .flat_map(|y| (0..width).map(move |x| (x, y)))
            .map(|(x, y)| grey(x, y))
            .collect();
        return Preview {
            width,
            height,
            pixels,
        };
    }
    // Clockwise: the output row r, column c shows source (x = r, y = height - 1 - c).
    let pixels = (0..width)
        .flat_map(|row| (0..height).map(move |column| (row, column)))
        .map(|(row, column)| grey(row, height - 1 - column))
        .collect();
    Preview {
        width: height,
        height: width,
        pixels,
    }
}

/// The back camera, or the first one, at a format the decoder reads well.
pub fn choose_camera(descs: &[VideoInputDesc]) -> Option<(VideoInputId, VideoFormatId)> {
    let device = descs
        .iter()
        .find(|desc| desc.name.to_lowercase().contains("back"))
        .or_else(|| descs.first())?;
    let usable = |format: &&VideoFormat| {
        !matches!(
            format.pixel_format,
            VideoPixelFormat::MJPEG | VideoPixelFormat::Unsupported(_)
        ) && format.height >= 480
    };
    let format = device
        .formats
        .iter()
        .filter(usable)
        .min_by_key(|format| format.width.abs_diff(PREFERRED_WIDTH))?;
    Some((device.input_id, format.format_id))
}

#[derive(Default)]
struct Shared {
    frames: u64,
    preview: Option<Preview>,
    found: Option<String>,
}

/// The camera side of the scan screen.
#[derive(Default)]
pub struct Scanner {
    shared: Arc<Mutex<Shared>>,
    /// Cameras Makepad reported, kept for when the permission arrives.
    cameras: Vec<VideoInputDesc>,
    registered: bool,
    running: bool,
}

impl Scanner {
    /// Hooks the frame callback in. Makepad then reports its cameras with a `VideoInputs` event.
    pub fn prepare(&mut self, cx: &mut Cx) {
        *self.shared.lock().unwrap() = Shared::default();
        if self.registered {
            return;
        }
        self.registered = true;
        let shared = self.shared.clone();
        let packed_yuyv = cfg!(any(target_os = "ios", target_os = "macos"));
        cx.video_input(0, move |buffer: VideoBufferRef| {
            let bytes: &[u8] = match buffer.data {
                VideoBufferRefData::U8(data) => data,
                // SAFETY: a u32 slice is readable as its bytes.
                VideoBufferRefData::U32(data) => unsafe {
                    std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), data.len() * 4)
                },
            };
            let Some(frame) = luma(bytes, buffer.format.width, buffer.format.height, packed_yuyv)
            else {
                return;
            };
            let count = {
                let mut shared = shared.lock().unwrap();
                if shared.found.is_some() {
                    return;
                }
                shared.frames += 1;
                shared.frames
            };
            if count % 3 == 0 {
                let picture = preview(&frame);
                shared.lock().unwrap().preview = Some(picture);
                SignalToUI::set_ui_signal();
            }
            if count % 4 == 1
                && let Some(link) = find_pairing_link(&frame)
            {
                shared.lock().unwrap().found = Some(link);
                SignalToUI::set_ui_signal();
            }
        });
    }

    /// Records the cameras Makepad found; starts the back one if the scan is waiting for them.
    pub fn set_cameras(&mut self, cx: &mut Cx, cameras: Vec<VideoInputDesc>, start: bool) {
        self.cameras = cameras;
        if start {
            self.start(cx);
        }
    }

    /// Starts the camera once permission is granted. Returns false while no camera is known.
    pub fn start(&mut self, cx: &mut Cx) -> bool {
        if self.running {
            return true;
        }
        let Some(input) = choose_camera(&self.cameras) else {
            return false;
        };
        cx.use_video_input(&[input]);
        self.running = true;
        true
    }

    pub fn stop(&mut self, cx: &mut Cx) {
        if self.running {
            cx.use_video_input(&[]);
            self.running = false;
        }
    }

    pub fn is_running(&self) -> bool {
        self.running
    }

    pub fn take_preview(&self) -> Option<Preview> {
        self.shared.lock().unwrap().preview.take()
    }

    pub fn take_found(&self) -> Option<String> {
        self.shared.lock().unwrap().found.take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use qrcodegen::{QrCode, QrCodeEcc};

    /// A grey camera-like frame with `text` as a QR code in the middle, `module` pixels per
    /// module, rows padded to `stride`.
    fn frame(text: &str, width: usize, height: usize, stride: usize, module: usize) -> Vec<u8> {
        let code = QrCode::encode_text(text, QrCodeEcc::Medium).unwrap();
        let side = (code.size() as usize + 8) * module;
        let (left, top) = ((width - side) / 2, (height - side) / 2);
        let mut bytes = vec![200u8; stride * height];
        for y in 0..side {
            for x in 0..side {
                let module_x = (x / module) as i32 - 4;
                let module_y = (y / module) as i32 - 4;
                let dark = code.get_module(module_x, module_y);
                bytes[(top + y) * stride + left + x] = if dark { 20 } else { 230 };
            }
        }
        bytes
    }

    #[test]
    fn a_pairing_link_in_a_camera_frame_is_found() {
        let link = "https://desk.tailnet.ts.net/#pair=1a2b3c4d";
        // A 1280 x 720 Android plane with padded rows; the last row is not padded.
        let mut bytes = frame(link, 1280, 720, 1344, 9);
        bytes.truncate(1344 * 719 + 1280);
        let plane = luma(&bytes, 1280, 720, false).unwrap();
        assert_eq!(plane.stride, 1344);
        assert_eq!(find_pairing_link(&plane).as_deref(), Some(link));
    }

    #[test]
    fn only_pairing_links_with_a_code_count() {
        for text in ["https://desk.example.test/", "hello", "http://8.8.8.8/#pair=1a2b3c4d"] {
            let bytes = frame(text, 640, 480, 640, 6);
            let plane = luma(&bytes, 640, 480, false).unwrap();
            assert_eq!(find_pairing_link(&plane), None, "{text}");
        }
    }

    #[test]
    fn a_relay_invitation_in_a_camera_frame_is_found() {
        // As long as a real invitation: a JSON package of about 350 characters.
        let invitation = format!("ARCO1.{}", "eyJ2IjoxLCJvcmlnaW4iOiJodHRwczovL3JlbGF5LmV4YW1wbGUub3JnIn0".repeat(5));
        let bytes = frame(&invitation, 1280, 720, 1280, 8);
        let plane = luma(&bytes, 1280, 720, false).unwrap();
        assert_eq!(find_pairing_link(&plane).as_deref(), Some(invitation.as_str()));
        let link = format!("https://web.example.org/relay.html#{invitation}");
        let bytes = frame(&link, 1280, 720, 1280, 8);
        let plane = luma(&bytes, 1280, 720, false).unwrap();
        assert_eq!(find_pairing_link(&plane).as_deref(), Some(link.as_str()));
    }

    #[test]
    fn packed_yuyv_frames_read_every_second_byte() {
        let link = "http://192.168.1.20:47600/#pair=00ff00ff";
        let grey = frame(link, 640, 480, 640, 6);
        // YUYV: Y U Y V for each pair of pixels, rows of 1280 bytes.
        let packed: Vec<u8> = grey.iter().flat_map(|&y| [y, 128]).collect();
        let plane = luma(&packed, 640, 480, true).unwrap();
        assert_eq!((plane.stride, plane.step), (1280, 2));
        assert_eq!(find_pairing_link(&plane).as_deref(), Some(link));
    }

    #[test]
    fn landscape_previews_turn_upright() {
        // 4 x 2 frame: top row 0..4, bottom row 10..14.
        let bytes = [0u8, 1, 2, 3, 10, 11, 12, 13];
        let plane = luma(&bytes, 4, 2, false).unwrap();
        let picture = preview(&plane);
        assert_eq!((picture.width, picture.height), (2, 4));
        let values: Vec<u32> = picture.pixels.iter().map(|pixel| pixel & 0xFF).collect();
        // Turned clockwise: the bottom-left source pixel comes first.
        assert_eq!(values, [10, 0, 11, 1, 12, 2, 13, 3]);
        assert!(luma(&bytes[..7], 4, 2, false).is_none());
    }

    #[test]
    fn the_back_camera_at_a_readable_size_is_chosen() {
        let format = |width: usize, height: usize, pixel_format| VideoFormat {
            format_id: LiveId::from_str(&format!("{width}x{height}")).into(),
            width,
            height,
            frame_rate: None,
            pixel_format,
        };
        let cameras = vec![
            VideoInputDesc {
                input_id: LiveId::from_str("front").into(),
                name: "Front Camera".into(),
                formats: vec![format(1280, 720, VideoPixelFormat::YUV420)],
            },
            VideoInputDesc {
                input_id: LiveId::from_str("back").into(),
                name: "Back Camera".into(),
                formats: vec![
                    format(4032, 3024, VideoPixelFormat::YUV420),
                    format(1920, 1080, VideoPixelFormat::MJPEG),
                    format(1280, 720, VideoPixelFormat::YUV420),
                    format(320, 240, VideoPixelFormat::YUV420),
                ],
            },
        ];
        let (input, chosen) = choose_camera(&cameras).unwrap();
        assert_eq!(input, LiveId::from_str("back").into());
        assert_eq!(chosen, LiveId::from_str("1280x720").into());
        assert!(choose_camera(&[]).is_none());
    }
}
