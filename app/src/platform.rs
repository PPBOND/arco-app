//! The few phone features Makepad does not cover, bridged per platform: picking an image, the
//! camera permission, moving the app to the back, the preferred language, Android's record of how
//! the app last ended, the iOS safe area and iOS lifecycle events.
//!
//! Results that arrive on another thread (a picked image, a permission answer, a lifecycle
//! notification) wait in this module and wake the UI with `SignalToUI`; the app collects them in
//! `handle_signal`. Desktop development builds offer none of these.

#[cfg(any(target_os = "android", target_os = "ios"))]
use std::sync::Mutex;
#[cfg(target_os = "ios")]
use std::sync::atomic::Ordering;

/// Where the app went last, as iOS reported it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub enum Lifecycle {
    Background,
    Foreground,
}

#[cfg(any(target_os = "android", target_os = "ios"))]
use makepad_widgets::SignalToUI;

/// What the image picker returned.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(not(any(target_os = "android", target_os = "ios")), allow(dead_code))]
pub enum Picked {
    Image {
        mime_type: &'static str,
        bytes: Vec<u8>,
    },
    Cancelled,
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "ios"), allow(dead_code))]
pub enum CameraAccess {
    Granted,
    /// Not decided yet, or Android cannot tell; asking shows the system prompt if it may.
    Unknown,
    /// Refused; only the system settings can change it.
    Denied,
}

#[cfg(any(target_os = "android", target_os = "ios"))]
static PICKED: Mutex<Option<Picked>> = Mutex::new(None);

#[cfg(any(target_os = "android", target_os = "ios"))]
fn deliver(picked: Picked) {
    *PICKED.lock().unwrap() = Some(picked);
    SignalToUI::set_ui_signal();
}

/// The hardware family displayed to the paired host.
pub fn device_model(_cx: &makepad_widgets::Cx) -> Option<String> {
    #[cfg(target_os = "android")]
    return android::device_model();
    #[cfg(target_os = "ios")]
    {
        let mut info = std::mem::MaybeUninit::<libc::utsname>::uninit();
        // SAFETY: successful uname initializes the NUL-terminated machine field.
        unsafe {
            if libc::uname(info.as_mut_ptr()) == 0 {
                let info = info.assume_init();
                if let Ok(model) = std::ffi::CStr::from_ptr(info.machine.as_ptr()).to_str()
                    && (model.starts_with("iPhone") || model.starts_with("iPad"))
                {
                    return Some(model.to_owned());
                }
            }
        }
        if let makepad_widgets::OsType::Ios(params) = _cx.os_type() {
            return Some(params.device_model.clone());
        }
        None
    }
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    None
}

/// The build and the phone, the first line of a crash report.
pub fn about(cx: &makepad_widgets::Cx) -> String {
    let app = concat!("Arco Mobile ", env!("CARGO_PKG_VERSION"));
    let model = device_model(cx).unwrap_or_default();
    match cx.os_type() {
        makepad_widgets::OsType::Android(params) => format!(
            "{app} · Android {} ({}) · {model}",
            params.android_version, params.build_number
        ),
        _ => format!("{app} · {model}"),
    }
}

/// Android's records of the app's abnormal ends after `after`, for [`crate::diagnostics`].
pub fn exits(_after: u64) -> String {
    #[cfg(target_os = "android")]
    if let Some(json) = android::exits(_after) {
        return json;
    }
    "[]".to_owned()
}

pub fn system_dark() -> bool {
    #[cfg(target_os = "android")]
    return android::system_dark();
    #[cfg(target_os = "ios")]
    return ios::system_dark();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    false
}

/// The colors, as `0xRRGGBB`, of the system's bars above and below the app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Bars {
    pub top: u32,
    pub bottom: u32,
    /// The clock and the icons are light, for a dark page.
    pub light_ink: bool,
}

/// Android draws its bars beside the app; on iOS the page reaches under them.
pub fn paint_bars(_bars: Bars) {
    #[cfg(target_os = "android")]
    android::paint_bars(_bars);
}

