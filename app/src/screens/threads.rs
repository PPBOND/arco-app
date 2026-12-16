//! Conversations of one project, newest first, paged as the list reaches its end.

use arco_mobile_core::proto::ThreadStatus;
use makepad_widgets::*;

use crate::{
    state::{AppAction, AppState},
    style,
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    ThreadRow = <ListRow> {
        title = <StrongText> { width: Fill, draw_text: { wrap: Ellipsis } }
        preview = <MutedText> { width: Fill, draw_text: { wrap: Ellipsis } }
        meta = <MutedText> {}
    }

    pub ThreadsScreen = {{ThreadsScreen}} {
        width: Fill, height: Fill
        flow: Down
        <View> {
            width: Fill, height: Fit
            padding: {left: 16, right: 16, top: 10, bottom: 10}
            spacing: 8
            new_thread = <ArcoButton> { text: "New conversation" }
            files = <QuietButton> { height: 40, text: "Files" }
        }
        status = <View> {
            width: Fill, height: Fit
            padding: {left: 16, right: 16, bottom: 6}
            text = <MutedText> { width: Fill }
        }
        list = <PortalList> {
            width: Fill, height: Fill
            Row = <ThreadRow> {}
            More = <View> {
                width: Fill, height: Fit
                padding: 14
                align: {x: 0.5}
                <MutedText> { text: "Loading more…" }
            }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct ThreadsScreen {
    #[deref]
    view: View,
    #[rust]
    want_more: bool,
}

impl Widget for ThreadsScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let uid = self.widget_uid();
        if std::mem::take(&mut self.want_more) {
            cx.widget_action(uid, &scope.path, AppAction::MoreThreads);
        }
        let Event::Actions(actions) = event else {
            return;
        };
        if self.button(ids!(new_thread)).clicked(actions) {
            cx.widget_action(uid, &scope.path, AppAction::NewThread);
        }
        if self.button(ids!(files)).clicked(actions) {
            cx.widget_action(uid, &scope.path, AppAction::OpenFiles);
        }
        let Some(session) = scope.data.get::<AppState>().and_then(AppState::session) else {
            return;
        };
        let list = self.portal_list(ids!(list));
        let taps: Vec<_> = super::tapped_rows(&list, actions)
            .into_iter()
            .filter_map(|(row, _)| {
                session
                    .list
                    .threads
                    .get(row)
                    .map(|thread| thread.id.clone())
            })
            .collect();
        for thread_id in taps {
            cx.widget_action(uid, &scope.path, AppAction::OpenThread(thread_id));
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        if let Some(state) = scope.data.get::<AppState>()
            && let Some(session) = state.session()
        {
            let list = &session.list;
            let text = if !list.loaded && list.loading {
                "Loading conversations…"
            } else if list.loaded && list.threads.is_empty() {
                "No conversations yet."
            } else {
                ""
            };
            self.label(ids!(status.text)).set_text(cx, text);
            let can_start = state.is_ready() && list.project.is_some();
            style::set_enabled(cx, &self.button(ids!(new_thread)), can_start);
            self.button(ids!(files))
                .set_visible(cx, list.project.is_some());
        }
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let Some(session) = scope.data.get::<AppState>().and_then(AppState::session) else {
                continue;
            };
            let threads = &session.list.threads;
            let more = session.list.next_cursor.is_some();
            let list = widget.as_portal_list();
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            list.set_item_range(cx, 0, threads.len() + usize::from(more));
            while let Some(index) = list.next_visible_item(cx) {
                let Some(thread) = threads.get(index) else {
                    if more {
                        let row = list.item(cx, index, live_id!(More));
                        row.draw_all(cx, &mut Scope::empty());
                        self.want_more = !session.list.loading;
                    }
                    continue;
                };
                let row = list.item(cx, index, live_id!(Row));
                let title = if thread.title.trim().is_empty() {
                    "Untitled"
                } else {
                    thread.title.as_str()
                };
                row.label(ids!(title)).set_text(cx, title);
                row.label(ids!(preview))
                    .set_text(cx, thread.preview.as_deref().unwrap_or_default());
                let status = match thread.status {
                    ThreadStatus::Running => "Working · ",
                    ThreadStatus::AwaitingInput => "Needs you · ",
                    ThreadStatus::Error => "Error · ",
                    ThreadStatus::Idle => "",
                };
                let readonly = if thread.resumable {
                    ""
                } else {
                    " · read-only"
                };
                let meta = format!(
                    "{status}{} · {}{readonly}",
                    thread.agent_id,
                    super::ago(thread.updated_at)
                );
                row.label(ids!(meta)).set_text(cx, &meta);
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}
