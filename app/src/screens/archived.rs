//! Archived conversations, grouped by when they last changed, each with Restore and Delete.
//! Opened from the conversations tab, a project's page (that project only) or Settings. A tap opens the conversation, a long press its menu.

use std::collections::HashMap;

use arco_mobile_core::{tr, workbench::ARCHIVED_SCREEN};
use makepad_widgets::*;

use crate::{
    kit::agent_mark::AgentMarkWidgetRefExt,
    screens::{
        menu,
        threads::{Line, fill_section, lines, local_offset_ms},
    },
    state::{AppAction, AppState},
    style::{self, set_label},
    text,
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::agent_mark::*;
    use crate::screens::threads::*;

    // An archived conversation, with the way back to the lists.
    ArchivedRow = <TapGroupRow> {
        padding: {left: 14, right: 6, top: 11, bottom: 11}
        spacing: 12
        draw_bg: { inset: 64.0 }
        mark = <AgentMark> {}
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 2
            title = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_BODY) } } }
            facts = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } } }
        }
        <View> {
            width: Fit, height: Fit
            align: {y: 0.5}
            restore = <MiniButton> { enable_long_press: true }
            delete = <PlainIconButton> {
                enable_long_press: true
                draw_icon: { svg_file: dep("crate://self/resources/icons/remove.svg") }
            }
        }
    }

    pub ArchivedScreen = {{ArchivedScreen}} {
        show_bg: true, draw_bg: { color: (ARCO_DESK) }
        width: Fill, height: Fill
        flow: Down
        status = <View> {
            width: Fill, height: Fit
            padding: {left: 32, right: 32, top: 12, bottom: 4}
            text = <MutedText> { width: Fill }
        }
        list = <PortalList> {
            reuse_items: true
            width: Fill, height: Fill
            scroll_bar: { bar_size: 0.0 }
            Header = <GroupHeading> {}
            Row = <ArchivedRow> {}
            More = <View> {
                width: Fill, height: Fit
                padding: 18
                align: {x: 0.5}
                more = <QuietButton> { enable_long_press: true }
            }
            Tail = <View> { width: Fill, height: 32 }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct ArchivedScreen {
    #[deref]
    view: View,
    /// The conversation each row showed when it was drawn.
    #[rust]
    drawn: HashMap<usize, String>,
}

impl Widget for ArchivedScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let list = self.portal_list(ids!(list));
        let mut intents = Vec::new();
        for (row, item) in list.items_with_actions(actions) {
            let Some(thread_id) = self.drawn.get(&row) else {
                if item.button(ids!(more)).clicked(actions) {
                    intents.push(WorkAction::MoreArchived);
                }
                continue;
            };
            if item.button(ids!(restore)).clicked(actions) {
                intents.push(WorkAction::Archive {
                    thread_id: thread_id.clone(),
                    archived: false,
                });
            } else if item.button(ids!(delete)).clicked(actions) {
                intents.push(WorkAction::AskDelete(thread_id.clone()));
            } else if menu::held(&item.as_view(), actions) {
                intents.push(WorkAction::ThreadMenu(thread_id.clone()));
            }
        }
        let mut open = Vec::new();
        for (row, _) in super::tapped_rows(&list, actions) {
            if let Some(thread_id) = self.drawn.get(&row) {
                open.push(AppAction::OpenThread(thread_id.clone()));
            }
        }
        let uid = self.widget_uid();
        for intent in intents.into_iter().map(AppAction::Work).chain(open) {
            cx.widget_action(uid, &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(session) = scope.data.get::<AppState>().and_then(AppState::session) {
            let archived = &session.workbench.archived;
            let text = if let Some(error) = &archived.error {
                error.clone()
            } else if !archived.loaded || (archived.loading && archived.threads.is_empty()) {
                tr!(
                    "正在查找已归档的会话…",
                    "Looking for archived conversations…"
                )
                .to_owned()
            } else if archived.threads.is_empty() && archived.has_more() {
                tr!(
                    "最近的会话里没有已归档的。可以继续往前找。",
                    "None of the recent conversations is archived. Look further back."
                )
                .to_owned()
            } else if archived.threads.is_empty() {
                tr!(
                    "没有已归档的会话。在会话上长按可以归档。",
                    "No archived conversations. Long press a conversation to archive it."
                )
                .to_owned()
            } else {
                String::new()
            };
            set_label(cx, &self.label(ids!(status.text)), &text);
            self.view(ids!(status)).set_visible(cx, !text.is_empty());
        }
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let Some(session) = scope.data.get::<AppState>().and_then(AppState::session) else {
                continue;
            };
            let archived = &session.workbench.archived;
            let now = arco_mobile_core::now_ms();
            let offset = local_offset_ms(now);
            let more = archived.has_more() && archived.loaded;
            let lines = lines(&archived.threads, more, now, offset);
            let list = widget.as_portal_list();
            super::keep_in_range(&list, lines.len());
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            self.drawn.clear();
            list.set_item_range(cx, 0, lines.len());
            while let Some(index) = list.next_visible_item(cx) {
                let row = match lines.get(index) {
                    Some(Line::Header(group)) => {
                        let row = list.item(cx, index, live_id!(Header));
                        fill_section(cx, &row, &group.title(now, offset), None);
                        row
                    }
                    Some(Line::Thread(position)) => {
                        let Some(thread) = archived.threads.get(*position) else {
                            continue;
                        };
                        let row = list.item(cx, index, live_id!(Row));
                        let (first, last) =
                            super::run_ends(&lines, index, |line| matches!(line, Line::Thread(_)));
                        style::place_in_group(cx, &row, first, last);
                        row.agent_mark(ids!(mark)).set(cx, &thread.agent_id);
                        let title = text::flat(&thread.title);
                        let title = if title.is_empty() {
                            tr!("未命名会话", "Untitled")
                        } else {
                            &title
                        };
                        set_label(cx, &row.label(ids!(title)), title);
                        let project = thread.cwd.as_deref().map(crate::app::project_name);
                        let when = super::ago(thread.updated_at);
                        let facts: Vec<&str> = [project, Some(when.as_str())]
                            .into_iter()
                            .flatten()
                            .filter(|fact| !fact.is_empty())
                            .collect();
                        set_label(cx, &row.label(ids!(facts)), &facts.join(" · "));
                        style::set_button(cx, &row.button(ids!(restore)), tr!("恢复", "Restore"));
                        self.drawn.insert(index, thread.id.clone());
                        row
                    }
                    Some(Line::More) => {
                        let row = list.item(cx, index, live_id!(More));
                        let label = if archived.loading {
                            tr!("正在加载…", "Loading…")
                        } else if archived.threads.len() < ARCHIVED_SCREEN {
                            tr!("继续往前找", "Look further back")
                        } else {
                            tr!("加载更多", "Load more")
                        };
                        let button = row.button(ids!(more));
                        style::set_button(cx, &button, label);
                        style::set_enabled(cx, &button, !archived.loading);
                        row
                    }
                    Some(Line::Archived | Line::Tail) => list.item(cx, index, live_id!(Tail)),
                    None => continue,
                };
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}