/// The phone's night mode or language changed since the last call. Android tells a running app;
/// iOS restarts it for a new language.
pub fn take_system_change() -> bool {
    #[cfg(target_os = "android")]
    return android::SYSTEM_CHANGED.swap(false, std::sync::atomic::Ordering::Relaxed);
    #[cfg(not(target_os = "android"))]
    false
}

/// The phone has a system image picker and a camera bridge.
pub fn is_phone() -> bool {
    cfg!(any(target_os = "android", target_os = "ios"))
}

/// The picker's answer, once.
/// The phone's preferred language as a BCP 47 tag, when the platform reports one. Desktop
/// development builds read `ARCO_MOBILE_LANG` (for example `en`) and otherwise report none.
pub fn preferred_language() -> Option<String> {
    #[cfg(target_os = "android")]
    return android::preferred_language();
    #[cfg(target_os = "ios")]
    return ios::preferred_language();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    std::env::var("ARCO_MOBILE_LANG").ok()
}

/// What the picker reports when it cannot start or read the image.
#[cfg(any(target_os = "android", target_os = "ios"))]
fn picker_unavailable() -> String {
    arco_mobile_core::tr!("无法打开图片选择器。", "The image picker is not available.").into()
}

#[cfg(any(target_os = "android", target_os = "ios"))]
fn unreadable_image() -> String {
    arco_mobile_core::tr!("无法读取这张图片。", "The image could not be read.").into()
}

pub fn take_picked() -> Option<Picked> {
    #[cfg(any(target_os = "android", target_os = "ios"))]
    return PICKED.lock().unwrap().take();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    None
}

/// Opens the system image picker. The answer arrives through [`take_picked`].
pub fn pick_image() {
    #[cfg(target_os = "android")]
    android::pick_image();
    #[cfg(target_os = "ios")]
    ios::pick_image();
}

pub fn camera_access() -> CameraAccess {
    #[cfg(target_os = "android")]
    return android::camera_access();
    #[cfg(target_os = "ios")]
    return ios::camera_access();
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    CameraAccess::Granted
}

/// Asks for the camera. The screen polls [`camera_access`] for the answer.
pub fn request_camera() {
    #[cfg(target_os = "android")]
    android::request_camera();
    #[cfg(target_os = "ios")]
    ios::request_camera();
}

/// Android: moves the task to the back, as Android does for a launcher activity when Back finds
/// nothing to close.
pub fn move_task_to_back() {
    #[cfg(target_os = "android")]
    android::move_task_to_back();
}

/// iOS: the window's safe-area insets in points, top and bottom.
pub fn safe_area_insets() -> Option<(f64, f64)> {
    #[cfg(target_os = "ios")]
    return ios::safe_area_insets();
    #[cfg(not(target_os = "ios"))]
    None
}

/// iOS: starts observing background and foreground notifications. The pinned Makepad backend
/// does not send `Background` or `Foreground` on iOS.
pub fn observe_lifecycle() {
    #[cfg(target_os = "ios")]
    ios::observe_lifecycle();
}

/// iOS: the latest move to the background or the foreground since the last call. Only the
/// latest counts: a quick switch away and back ends in the foreground.
pub fn take_lifecycle() -> Option<Lifecycle> {
    #[cfg(target_os = "ios")]
    return match ios::LIFECYCLE.swap(0, Ordering::SeqCst) {
        ios::BACKGROUND => Some(Lifecycle::Background),
        ios::FOREGROUND => Some(Lifecycle::Foreground),
        _ => None,
    };
    #[cfg(not(target_os = "ios"))]
    None
}

#[cfg(target_os = "android")]
pub(crate) mod android {
    use jni::{
        JNIEnv,
        objects::{JByteArray, JClass, JObject, JString, JValue},
    };
    use makepad_widgets::makepad_platform::os::linux::android::android_jni;

    use super::{CameraAccess, Picked, deliver, picker_unavailable, unreadable_image};

