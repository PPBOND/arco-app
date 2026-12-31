//! What the phone does for the app besides drawing: feedback under the finger, its screen lock,
//! and notifications while the app is in the background. `PhoneServices.java` is the Android half.
//! Answers arrive on another thread, wait here and wake the app, like those of
//! [`crate::platform`].

use std::sync::Mutex;

use makepad_widgets::SignalToUI;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Services {
    /// It keeps the connection in the background and shows notifications.
    pub notices: bool,
    /// It can ask for the screen lock.
    pub lock: bool,
    pub haptics: bool,
    /// It hands files and texts to other apps and saves files on the phone.
    pub exchange: bool,
}

/// iOS suspends an app soon after it left the screen, and asking for its screen lock still has to
/// be tried on a device: the settings offer neither there. Debug builds of the desktop offer
/// everything, to lay the settings out.
pub const fn offered() -> Services {
    let all = cfg!(target_os = "android") || cfg!(all(debug_assertions, not(target_os = "ios")));
    Services {
        notices: all,
        lock: all,
        haptics: all || cfg!(target_os = "ios"),
        exchange: all,
    }
}

// --- feedback -------------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Feel {
    /// A choice moved, such as a tab or a stop of a slider.
    Tick,
    /// Something was sent or decided.
    Tap,
    /// Something was refused or failed.
    Refused,
}

pub fn feel(_kind: Feel) {
    #[cfg(target_os = "android")]
    android::feel(_kind);
    #[cfg(target_os = "ios")]
    ios::feel(_kind);
}

/// Android itself answers a long press; this turns that off and on.
pub fn set_haptics(_on: bool) {
    #[cfg(target_os = "android")]
    android::flag("setFeedback", _on);
}

// --- the screen lock ------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub enum Unlock {
    Yes,
    /// The user gave up, or Android could not ask.
    No,
    /// The phone has no screen lock.
    NothingToAsk,
}

static UNLOCK: Mutex<Option<Unlock>> = Mutex::new(None);

fn answer(unlock: Unlock) {
    *UNLOCK.lock().unwrap() = Some(unlock);
    SignalToUI::set_ui_signal();
}

pub fn can_unlock() -> bool {
    #[cfg(target_os = "android")]
    return android::can_unlock();
    #[cfg(not(target_os = "android"))]
    offered().lock
}

/// Asks for a fingerprint, a face or the screen lock. [`take_unlock`] has the answer later.
pub fn unlock(_title: &str) {
    #[cfg(target_os = "android")]
    android::unlock(_title);
    #[cfg(not(target_os = "android"))]
    answer(Unlock::Yes);
}

pub fn take_unlock() -> Option<Unlock> {
    UNLOCK.lock().unwrap().take()
}

/// Keeps the app's page out of the list of recent apps.
pub fn hide_in_recents(_hide: bool) {
    #[cfg(target_os = "android")]
    android::flag("hideInRecents", _hide);
}

// --- notifications --------------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "android"), allow(dead_code))]
pub enum NoticeAccess {
    Allowed,
    /// The phone may still show its question.
    Askable,
    /// Only the phone's settings can allow them.
    Denied,
}

pub fn notice_access() -> NoticeAccess {
    #[cfg(target_os = "android")]
    return android::notice_access();
    #[cfg(not(target_os = "android"))]
    NoticeAccess::Allowed
}

/// Asks for notifications, or opens the phone's settings when it may not ask any more. The app is
/// resumed afterwards and reads [`notice_access`] again.
pub fn ask_notices() {
    #[cfg(target_os = "android")]
    android::command("askNotices");
}

/// Shows a notification about a conversation or a workflow on `computer`.
pub fn tell(_notice: &crate::notices::Notice, _computer: &str) {
    #[cfg(target_os = "android")]
    android::tell(_notice, _computer);
}

pub fn forget_notices() {
    #[cfg(target_os = "android")]
    android::command("forgetNotices");
}

/// Keeps the connection in the background with a quiet notification that says so, or no longer.
pub fn watch(_title: Option<&str>) {
    #[cfg(target_os = "android")]
    match _title {
        Some(title) => android::watch(title),
        None => android::command("stopWatching"),
    }
}

// --- other apps -----------------------------------------------------------------------------------

/// What happens to a file that came from the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Take {
    Play,
    /// It stays on the phone: a picture in the gallery, anything else in the downloads.
    Save,
    /// The user picks an app for it.
    Share,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Web {
    Open,
    Download,
    Play,
}

