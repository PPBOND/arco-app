//! The camera that scans a pairing code, the image picker and what else the phone reports.

use super::*;

impl App {
    /// Opens the camera for the pairing QR code, asking for access first when needed.
    pub(super) fn begin_scan(&mut self, cx: &mut Cx) {
        self.scanner.prepare(cx);
        self.state.scan_status = scan_aim().into();
        match platform::camera_access() {
            CameraAccess::Granted => {
                self.scanner.start(cx);
            }
            CameraAccess::Unknown => {
                platform::request_camera();
                self.state.scan_status = scan_ask().into();
            }
            CameraAccess::Denied => self.state.scan_status = scan_denied().into(),
        }
        cx.stop_timer(self.scan_timer);
        self.scan_timer = cx.start_interval(0.5);
    }

    pub(super) fn end_scan(&mut self, cx: &mut Cx) {
        cx.stop_timer(self.scan_timer);
        self.scan_timer = Timer::default();
        self.scanner.stop(cx);
    }

    /// While the scan screen is open, starts the camera once access is granted and Makepad has
    /// reported its cameras.
    pub(super) fn poll_camera(&mut self, cx: &mut Cx) {
        if self.state.screen != Screen::Scan {
            self.end_scan(cx);
            return;
        }
        if self.scanner.is_running() {
            return;
        }
        let status = match platform::camera_access() {
            CameraAccess::Granted if self.scanner.start(cx) => scan_aim(),
            CameraAccess::Granted => tr!("正在打开摄像头…", "Starting the camera…"),
            CameraAccess::Unknown => scan_ask(),
            CameraAccess::Denied => scan_denied(),
        };
        if self.state.scan_status != status {
            self.state.scan_status = status.into();
            self.ui.redraw(cx);
        }
    }

    /// Results the camera, the image picker and iOS lifecycle notifications left behind.
    pub(super) fn collect_platform(&mut self, cx: &mut Cx) -> bool {
        let mut changed = false;
        if let Some(preview) = self.scanner.take_preview() {
            changed = true;
            self.show_preview(cx, preview);
        }
        if let Some(link) = self.scanner.take_found() {
            changed = true;
            self.end_scan(cx);
            self.state.pair.set_link(link);
            if self.state.screen == Screen::Scan {
                self.back(cx);
            }
            self.state.toast(
                tr!(
                    "已识别二维码。请核对下方地址，再开始配对。",
                    "Code scanned. Check the address below, then pair."
                ),
                false,
            );
        }
        if let Some(answer) = crate::services::take_unlock() {
            changed = true;
            self.on_unlock(answer);
        }
        if let Some(opened) = crate::services::take_opened() {
            changed = true;
            let (computer, thread) = opened;
            self.on_opened(computer, thread);
        }
        if let Some(shared) = crate::services::take_shared() {
            changed = true;
            self.on_shared(shared);
        }
        if let Some(saved) = crate::services::take_saved() {
            changed = true;
            self.on_saved(saved);
        }
        if let Some(picked) = platform::take_picked() {
            changed = true;
            self.on_picked(picked);
        }
        match platform::take_lifecycle() {
            Some(Lifecycle::Background) => self.handle_background(cx),
            Some(Lifecycle::Foreground) => self.handle_foreground(cx),
            None => return changed,
        }
        true
    }

    pub(super) fn show_preview(&mut self, cx: &mut Cx, preview: crate::scan::Preview) {
        let size = (preview.width, preview.height);
        let texture = match &self.scan_texture {
            Some(texture) if texture.get_format(cx).vec_width_height() == Some(size) => {
                texture.put_back_vec_u32(cx, preview.pixels, None);
                texture.clone()
            }
            _ => {
                let texture = Texture::new_with_format(
                    cx,
                    TextureFormat::VecBGRAu8_32 {
                        width: preview.width,
                        height: preview.height,
                        data: Some(preview.pixels),
                        updated: TextureUpdated::Full,
                    },
                );
                self.scan_texture = Some(texture.clone());
                texture
            }
        };
        self.ui
            .image(ids!(screens.scan.preview))
            .set_texture(cx, Some(texture));
    }

    /// An image the system picker returned goes into the draft it was opened for.
    pub(super) fn on_picked(&mut self, picked: Picked) {
        let key = self.state.image_for.take();
        match picked {
            Picked::Image { mime_type, bytes } => {
                let result = match (key, self.state.session_mut()) {
                    (Some(key), Some(session)) => {
                        Some(session.attach_image(&key, mime_type, &bytes))
                    }
                    _ => None,
                };
                self.report(result);
            }
            Picked::Cancelled => {}
            Picked::Failed(error) => self.state.toast(error, true),
        }
    }
}

pub(super) fn scan_aim() -> &'static str {
    tr!(
        "把摄像头对准电脑上「远程访问」里显示的二维码。",
        "Point the camera at the QR code in the desktop app's remote access settings."
    )
}

pub(super) fn scan_ask() -> &'static str {
    tr!(
        "扫码需要摄像头权限。如果没有弹出授权提示，请在系统设置里为 Arco Mobile 打开摄像头，或改为粘贴邀请。",
        "Allow camera access to scan the code. If no prompt appears, turn the camera on for Arco Mobile in the system settings, or paste the invitation instead."
    )
}

pub(super) fn scan_denied() -> &'static str {
    tr!(
        "Arco Mobile 的摄像头权限已关闭。请在系统设置里打开，或改为粘贴邀请。",
        "Camera access is off for Arco Mobile. Turn it on in the system settings, or paste the invitation instead."
    )
}
