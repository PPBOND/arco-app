//! Archived conversations, like Kettu's archived list: grouped by when they last changed, each
//! with Restore and Delete. Opened from the home, a project's page (that project only) or
//! Settings. A tap opens the conversation, a long press its menu.

use std::collections::HashMap;

use arco_mobile_core::{tr, workbench::ARCHIVED_SCREEN};
use makepad_widgets::*;

use crate::{
    screens::{
        menu,
        threads::{Line, fill_section, fill_session_row, lines, local_offset_ms},
    },
    state::{AppAction, AppState, Tab},
    style::{self, set_label},
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::screens::threads::*;

    ArchivedRow = <SessionRow> {
        padding: {right: 10}
        restore = <MiniButton> {}
        delete = <PlainIconButton> {
            icon_walk: {width: 14, height: 14}
            draw_icon: { svg_file: dep("crate://self/resources/icons/remove.svg") }
        }
    }

    pub ArchivedScreen = {{ArchivedScreen}} {
        show_bg:true, draw_bg:{color:(ARCO_DESK)}
        width: Fill, height: Fill
        flow: Down
        // As a tab of the dock, under the frame's top bar, the page names itself.
        tab_title = <PageTitleRow> {
            visible: false
            text = <LargeTitle> {}
            count = <MutedText> {}
        }
        status = <View> {
            width: Fill, height: Fit
            padding: {left: 20, right: 20, top: 6, bottom: 4}
            text = <MutedText> { width: Fill }
        }
        list = <PortalList> {
            reuse_items: true
            width: Fill, height: Fill
            Header = <KettuSection> { padding: {top: 14, bottom: 4} }
            Row = <ArchivedRow> {}
            More = <View> {
                width: Fill, height: Fit
                padding: 14
                align: {x: 0.5}
                more = <QuietButton> {}
            }
            // Room for the last rows above the dock.
            Tail = <View> { width: Fill, height: 96 }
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
        if let Some(state) = scope.data.get::<AppState>() {
            let as_tab = state.tab() == Some(Tab::Archived);
            let title = self.view(ids!(tab_title));
            title.set_visible(cx, as_tab);
            if as_tab {
                let count = state
                    .session()
                    .map_or(0, |session| session.workbench.archived.threads.len());
                set_label(
                    cx,
                    &title.label(ids!(text)),
                    tr!("归档", "Archive"),
                );
                set_label(
                    cx,
                    &title.label(ids!(count)),
                    &if count > 0 {
                        count.to_string()
                    } else {
                        String::new()
                    },
                );
            }
        }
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
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            let width = cx.turtle().inner_rect().size.x;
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
                        // Reserve the trailing actions. Archived timestamps read below the title.
                        fill_session_row(cx, &row, thread, width - 174.0);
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