/// Show the actual destination before asking the phone to contact an external site.
pub fn web_host(url: &str) -> Option<&str> {
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    (url.len() <= 8192
        && (scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
        && !host.is_empty()
        && !host.contains(['@', '%'])
        && !url.contains('\\')
        && !url.chars().any(|c| {
            c.is_control()
                || c.is_whitespace()
                || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        }))
    .then_some(host)
}

pub fn web(_url: &str, _action: Web) {
    #[cfg(target_os = "android")]
    if web_host(_url).is_some() {
        use arco_mobile_core::tr;
        let (method, error) = match _action {
            Web::Open => ("open", tr!("无法打开网页", "Could not open the page")),
            Web::Download => (
                "download",
                tr!("无法开始下载", "Could not start the download"),
            ),
            Web::Play => (
                "play",
                tr!(
                    "无法播放此视频，请尝试下载后打开",
                    "Cannot play this video. Try downloading it."
                ),
            ),
        };
        android::texts(
            "webLink",
            &[
                _url,
                method,
                tr!("关闭", "Close"),
                error,
                tr!("已加入系统下载队列", "Added to Android downloads"),
            ],
        );
    }
}

pub fn is_video(path: &str) -> bool {
    mime_type(path.split(['?', '#']).next().unwrap_or_default()).starts_with("video/")
}

/// What another app shared with Arco.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Shared {
    pub text: String,
    /// Upright JPEGs.
    pub pictures: Vec<Vec<u8>>,
    /// Pictures that could not be read, or were more than a message takes.
    pub missed: usize,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);
static SAVED: Mutex<Option<Result<(), String>>> = Mutex::new(None);

/// The folder in the app's own that other apps read shared files from, as `ExchangeFiles.java` has
/// it.
pub fn exchange_folder(data_dir: &std::path::Path) -> std::path::PathBuf {
    data_dir.join("exchange")
}

/// The first frame is on the screen. Android shows its splash until then.
pub fn started() {
    #[cfg(target_os = "android")]
    android::command("started");
}

/// Shows a text on a page of the phone's own, to choose a part of it. `code` keeps its columns.
pub fn select_text(_title: &str, _done: &str, _text: &str, _code: bool) {
    #[cfg(target_os = "android")]
    android::texts(
        if _code { "selectCode" } else { "selectText" },
        &[_title, _done, _text],
    );
}

/// Shows the plan limits on the phone's home screen, as `LimitsWidget.java` describes them.
pub fn show_limits(_limits: &str) {
    #[cfg(target_os = "android")]
    android::texts("showLimits", &[_limits]);
}

pub fn share_text(_title: &str, _text: &str) {
    #[cfg(target_os = "android")]
    android::texts("shareText", &[_title, _text]);
}

/// Saves the file `name` of the exchange folder on the phone, or offers it to other apps.
/// [`take_saved`] says later whether it was saved.
pub fn hand_over(_title: &str, _name: &str, _how: Take) {
    #[cfg(target_os = "android")]
    match _how {
        Take::Save => android::texts("saveFile", &[_name, mime_type(_name)]),
        Take::Share => android::texts("shareFile", &[_title, _name, mime_type(_name)]),
        Take::Play => android::texts(
            "playFile",
            &[
                _name,
                arco_mobile_core::tr!("关闭", "Close"),
                arco_mobile_core::tr!(
                    "无法播放此视频，请尝试下载后打开",
                    "Cannot play this video. Try downloading it."
                ),
            ],
        ),
    }
    #[cfg(not(target_os = "android"))]
    if _how == Take::Save {
        *SAVED.lock().unwrap() = Some(Ok(()));
        SignalToUI::set_ui_signal();
    }
}

pub fn take_saved() -> Option<Result<(), String>> {
    SAVED.lock().unwrap().take()
}

pub fn take_shared() -> Option<Shared> {
    SHARED.lock().unwrap().take()
}

/// The type of a file by its name. Source code counts as text, which most apps take.
pub fn mime_type(name: &str) -> &'static str {
    let end = name
        .rsplit_once('.')
        .map_or(String::new(), |(_, end)| end.to_ascii_lowercase());
    match end.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "bmp" => "image/bmp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        "apk" => "application/vnd.android.package-archive",
        "mp4" | "m4v" => "video/mp4",
        "mov" => "video/quicktime",
        "webm" => "video/webm",
        "mkv" => "video/x-matroska",
        "3gp" => "video/3gpp",
        "avi" => "video/x-msvideo",
        "mp3" => "audio/mpeg",
        "html" | "htm" => "text/html",
        "json" => "application/json",
        "csv" => "text/csv",
        "txt" | "log" | "md" | "rs" | "ts" | "tsx" | "js" | "jsx" | "py" | "java" | "kt"
        | "swift" | "c" | "h" | "cc" | "cpp" | "go" | "rb" | "sh" | "ps1" | "toml" | "yaml"
        | "yml" | "xml" | "css" | "sql" | "diff" | "patch" => "text/plain",
        _ => "application/octet-stream",
    }
}

