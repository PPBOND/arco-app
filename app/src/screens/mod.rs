//! One widget per screen. Each reads [`AppState`](crate::state::AppState) through `Scope` when it
//! draws and reports what the user asked for as an [`AppAction`](crate::state::AppAction).

use arco_mobile_core::session::Draft;
use makepad_widgets::*;

use crate::kit::swipe_row::surface;

pub mod chat;
pub mod chat_actions;
pub mod files;
pub mod hosts;
pub mod new_thread;
pub mod outgoing;
pub mod pair;
pub mod projects;
pub mod scan;
pub mod sheet;
pub mod threads;
pub mod viewer;
// Search, management, Git history and settings.
pub mod archived;
pub mod folders;
pub mod git;
pub mod menu;
pub mod search;
pub mod select;
pub mod settings;
// Every agent's limits and the open conversation's usage.
pub mod usage;
pub(crate) mod usage_text;
pub mod usage_tokens;
// The frame of a computer's tabs, its changes tab and the overview of its top bar.
pub mod changes;
pub mod chrome;
pub mod overview;
// Workflow runs and the form that starts one.
pub mod workflows;

pub fn live_design(cx: &mut Cx) {
    sheet::live_design(cx);
    viewer::live_design(cx);
    hosts::live_design(cx);
    pair::live_design(cx);
    // Projects reuse the conversation rows of the thread list.
    threads::live_design(cx);
    projects::live_design(cx);
    // The chat screen uses the panels of its operations.
    chat_actions::live_design(cx);
    outgoing::live_design(cx);
    chat::live_design(cx);
    new_thread::live_design(cx);
    files::live_design(cx);
    scan::live_design(cx);
    menu::live_design(cx);
    search::live_design(cx);
    archived::live_design(cx);
    settings::live_design(cx);
    git::live_design(cx);
    folders::live_design(cx);
    usage::live_design(cx);
    changes::live_design(cx);
    // The overview reuses the rows of the home.
    overview::live_design(cx);
    workflows::live_design(cx);
    chrome::live_design(cx);
    select::live_design(cx);
}

/// Rows of `list` the user tapped (not dragged) in this batch of actions.
pub fn tapped_rows(list: &PortalListRef, actions: &Actions) -> Vec<(usize, WidgetRef)> {
    list.items_with_actions(actions)
        .into_iter()
        .filter(|(_, item)| {
            surface(item)
                .as_view()
                .finger_up(actions)
                .is_some_and(|up| up.was_tap())
        })
        .collect()
}

/// Goes back to the last of `rows` rows when the list is scrolled beyond it, because rows went away
/// since it was drawn. The list would draw nothing at all otherwise.
pub fn keep_in_range(list: &PortalListRef, rows: usize) {
    if list.first_id() >= rows.max(1) {
        list.set_first_id_and_scroll(rows.saturating_sub(1), 0.0);
    }
}

/// Whether the line at `index` is the first and the last of its run: the neighbouring lines that
/// `belongs` names share its card.
pub fn run_ends<T>(lines: &[T], index: usize, belongs: impl Fn(&T) -> bool) -> (bool, bool) {
    let outside = |line: Option<&T>| !line.is_some_and(&belongs);
    let before = index.checked_sub(1).and_then(|before| lines.get(before));
    (outside(before), outside(lines.get(index + 1)))
}

/// What a composer last showed of its draft. An edit it reports is made on this text, and a
/// send leaves only while the draft is still what was shown, so nothing the user has not seen
/// goes out with it, such as a message that came back into the draft a moment before.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shown {
    pub key: String,
    pub text: String,
    files: Vec<String>,
    images: Vec<String>,
}

impl Shown {
    /// The draft `key` as the composer shows it now; no draft shows as an empty one.
    pub fn of(key: &str, draft: Option<&Draft>) -> Self {
        Self {
            key: key.to_owned(),
            text: draft.map(|draft| draft.text.clone()).unwrap_or_default(),
            files: draft.map(|draft| draft.files.clone()).unwrap_or_default(),
            images: draft
                .map(|draft| draft.images.iter().map(|image| image.id.clone()).collect())
                .unwrap_or_default(),
        }
    }

    /// The draft `key` is still what was shown.
    pub fn shows(&self, key: &str, draft: Option<&Draft>) -> bool {
        self.key == key && match draft {
            Some(draft) => self.text == draft.text
                && self.files == draft.files
                && self.images.iter().map(String::as_str)
                    .eq(draft.images.iter().map(|image| image.id.as_str())),
            None => self.text.is_empty() && self.files.is_empty() && self.images.is_empty(),
        }
    }

    /// What the composer shows after the user typed `text` into it.
    pub fn typed(self, text: String) -> Self {
        Self { text, ..self }
    }
}

/// Returns true when the editor needs an authoritative replacement.
pub fn bind_composer(shown: &mut Option<Shown>, key: &str, draft: Option<&Draft>) -> bool {
    if shown.as_ref().is_some_and(|shown| shown.shows(key, draft)) {
        return false;
    }
    let replace_text = shown.as_ref().is_none_or(|shown| {
        shown.key != key || shown.text != draft.map_or("", |draft| draft.text.as_str())
    });
    *shown = Some(Shown::of(key, draft));
    replace_text
}

/// Makes the composer's edit, from what it showed of the draft `key` to `text`, with `edit`
/// (the session's `edit_draft_text`), and returns what the composer shows next. `None` when the
/// edit had no place in the draft or came before the composer showed this draft: no later edit
/// is then made on a text the draft does not hold, until the composer shows the draft again.
pub fn composer_edit(
    shown: Option<Shown>,
    key: &str,
    text: String,
    edit: impl FnOnce(&str, &str) -> bool,
) -> Option<Shown> {
    let shown = shown.filter(|shown| shown.key == key)?;
    edit(&shown.text, &text).then(|| shown.typed(text))
}

