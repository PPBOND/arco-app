//! What the user chose for this phone: language, look, and what the app may do with the phone.
//! `prefs.json` in the app's folder keeps it. Each choice is read on its own, so one that is
//! missing or unknown falls back without the others.

use std::path::Path;

use arco_mobile_core::{i18n, trf};
use serde_json::{Value, json};

use crate::{platform, state::AppState};

const FILE: &str = "prefs.json";

/// The interface language; `System` follows the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    System,
    Chinese,
    English,
}

impl Language {
    const KEYS: [(Self, &str); 3] = [
        (Self::System, "system"),
        (Self::Chinese, "zh"),
        (Self::English, "en"),
    ];
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    const KEYS: [(Self, &str); 3] = [
        (Self::System, "system"),
        (Self::Light, "light"),
        (Self::Dark, "dark"),
    ];

    pub fn resolve(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

/// How many sizes the text of a conversation has, see `crate::text_scale`.
pub const TEXT_SIZES: usize = 5;
const NORMAL_TEXT: usize = 2;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Prefs {
    pub language: Language,
    pub appearance: Appearance,
    /// The size of a conversation's text, from 0 to [`TEXT_SIZES`] - 1.
    pub text_size: usize,
    /// Tell about conversations and workflows while the app is in the background.
    pub notify: bool,
    /// Ask for the phone's screen lock when the app opens or comes back.
    pub lock: bool,
    pub haptics: bool,
    /// Plan limits read as what is left instead of what is used.
    pub limits_left: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            language: Language::System,
            appearance: Appearance::System,
            text_size: NORMAL_TEXT,
            notify: false,
            lock: false,
            haptics: true,
            limits_left: false,
        }
    }
}

/// One choice the user changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pref {
    Language(Language),
    Appearance(Appearance),
    TextSize(usize),
    Notify(bool),
    Lock(bool),
    Haptics(bool),
    LimitsLeft(bool),
}