/// The computer and the conversation of a notification the user opened, once. A shortcut of the
/// launcher names a page instead, as `page:` and its name.
pub fn take_opened() -> Option<(String, String)> {
    #[cfg(target_os = "android")]
    if android::OPENED.swap(false, std::sync::atomic::Ordering::SeqCst) {
        return android::take_opened();
    }
    None
}

#[cfg(target_os = "android")]
mod android {
    use std::sync::atomic::{AtomicBool, Ordering};

    use arco_mobile_core::tr;
    use jni::{
        JNIEnv,
        objects::{JByteArray, JClass, JObject, JObjectArray, JString, JValue},
    };

    use super::{Feel, NoticeAccess, SAVED, SHARED, Shared, SignalToUI, Unlock, answer};
    use crate::{notices::Notice, platform::android::with_activity};

    pub static OPENED: AtomicBool = AtomicBool::new(false);

    /// Runs `call` on the activity's `PhoneServices`.
    fn with_phone(call: impl FnOnce(&mut JNIEnv<'_>, &JObject<'_>) -> jni::errors::Result<()>) {
        with_activity(|env, activity| {
            let phone = env
                .call_method(
                    activity,
                    "arcoPhone",
                    "()Ldev/makepad/android/PhoneServices;",
                    &[],
                )
                .and_then(|value| value.l());
            if let Ok(phone) = phone {
                let _ = call(env, &phone);
            }
        });
    }

    pub fn command(name: &str) {
        with_phone(|env, phone| env.call_method(phone, name, "()V", &[]).map(|_| ()));
    }

    pub fn flag(name: &str, on: bool) {
        with_phone(|env, phone| {
            env.call_method(phone, name, "(Z)V", &[JValue::Bool(on.into())])
                .map(|_| ())
        });
    }

    pub fn feel(kind: Feel) {
        // CLOCK_TICK, CONTEXT_CLICK and REJECT of HapticFeedbackConstants.
        let feedback = match kind {
            Feel::Tick => 4,
            Feel::Tap => 6,
            Feel::Refused => 17,
        };
        with_phone(|env, phone| {
            env.call_method(phone, "feel", "(I)V", &[JValue::Int(feedback)])
                .map(|_| ())
        });
    }

    pub fn can_unlock() -> bool {
        let mut can = false;
        with_phone(|env, phone| {
            can = env.call_method(phone, "canUnlock", "()Z", &[])?.z()?;
            Ok(())
        });
        can
    }

    pub fn unlock(title: &str) {
        let mut asked = false;
        with_phone(|env, phone| {
            let title = env.new_string(title)?;
            env.call_method(phone, "unlock", "(Ljava/lang/String;)V", &[(&title).into()])?;
            asked = true;
            Ok(())
        });
        if !asked {
            answer(Unlock::No);
        }
    }

    pub fn notice_access() -> NoticeAccess {
        let mut access = 0;
        with_phone(|env, phone| {
            access = env.call_method(phone, "noticeAccess", "()I", &[])?.i()?;
            Ok(())
        });
        match access {
            1 => NoticeAccess::Allowed,
            2 => NoticeAccess::Askable,
            _ => NoticeAccess::Denied,
        }
    }

    pub fn tell(notice: &Notice, computer: &str) {
        let (channel, name) = if notice.urgent {
            ("waiting", tr!("等你处理", "Waiting for you"))
        } else {
            ("updates", tr!("会话进展", "Progress"))
        };
        let covered = tr!("会话有新进展", "News from a conversation");
        with_phone(|env, phone| {
            let mut strings = Vec::new();
            for text in [&notice.key, &notice.title, &notice.text, covered, computer] {
                strings.push(JObject::from(env.new_string(text)?));
            }
            strings.push(match &notice.thread {
                Some(thread) => env.new_string(thread)?.into(),
                None => JObject::null(),
            });
            for text in [channel, name] {
                strings.push(env.new_string(text)?.into());
            }
            let mut args: Vec<JValue> = strings.iter().map(JValue::Object).collect();
            args.push(JValue::Bool(notice.urgent.into()));
            let signature = format!("({}Z)V", "Ljava/lang/String;".repeat(strings.len()));
            env.call_method(phone, "tell", signature, &args).map(|_| ())
        });
    }