/// `path` shortened from the left to at most `max` characters, so the end of a deep project
/// path stays readable on one line.
pub fn tail(path: &str, max: usize) -> String {
    let count = path.chars().count();
    if count <= max {
        return path.to_owned();
    }
    let keep: String = path.chars().skip(count - (max - 1)).collect();
    // Start at a folder boundary when one is close, like `…/fixture/workspace`.
    let start = keep
        .char_indices()
        .find(|(_, ch)| *ch == '/' || *ch == '\\')
        .filter(|(index, _)| *index < keep.len() / 2)
        .map_or(0, |(index, _)| index);
    format!("…{}", &keep[start..])
}

/// Kettu's short relative time for list rows: 刚刚, 5 分钟, 3 小时, 2 天.
pub fn short_ago(ms: i64) -> String {
    use arco_mobile_core::{tr, trf};
    if ms < 946_684_800_000 {
        return String::new();
    }
    let seconds = (arco_mobile_core::now_ms() - ms).max(0) / 1000;
    match seconds {
        0..60 => tr!("刚刚", "Now").to_owned(),
        60..3600 => trf!("{} 分钟", "{} min", seconds / 60),
        3600..86_400 => trf!("{} 小时", "{} h", seconds / 3600),
        _ => trf!("{} 天", "{} d", seconds / 86_400),
    }
}

/// A short relative time for list rows.
pub fn ago(ms: i64) -> String {
    use arco_mobile_core::{tr, trf};
    // Records without a real time carry 0 or a few seconds after 1970: say nothing about them.
    if ms < 946_684_800_000 {
        return String::new();
    }
    let seconds = (arco_mobile_core::now_ms() - ms).max(0) / 1000;
    match seconds {
        0..60 => tr!("刚刚", "just now").to_owned(),
        60..3600 => trf!("{} 分钟前", "{} min ago", seconds / 60),
        3600..86_400 => trf!("{} 小时前", "{} h ago", seconds / 3600),
        _ => trf!("{} 天前", "{} d ago", seconds / 86_400),
    }
}

#[cfg(test)]
mod composer_tests {
    use arco_mobile_core::session::Session;

    use super::{Shown, bind_composer, composer_edit};

    #[test]
    fn composing_and_committing_do_not_rebind_the_live_editor() {
        let mut session = Session::new("device");
        let mut shown = None;
        assert!(bind_composer(&mut shown, "t", None));
        for text in ["n", "ni", "你", "你好", "你好🎉", "你好🎉", "你hao好🎉", "你号好🎉",
                     "你好🎉", "你好🎉，继续。\n第二行", "", "新的草稿"] {
            shown = composer_edit(shown, "t", text.to_owned(), |old, next| {
                session.edit_draft_text("t", old, next)
            });
            assert!(shown.is_some());
            let saved = session.draft("t");
            assert_eq!(saved.map_or("", |draft| draft.text.as_str()), text);
            // A redraw between any two IME snapshots must keep the selection.
            assert!(!bind_composer(&mut shown, "t", saved));
        }
        assert!(bind_composer(&mut shown, "other", None));
        assert!(bind_composer(&mut shown, "t", session.draft("t")));
    }

    #[test]
    fn refreshing_the_same_draft_does_not_replace_the_editor() {
        let mut session = Session::new("device");
        session.set_draft_text("t", "中文 and English");
        let mut shown = None;
        assert!(bind_composer(&mut shown, "t", session.draft("t")));
        assert!(!bind_composer(&mut shown, "t", session.draft("t")));

        // The user can still be composing while the transcript redraws.
        session.set_draft_text("t", "已恢复的文字\n\n中文 and English");
        assert!(bind_composer(&mut shown, "t", session.draft("t")));
        assert!(!bind_composer(&mut shown, "t", session.draft("t")));
        assert!(bind_composer(&mut shown, "other", None));
    }

    /// A message came back ahead of "a" while the composer still showed "a". Two late edits in
    /// a row must not reach it: the first has no single place, and the second comes before the
    /// composer showed the draft again.
    #[test]
    fn late_edits_in_a_row_never_reach_what_came_back() {
        let mut session = Session::new("device");
        session.set_draft_text("t", "a");
        let shown = Some(Shown::of("t", session.draft("t")));
        session.set_draft_text("t", "ab\n\na");
        let shown = composer_edit(shown, "t", "ab".into(), |shown, text| {
            session.edit_draft_text("t", shown, text)
        });
        assert!(shown.is_none());
        let shown = composer_edit(shown, "t", String::new(), |shown, text| {
            session.edit_draft_text("t", shown, text)
        });
        assert!(shown.is_none());
        assert_eq!(session.draft("t").unwrap().text, "ab\n\na");
        // Shown again, the composer edits the draft as usual, and a draft that changes after
        // that is no longer what it shows.
        let shown = Some(Shown::of("t", session.draft("t")));
        let shown = composer_edit(shown, "t", "ab\n\nax".into(), |shown, text| {
            session.edit_draft_text("t", shown, text)
        })
        .unwrap();
        assert!(shown.shows("t", session.draft("t")));
        session.set_draft_text("t", "changed");
        assert!(!shown.shows("t", session.draft("t")));
        // An edit for another draft than the one shown is dropped.
        assert!(composer_edit(Some(shown), "u", "x".into(), |_, _| true).is_none());
    }
}