    const CAMERA: &str = "android.permission.CAMERA";
    /// Any ID: the result comes back through Makepad's permission event, which knows only the
    /// microphone, so the screen polls the permission instead.
    const CAMERA_REQUEST: i32 = 0x4152;

    /// Runs `call` on Makepad's activity, clearing any Java exception it left behind.
    pub(crate) fn with_activity(call: impl FnOnce(&mut JNIEnv<'_>, &JObject<'_>)) {
        // SAFETY: Makepad attaches this thread to the JVM. The activity is its global reference: only
        // this thread, the render thread, deletes it, after it has switched to the next activity.
        unsafe {
            let raw = android_jni::attach_jni_env();
            let Ok(mut env) = JNIEnv::from_raw(raw as *mut jni::sys::JNIEnv) else {
                return;
            };
            let activity =
                JObject::from_raw(makepad_android_state::get_activity() as jni::sys::jobject);
            if activity.is_null() {
                return;
            }
            // This thread never returns to Java, which would free the references a call leaves.
            let _ = env.with_local_frame(24, |env| -> jni::errors::Result<()> {
                call(env, &activity);
                Ok(())
            });
            if env.exception_check().unwrap_or(false) {
                let _ = env.exception_clear();
            }
        }
    }

    pub(super) static SYSTEM_CHANGED: std::sync::atomic::AtomicBool =
        std::sync::atomic::AtomicBool::new(false);

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_makepad_android_MakepadNative_arcoThemeChanged(
        _env: JNIEnv,
        _class: JClass,
    ) {
        SYSTEM_CHANGED.store(true, std::sync::atomic::Ordering::Relaxed);
        super::SignalToUI::set_ui_signal();
    }

    pub fn system_dark() -> bool {
        let mut dark = false;
        with_activity(|env, activity| {
            dark = env.call_method(activity, "arcoSystemDark", "()Z", &[])
                .and_then(|v| v.z()).unwrap_or(false);
        });
        dark
    }

    pub fn paint_bars(bars: super::Bars) {
        let color = |rgb: u32| JValue::Int((rgb | 0xFF00_0000) as i32);
        let ink = JValue::Bool(bars.light_ink.into());
        with_activity(|env, activity| {
            let _ = env.call_method(
                activity,
                "arcoBars",
                "(IIZ)V",
                &[color(bars.top), color(bars.bottom), ink],
            );
        });
    }

    pub fn pick_image() {
        let mut started = false;
        with_activity(|env, activity| {
            started = env
                .call_method(activity, "arcoPickImage", "()V", &[])
                .is_ok();
        });
        if !started {
            deliver(Picked::Failed(picker_unavailable()));
        }
    }

    pub fn device_model() -> Option<String> {
        let mut model = None;
        with_activity(|env, _| {
            let Ok(value) = env
                .get_static_field("android/os/Build", "MODEL", "Ljava/lang/String;")
                .and_then(|field| field.l())
            else {
                return;
            };
            if !value.is_null() {
                model = env.get_string(&JString::from(value)).ok().map(String::from);
            }
        });
        model.filter(|name| !name.trim().is_empty() && !name.eq_ignore_ascii_case("unknown"))
    }

    /// `Locale.getDefault().toLanguageTag()`, such as `zh-CN` or `en-US`.
    pub fn preferred_language() -> Option<String> {
        let mut tag = None;
        with_activity(|env, _activity| {
            let Ok(locale) = env
                .call_static_method("java/util/Locale", "getDefault", "()Ljava/util/Locale;", &[])
                .and_then(|value| value.l())
            else {
                return;
            };
            let Ok(text) = env
                .call_method(&locale, "toLanguageTag", "()Ljava/lang/String;", &[])
                .and_then(|value| value.l())
            else {
                return;
            };
            tag = env.get_string(&JString::from(text)).ok().map(String::from);
        });
        tag
    }

    pub fn exits(after: u64) -> Option<String> {
        let mut json = None;
        with_activity(|env, activity| {
            let after = JValue::Long(after.try_into().unwrap_or(i64::MAX));
            let Ok(text) = env
                .call_method(activity, "arcoExits", "(J)Ljava/lang/String;", &[after])
                .and_then(|value| value.l())
            else {
                return;
            };
            json = env.get_string(&JString::from(text)).ok().map(String::from);
        });
        json
    }

