//! The language of user-facing text.
//!
//! Like the Kotlin and Swift controllers, Arco Mobile speaks Simplified Chinese, or English when
//! the phone prefers another language. The app chooses once at startup; text produced afterwards
//! follows that choice. Both translations sit next to each other where the text is made, through
//! [`tr!`](crate::tr) and [`trf!`](crate::trf).

use std::sync::atomic::{AtomicBool, Ordering};

static ENGLISH: AtomicBool = AtomicBool::new(false);

/// Chooses English (`true`) or Chinese for text produced from now on. Chinese is the default.
pub fn set_english(english: bool) {
    ENGLISH.store(english, Ordering::Relaxed);
}

pub fn is_english() -> bool {
    ENGLISH.load(Ordering::Relaxed)
}

/// `true` for a BCP 47 language tag or POSIX locale of a language other than Chinese, such as
/// `en-US` or `de_DE.UTF-8`. Chinese, and values that name no language (empty, `C`, `POSIX`),
/// keep Chinese.
pub fn tag_is_english(tag: &str) -> bool {
    let language = tag
        .split(['-', '_', '.', '@'])
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    // ISO 639 language codes have two or three letters.
    (2..=3).contains(&language.len())
        && language != "zh"
        && language.bytes().all(|b| b.is_ascii_lowercase())
}

/// Picks one of two fixed translations.
pub fn pick<'a>(zh: &'a str, en: &'a str) -> &'a str {
    if is_english() { en } else { zh }
}

/// `tr!("中文", "English")` is the translation for the current language.
#[macro_export]
macro_rules! tr {
    ($zh:literal, $en:literal $(,)?) => {
        $crate::i18n::pick($zh, $en)
    };
}

/// Formats the translation for the current language, with inline or trailing arguments:
/// `trf!("已连接到 {host}", "Connected to {host}")`.
#[macro_export]
macro_rules! trf {
    ($zh:literal, $en:literal $(, $arg:expr)* $(,)?) => {
        if $crate::i18n::is_english() {
            format!($en $(, $arg)*)
        } else {
            format!($zh $(, $arg)*)
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn locale_tags_choose_english_only_for_other_languages() {
        for tag in ["zh", "zh-Hans-CN", "zh_CN.UTF-8", "ZH-tw", "", "  ", "C", "POSIX"] {
            assert!(!tag_is_english(tag), "{tag}");
        }
        for tag in ["en", "en-US", "de_DE.UTF-8", "ja-JP"] {
            assert!(tag_is_english(tag), "{tag}");
        }
    }

    #[test]
    fn chinese_is_the_default_and_formats_inline_arguments() {
        // Tests never switch the language: they run in parallel and read the same setting.
        assert!(!is_english());
        let host = "desk";
        assert_eq!(trf!("已连接到 {host}", "Connected to {host}"), "已连接到 desk");
        assert_eq!(trf!("第 {} 页", "Page {}", 2), "第 2 页");
        assert_eq!(tr!("配对", "Pair"), "配对");
    }
}
