//! One widget per screen. Each reads [`AppState`](crate::state::AppState) through `Scope` when it
//! draws and reports what the user asked for as an [`AppAction`](crate::state::AppAction).

use makepad_widgets::*;

pub mod chat;
pub mod files;
pub mod hosts;
pub mod new_thread;
pub mod pair;
pub mod projects;
pub mod scan;
pub mod sheet;
pub mod threads;

pub fn live_design(cx: &mut Cx) {
    hosts::live_design(cx);
    pair::live_design(cx);
    projects::live_design(cx);
    threads::live_design(cx);
    chat::live_design(cx);
    new_thread::live_design(cx);
    files::live_design(cx);
    scan::live_design(cx);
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

/// A short relative time for list rows.
pub fn ago(ms: i64) -> String {
    let seconds = (arco_mobile_core::now_ms() - ms).max(0) / 1000;
    match seconds {
        0..60 => "just now".to_owned(),
        60..3600 => format!("{} min ago", seconds / 60),
        3600..86_400 => format!("{} h ago", seconds / 3600),
        _ => format!("{} d ago", seconds / 86_400),
    }
}