fn key_of<T: PartialEq>(keys: &[(T, &'static str)], value: &T) -> &'static str {
    keys.iter()
        .find(|(known, _)| known == value)
        .map_or("", |(_, key)| key)
}

fn from_key<T: Copy + Default>(keys: &[(T, &str)], key: &Value) -> T {
    let key = key.as_str().unwrap_or_default();
    keys.iter()
        .find(|(_, known)| *known == key)
        .map(|(value, _)| *value)
        .unwrap_or_default()
}

/// The saved file, or an empty one when it is missing or damaged.
fn saved(dir: &Path) -> Value {
    std::fs::read(dir.join(FILE))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

impl Prefs {
    pub fn load(dir: &Path) -> Self {
        let file = saved(dir);
        let fallback = Self::default();
        let flag = |key: &str, otherwise: bool| file[key].as_bool().unwrap_or(otherwise);
        Self {
            language: from_key(&Language::KEYS, &file["language"]),
            appearance: from_key(&Appearance::KEYS, &file["appearance"]),
            text_size: file["text_size"]
                .as_u64()
                .and_then(|size| usize::try_from(size).ok())
                .filter(|size| *size < TEXT_SIZES)
                .unwrap_or(fallback.text_size),
            notify: flag("notify", fallback.notify),
            lock: flag("lock", fallback.lock),
            haptics: flag("haptics", fallback.haptics),
            limits_left: flag("limits_left", fallback.limits_left),
        }
    }

    /// Writes all choices in one step; what another version of the app keeps there stays.
    fn save(&self, dir: &Path) -> std::io::Result<()> {
        let mut file = saved(dir);
        file["language"] = key_of(&Language::KEYS, &self.language).into();
        file["appearance"] = key_of(&Appearance::KEYS, &self.appearance).into();
        file["text_size"] = self.text_size.into();
        file["notify"] = self.notify.into();
        file["lock"] = self.lock.into();
        file["haptics"] = self.haptics.into();
        file["limits_left"] = self.limits_left.into();
        let temporary = dir.join(format!("{FILE}.tmp"));
        std::fs::write(&temporary, file.to_string())?;
        std::fs::rename(&temporary, dir.join(FILE))
    }
}

/// Speaks `language` from now on. `System` follows the phone's preferred language.
pub fn apply_language(language: Language) {
    i18n::set_english(is_english_for(language, platform::preferred_language));
}

/// Whether `language` speaks English. Only `System` asks the phone for its preferred language:
/// Chinese, or English when the phone prefers another one.
fn is_english_for(language: Language, preferred: impl FnOnce() -> Option<String>) -> bool {
    match language {
        Language::Chinese => false,
        Language::English => true,
        Language::System => preferred().is_some_and(|tag| i18n::tag_is_english(&tag)),
    }
}

/// Makes one choice, which applies at once, and saves it.
pub fn set(state: &mut AppState, change: Pref, data_dir: Option<&Path>) {
    let prefs = &mut state.work.prefs;
    match change {
        Pref::Language(language) => {
            if prefs.language != language {
                apply_language(language);
                prefs.language = language;
            }
        }
        Pref::Appearance(appearance) => prefs.appearance = appearance,
        Pref::TextSize(size) => prefs.text_size = size.min(TEXT_SIZES - 1),
        Pref::Notify(on) => prefs.notify = on,
        Pref::Lock(on) => prefs.lock = on,
        Pref::Haptics(on) => prefs.haptics = on,
        Pref::LimitsLeft(on) => prefs.limits_left = on,
    }
    // Choosing again retries a save that failed; the file still holds what was saved last.
    let prefs = *prefs;
    if state.work.saved_prefs == Some(prefs) {
        return;
    }
    match data_dir.map_or(Ok(()), |dir| prefs.save(dir)) {
        Ok(()) => state.work.saved_prefs = Some(prefs),
        Err(error) => state.toast(
            trf!(
                "已生效，但没能保存：{error}",
                "It applies now but could not be saved: {error}"
            ),
            true,
        ),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("arco-prefs-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn write(&self, text: &str) {
            std::fs::write(self.0.join(FILE), text).unwrap();
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    // Chinese only: tests share the interface language and expect Chinese text.
    const CHANGES: [Pref; 7] = [
        Pref::Language(Language::Chinese),
        Pref::Appearance(Appearance::Dark),
        Pref::TextSize(4),
        Pref::Notify(true),
        Pref::Lock(true),
        Pref::Haptics(false),
        Pref::LimitsLeft(true),
    ];

    #[test]
    fn every_choice_survives_a_restart_and_the_others() {
        let dir = Folder::new("all");
        assert_eq!(Prefs::load(&dir.0), Prefs::default());
        let mut state = AppState::default();
        for change in CHANGES {
            set(&mut state, change, Some(&dir.0));
            assert_eq!(Prefs::load(&dir.0), state.work.prefs, "{change:?}");
        }
        assert_eq!(
            state.work.prefs,
            Prefs {
                language: Language::Chinese,
                appearance: Appearance::Dark,
                text_size: 4,
                notify: true,
                lock: true,
                haptics: false,
                limits_left: true,
            }
        );
    }

    #[test]
    fn a_damaged_choice_falls_back_alone() {
        let dir = Folder::new("damaged");
        for text in [
            "[]",
            "broken",
            "",
            "{}",
            r#"{"language":7,"appearance":"pink","text_size":9,"lock":"yes"}"#,
        ] {
            dir.write(text);
            assert_eq!(Prefs::load(&dir.0), Prefs::default(), "{text}");
        }
        dir.write(r#"{"language":"fr","appearance":"dark","text_size":-1,"haptics":false}"#);
        let expected = Prefs {
            appearance: Appearance::Dark,
            haptics: false,
            ..Default::default()
        };
        assert_eq!(Prefs::load(&dir.0), expected);
    }

    #[test]
    fn a_choice_that_could_not_be_saved_is_saved_when_made_again() {
        let dir = Folder::new("retry");
        let old = r#"{"language":"system","later":1}"#;
        dir.write(old);
        // A folder where the temporary file goes makes the save fail.
        let blocker = dir.0.join(format!("{FILE}.tmp"));
        std::fs::create_dir_all(&blocker).unwrap();
        let mut state = AppState::default();
        let change = Pref::Language(Language::Chinese);
        set(&mut state, change, Some(&dir.0));
        assert_eq!(
            state.work.prefs.language,
            Language::Chinese,
            "it applies at once"
        );
        assert!(state.toast.as_ref().is_some_and(|toast| toast.error));
        assert_eq!(
            std::fs::read_to_string(dir.0.join(FILE)).unwrap(),
            old,
            "the old file stays"
        );

        std::fs::remove_dir(&blocker).unwrap();
        state.toast = None;
        set(&mut state, change, Some(&dir.0));
        assert!(state.toast.is_none());
        assert_eq!(Prefs::load(&dir.0).language, Language::Chinese);
        assert_eq!(saved(&dir.0)["later"], 1, "another version's choice stays");
        // Saved, the same choice writes nothing more.
        std::fs::remove_file(dir.0.join(FILE)).unwrap();
        set(&mut state, change, Some(&dir.0));
        assert!(!dir.0.join(FILE).exists());
    }

    #[test]
    fn each_language_speaks_and_each_look_follows_its_choice() {
        fn unasked() -> Option<String> {
            panic!("asked the phone")
        }
        // A chosen language never asks the phone.
        assert!(!is_english_for(Language::Chinese, unasked));
        assert!(is_english_for(Language::English, unasked));
        // The system mode follows the phone: Chinese, or English for any other language.
        let system = |tag: Option<&str>| is_english_for(Language::System, || tag.map(Into::into));
        assert!(system(Some("en-US")));
        assert!(system(Some("de_DE.UTF-8")));
        assert!(!system(Some("zh-Hans-CN")));
        assert!(!system(None));
        for dark in [true, false] {
            assert_eq!(Appearance::System.resolve(dark), dark);
            assert!(Appearance::Dark.resolve(dark));
            assert!(!Appearance::Light.resolve(dark));
        }
    }
}