    pub fn watch(title: &str) {
        with_phone(|env, phone| {
            let title = env.new_string(title)?;
            let channel = env.new_string(tr!("后台连接", "Background connection"))?;
            env.call_method(
                phone,
                "watch",
                "(Ljava/lang/String;Ljava/lang/String;)V",
                &[(&title).into(), (&channel).into()],
            )
            .map(|_| ())
        });
    }

    /// Calls a method that takes nothing but strings.
    pub fn texts(name: &str, texts: &[&str]) {
        with_phone(|env, phone| {
            let mut strings = Vec::new();
            for text in texts {
                strings.push(JObject::from(env.new_string(text)?));
            }
            let args: Vec<JValue> = strings.iter().map(JValue::Object).collect();
            let signature = format!("({})V", "Ljava/lang/String;".repeat(strings.len()));
            env.call_method(phone, name, signature, &args).map(|_| ())
        });
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_makepad_android_Exchange_received(
        mut env: JNIEnv,
        _class: JClass,
        text: JString,
        pictures: JObjectArray,
        missed: jni::sys::jint,
    ) {
        let mut shared = Shared {
            text: env.get_string(&text).map(String::from).unwrap_or_default(),
            missed: usize::try_from(missed).unwrap_or(0),
            ..Default::default()
        };
        for index in 0..env.get_array_length(&pictures).unwrap_or(0) {
            let picture = env.get_object_array_element(&pictures, index);
            let bytes =
                picture.and_then(|picture| env.convert_byte_array(JByteArray::from(picture)));
            shared.pictures.extend(bytes);
        }
        *SHARED.lock().unwrap() = Some(shared);
        SignalToUI::set_ui_signal();
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_makepad_android_Exchange_saved(
        mut env: JNIEnv,
        _class: JClass,
        error: JString,
    ) {
        let error = (!error.is_null())
            .then(|| env.get_string(&error).map(String::from).unwrap_or_default());
        *SAVED.lock().unwrap() = Some(error.map_or(Ok(()), Err));
        SignalToUI::set_ui_signal();
    }

    pub fn take_opened() -> Option<(String, String)> {
        let mut opened = None;
        with_phone(|env, phone| {
            let pair = env
                .call_method(phone, "takeOpened", "()[Ljava/lang/String;", &[])?
                .l()?;
            if pair.is_null() {
                return Ok(());
            }
            let pair = JObjectArray::from(pair);
            let mut part = |index| {
                let text = JString::from(env.get_object_array_element(&pair, index)?);
                if text.is_null() {
                    return Ok(String::new());
                }
                env.get_string(&text).map(String::from)
            };
            opened = Some((part(0)?, part(1)?));
            Ok(())
        });
        opened
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_makepad_android_PhoneServices_unlocked(
        _env: JNIEnv,
        _class: JClass,
        outcome: jni::sys::jint,
    ) {
        answer(match outcome {
            1 => Unlock::Yes,
            3 => Unlock::NothingToAsk,
            _ => Unlock::No,
        });
    }

    #[unsafe(no_mangle)]
    pub extern "system" fn Java_dev_makepad_android_PhoneServices_noticeOpened(
        _env: JNIEnv,
        _class: JClass,
    ) {
        OPENED.store(true, Ordering::SeqCst);
        SignalToUI::set_ui_signal();
    }
}

#[cfg(target_os = "ios")]
mod ios {
    use makepad_widgets::makepad_platform::makepad_objc_sys::{
        class, msg_send, runtime::Object, sel, sel_impl,
    };

    use super::Feel;

    pub fn feel(kind: Feel) {
        // SAFETY: UIKit is called on the main thread, where Makepad runs the app. Each generator is
        // made, used once and released here.
        unsafe {
            let generator: *mut Object = match kind {
                Feel::Tick => {
                    let generator: *mut Object =
                        msg_send![class!(UISelectionFeedbackGenerator), new];
                    let () = msg_send![generator, selectionChanged];
                    generator
                }
                Feel::Tap => {
                    let generator: *mut Object = msg_send![class!(UIImpactFeedbackGenerator), new];
                    let () = msg_send![generator, impactOccurred];
                    generator
                }
                Feel::Refused => {
                    let generator: *mut Object =
                        msg_send![class!(UINotificationFeedbackGenerator), new];
                    // UINotificationFeedbackTypeError
                    let () = msg_send![generator, notificationOccurred: 2isize];
                    generator
                }
            };
            let () = msg_send![generator, release];
        }
    }
}