    pub fn camera_access() -> CameraAccess {
        // SAFETY: Makepad's helper calls `checkPermission` on its activity.
        match unsafe { android_jni::to_java_check_permission(CAMERA) } {
            1 => CameraAccess::Granted,
            _ => CameraAccess::Unknown,
        }
    }

    pub fn request_camera() {
        // SAFETY: Makepad's helper calls `requestPermission` on its activity.
        unsafe { android_jni::to_java_request_permission(CAMERA, CAMERA_REQUEST) };
    }

    pub fn move_task_to_back() {
        with_activity(|env, activity| {
            let _ = env.call_method(activity, "moveTaskToBack", "(Z)Z", &[JValue::Bool(1)]);
        });
    }

    /// `MakepadNative.arcoImagePicked`, called by the patched activity with an upright JPEG, an
    /// error, or neither when the user cancelled.
    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_makepad_android_MakepadNative_arcoImagePicked(
        mut env: JNIEnv,
        _class: JClass,
        jpeg: JByteArray,
        error: JString,
    ) {
        let picked = if !jpeg.is_null() {
            match env.convert_byte_array(&jpeg) {
                Ok(bytes) => Picked::Image {
                    mime_type: "image/jpeg",
                    bytes,
                },
                Err(failure) => Picked::Failed(failure.to_string()),
            }
        } else if !error.is_null() {
            Picked::Failed(
                env.get_string(&error)
                    .map(String::from)
                    .unwrap_or_else(|_| unreadable_image()),
            )
        } else {
            Picked::Cancelled
        };
        deliver(picked);
    }
}

#[cfg(target_os = "ios")]
mod ios {
    use std::{
        ffi::c_void,
        sync::{
            OnceLock,
            atomic::{AtomicU8, Ordering},
        },
    };

    use makepad_widgets::{
        SignalToUI,
        makepad_platform::makepad_objc_sys::{
            class,
            declare::ClassDecl,
            msg_send, objc_block,
            runtime::{BOOL, NO, Object, Sel, YES},
            sel, sel_impl,
        },
    };

    use super::{CameraAccess, Picked, deliver, picker_unavailable, unreadable_image};

    type Id = *mut Object;
    const NIL: Id = std::ptr::null_mut();
    /// The long side Arco sends, the size agents work with best.
    const MAX_SIDE: f64 = 1568.0;

    pub const BACKGROUND: u8 = 1;
    pub const FOREGROUND: u8 = 2;
    /// The latest notification not yet collected: 0, [`BACKGROUND`] or [`FOREGROUND`].
    pub static LIFECYCLE: AtomicU8 = AtomicU8::new(0);

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    unsafe extern "C" {
        // Read by `objc_block!`.
        static _NSConcreteStackBlock: [*const c_void; 32];
    }

