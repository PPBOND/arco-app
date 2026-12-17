//! One widget per screen. Each reads [`AppState`](crate::state::AppState) through `Scope` when it
//! draws and reports what the user asked for as an [`AppAction`](crate::state::AppAction).

use makepad_widgets::*;

pub mod chat;
pub mod chat_actions;
pub mod files;
pub mod hosts;
pub mod new_thread;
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
pub mod settings;
// Every agent's limits and the open conversation's usage.
pub mod usage;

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
}

/// Rows of `list` the user tapped (not dragged) in this batch of actions.
pub fn tapped_rows(list: &PortalListRef, actions: &Actions) -> Vec<(usize, WidgetRef)> {
    list.items_with_actions(actions)
        .into_iter()
        .filter(|(_, item)| {
            item.as_view()
                .finger_up(actions)
                .is_some_and(|up| up.was_tap())
        })
        .collect()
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