    #[link(name = "UIKit", kind = "framework")]
    unsafe extern "C" {
        static UIApplicationDidEnterBackgroundNotification: Id;
        static UIApplicationWillEnterForegroundNotification: Id;
        fn UIImageJPEGRepresentation(image: Id, quality: f64) -> Id;
        fn UIGraphicsBeginImageContextWithOptions(size: CGSize, opaque: BOOL, scale: f64);
        fn UIGraphicsGetImageFromCurrentImageContext() -> Id;
        fn UIGraphicsEndImageContext();
    }

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeVideo: Id;
    }

    unsafe fn ns_string(text: &std::ffi::CStr) -> Id {
        unsafe { msg_send![class!(NSString), stringWithUTF8String: text.as_ptr()] }
    }

    unsafe fn key_window() -> Id {
        unsafe {
            let app: Id = msg_send![class!(UIApplication), sharedApplication];
            if app.is_null() {
                return NIL;
            }
            let windows: Id = msg_send![app, windows];
            if windows.is_null() {
                return NIL;
            }
            msg_send![windows, firstObject]
        }
    }

    pub fn system_dark() -> bool {
        // SAFETY: UIKit is queried on the main thread. UIUserInterfaceStyleDark is 2.
        unsafe {
            let window = key_window();
            if window.is_null() {
                return false;
            }
            let traits: Id = msg_send![window, traitCollection];
            let style: isize = msg_send![traits, userInterfaceStyle];
            style == 2
        }
    }

    pub fn safe_area_insets() -> Option<(f64, f64)> {
        // SAFETY: Makepad runs the app on the main thread, where UIKit may be called. Each object
        // is checked for nil; `getValue:size:` writes the 32 bytes of UIEdgeInsets { top, left,
        // bottom, right } into a buffer of that size, which avoids struct-return conventions.
        unsafe {
            let window = key_window();
            if window.is_null() {
                return None;
            }
            let value: Id = msg_send![window, valueForKey: ns_string(c"safeAreaInsets")];
            if value.is_null() {
                return None;
            }
            let mut insets = [0f64; 4];
            let size = std::mem::size_of_val(&insets);
            let () =
                msg_send![value, getValue: insets.as_mut_ptr().cast::<c_void>() size: size];
            Some((insets[0], insets[2]))
        }
    }

    /// The first of `NSLocale.preferredLanguages`, such as `zh-Hans-CN` or `en-US`.
    pub fn preferred_language() -> Option<String> {
        // SAFETY: class methods and an NSString accessor; each object is checked for nil and the
        // UTF-8 buffer is copied before the autoreleased string can go away.
        unsafe {
            let languages: Id = msg_send![class!(NSLocale), preferredLanguages];
            if languages.is_null() {
                return None;
            }
            let first: Id = msg_send![languages, firstObject];
            if first.is_null() {
                return None;
            }
            let utf8: *const std::ffi::c_char = msg_send![first, UTF8String];
            if utf8.is_null() {
                return None;
            }
            Some(std::ffi::CStr::from_ptr(utf8).to_string_lossy().into_owned())
        }
    }

    pub fn observe_lifecycle() {
        static OBSERVING: OnceLock<()> = OnceLock::new();
        OBSERVING.get_or_init(|| {
            // SAFETY: NSNotificationCenter copies the blocks and keeps them; the closures only
            // touch statics.
            unsafe {
                let center: Id = msg_send![class!(NSNotificationCenter), defaultCenter];
                let background = objc_block!(move |_note: Id| {
                    LIFECYCLE.store(BACKGROUND, Ordering::SeqCst);
                    SignalToUI::set_ui_signal();
                });
                let _: Id = msg_send![center, addObserverForName: UIApplicationDidEnterBackgroundNotification object: NIL queue: NIL usingBlock: &background];
                let foreground = objc_block!(move |_note: Id| {
                    LIFECYCLE.store(FOREGROUND, Ordering::SeqCst);
                    SignalToUI::set_ui_signal();
                });
                let _: Id = msg_send![center, addObserverForName: UIApplicationWillEnterForegroundNotification object: NIL queue: NIL usingBlock: &foreground];
            }
        });
    }

    pub fn camera_access() -> CameraAccess {
        // SAFETY: a class method returning AVAuthorizationStatus (NSInteger).
        let status: isize =
            unsafe { msg_send![class!(AVCaptureDevice), authorizationStatusForMediaType: AVMediaTypeVideo] };
        match status {
            3 => CameraAccess::Granted,
            0 => CameraAccess::Unknown,
            _ => CameraAccess::Denied,
        }
    }

    pub fn request_camera() {
        // SAFETY: AVFoundation copies the completion block; it only wakes the UI, which then
        // reads the status again.
        unsafe {
            let handler = objc_block!(move |_granted: BOOL| {
                SignalToUI::set_ui_signal();
            });
            let () = msg_send![class!(AVCaptureDevice), requestAccessForMediaType: AVMediaTypeVideo completionHandler: &handler];
        }
    }

    /// The picker's delegate, created once and kept for the life of the app (UIKit holds
    /// delegates weakly).
    fn delegate() -> Id {
        static DELEGATE: OnceLock<usize> = OnceLock::new();
        *DELEGATE.get_or_init(|| {
            // SAFETY: declares a plain NSObject subclass with the two delegate methods.
            unsafe {
                let mut decl = ClassDecl::new("ArcoImagePickerDelegate", class!(NSObject))
                    .expect("the delegate class is declared once");
                decl.add_method(
                    sel!(imagePickerController:didFinishPickingMediaWithInfo:),
                    did_pick as extern "C" fn(&Object, Sel, Id, Id),
                );
                decl.add_method(
                    sel!(imagePickerControllerDidCancel:),
                    did_cancel as extern "C" fn(&Object, Sel, Id),
                );
                let class = decl.register();
                let delegate: Id = msg_send![class, new];
                delegate as usize
            }
        }) as Id
    }

    pub fn pick_image() {
        // SAFETY: UIKit calls on the main thread; the root view controller presents the
        // photo library picker, which needs no permission on iOS 11 and later.
        unsafe {
            let window = key_window();
            let root: Id = if window.is_null() {
                NIL
            } else {
                msg_send![window, rootViewController]
            };
            if root.is_null() {
                deliver(Picked::Failed(picker_unavailable()));
                return;
            }
            let picker: Id = msg_send![class!(UIImagePickerController), new];
            // UIImagePickerControllerSourceTypePhotoLibrary
            let () = msg_send![picker, setSourceType: 0isize];
            let () = msg_send![picker, setDelegate: delegate()];
            let () = msg_send![root, presentViewController: picker animated: YES completion: NIL];
        }
    }

    extern "C" fn did_pick(_this: &Object, _sel: Sel, picker: Id, info: Id) {
        // SAFETY: UIKit passes the picker and its info dictionary on the main thread.
        let picked = unsafe {
            let image: Id =
                msg_send![info, objectForKey: ns_string(c"UIImagePickerControllerOriginalImage")];
            match scaled_jpeg(image) {
                Some(bytes) => Picked::Image {
                    mime_type: "image/jpeg",
                    bytes,
                },
                None => Picked::Failed(unreadable_image()),
            }
        };
        // SAFETY: as above.
        unsafe {
            let () = msg_send![picker, dismissViewControllerAnimated: YES completion: NIL];
        }
        deliver(picked);
    }

    extern "C" fn did_cancel(_this: &Object, _sel: Sel, picker: Id) {
        // SAFETY: UIKit passes the picker on the main thread.
        unsafe {
            let () = msg_send![picker, dismissViewControllerAnimated: YES completion: NIL];
        }
        deliver(Picked::Cancelled);
    }

    /// Draws the image upright at most [`MAX_SIDE`] long and encodes it as JPEG quality 85.
    unsafe fn scaled_jpeg(image: Id) -> Option<Vec<u8>> {
        if image.is_null() {
            return None;
        }
        unsafe {
            let size: CGSize = msg_send![image, size];
            let long_side = size.width.max(size.height);
            if long_side <= 0.0 {
                return None;
            }
            let scale = (MAX_SIDE / long_side).min(1.0);
            let target = CGSize {
                width: (size.width * scale).round().max(1.0),
                height: (size.height * scale).round().max(1.0),
            };
            UIGraphicsBeginImageContextWithOptions(target, NO, 1.0);
            let rect = CGRect {
                origin: CGPoint { x: 0.0, y: 0.0 },
                size: target,
            };
            let () = msg_send![image, drawInRect: rect];
            let scaled = UIGraphicsGetImageFromCurrentImageContext();
            UIGraphicsEndImageContext();
            if scaled.is_null() {
                return None;
            }
            let data = UIImageJPEGRepresentation(scaled, 0.85);
            if data.is_null() {
                return None;
            }
            let length: usize = msg_send![data, length];
            let bytes: *const u8 = msg_send![data, bytes];
            if bytes.is_null() {
                return None;
            }
            Some(std::slice::from_raw_parts(bytes, length).to_vec())
        }
    }
}
