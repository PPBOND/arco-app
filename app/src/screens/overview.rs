//! Conversations across projects, with the active ones first.
use std::collections::{HashMap, HashSet};

use arco_mobile_core::{
    proto::ThreadStatus,
    session::{Link, Session},
    tr,
};
use makepad_widgets::*;

use crate::{
    screens::{projects::fill_need, threads::fill_section},
    state::{AppAction, AppState},
    style::set_label,
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::screens::threads::*;
    use crate::screens::projects::*;

    pub OverviewScreen = {{OverviewScreen}} {
        width: Fill, height: Fill
        flow: Down
        show_bg: true,draw_bg:{color:(ARCO_DESK)}
        <View> {
            width: Fill, height: 50, align: {y:0.5}
            padding: {left: 20, right: 14}
            heading = <LargeTitle> {}
            <View> { width: Fill, height: 1 }
            all = <Button> {
                text: "", width:Fit,height:42, padding:{left:8,right:6}
                draw_text:{color:(ARCO_PRIMARY),color_hover:(ARCO_PRIMARY),color_down:(ARCO_PRIMARY_DOWN),text_style:<THEME_FONT_REGULAR>{font_size:11.}}
                draw_bg:{fn pixel(self)->vec4{return vec4(0.);}}
            }
        }
        list = <PortalList> {
            Status = <StatusRow> {}
            width: Fill, height: Fill
            Section = <KettuSection> {
                padding: {top:14, bottom:7, left:22}
                text = { draw_text: {color:(ARCO_MUTED),text_style:<THEME_FONT_REGULAR>{font_size:10.}} }
            }
            Need = <NeedRow> {}
            Note = <View> {
                width: Fill, height: Fit
                padding: {left: 20, right: 20, top: 8, bottom: 8}
                text = <MutedText> { width: Fill }
            }
            Tail = <View> { width: Fill, height: 94 }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct OverviewScreen {
    #[deref]
    view: View,
    /// The conversation each drawn row stands for, by row.
    #[rust]
    rows: HashMap<usize, String>,
    #[rust]
    host: String,
    #[rust]
    revision: Option<u64>,
    #[rust]
    lines: Vec<Line>,
}

/// One line of the overview.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Section(&'static str, usize),
    /// Index into `Session::active`.
    Thread(usize),
    Recent(usize),
    Status,
    Note(&'static str),
    Tail,
}

fn lines(session: &Session) -> Vec<Line> {
    let of = |status: ThreadStatus| -> Vec<usize> {
        session
            .active
            .iter()
            .enumerate()
            .filter(|(_, thread)| thread.status == status)
            .map(|(index, _)| index)
            .collect()
    };
    let waiting = of(ThreadStatus::AwaitingInput);
    let running = of(ThreadStatus::Running);
    let mut lines = Vec::new();
    if session.link() != &Link::Ready {
        lines.push(Line::Status);
    }
    if !waiting.is_empty() {
        lines.push(Line::Section(tr!("等你处理", "Needs you"), waiting.len()));
        lines.extend(waiting.into_iter().map(Line::Thread));
    }
    if !running.is_empty() {
        lines.push(Line::Section(tr!("运行中", "Running"), running.len()));
        lines.extend(running.into_iter().map(Line::Thread));
    }
    let mut seen: HashSet<&str> = session
        .active
        .iter()
        .filter(|t| {
            matches!(
                t.status,
                ThreadStatus::Running | ThreadStatus::AwaitingInput
            )
        })
        .map(|t| t.id.as_str())
        .collect();
    let start = lines.len();
    for (index, thread) in session.recent.iter().enumerate() {
        if seen.insert(&thread.id) {
            lines.push(Line::Recent(index));
        }
    }
    if lines.len() > start {
        lines.insert(
            start,
            Line::Section(tr!("最近会话", "Recent"), lines.len() - start),
        );
    } else if start == 0 {
        lines.push(Line::Note(tr!(
            "暂无会话，点右上角的撰写按钮开始。",
            "No conversations yet. Tap Compose to start one."
        )));
    }
    lines.push(Line::Tail);
    lines
}

impl Widget for OverviewScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let list = self.portal_list(ids!(list));
        let mut intents = Vec::new();
        if self.button(ids!(all)).clicked(actions) {
            intents.push(AppAction::OpenProject(None));
        }
        for (row, _) in super::tapped_rows(&list, actions) {
            if let Some(thread_id) = self.rows.get(&row) {
                intents.push(AppAction::OpenThread(thread_id.clone()));
            }
        }
        for (row, _) in super::menu::held_rows(&list, actions) {
            if let Some(thread_id) = self.rows.get(&row) {
                intents.push(AppAction::Work(WorkAction::ThreadMenu(thread_id.clone())));
            }
        }
        for intent in intents {
            cx.widget_action(self.widget_uid(), &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        set_label(cx, &self.label(ids!(heading)), tr!("会话", "Chats"));
        crate::style::set_button(cx, &self.button(ids!(all)), tr!("全部会话", "All chats"));
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let Some(state) = scope.data.get::<AppState>() else {
                continue;
            };
            let Some(active) = &state.active else {
                continue;
            };
            let session = &active.session;
            if self.host != active.record.id {
                self.host.clone_from(&active.record.id);
                self.revision = None;
                widget.as_portal_list().set_first_id_and_scroll(0, 0.);
            }
            if self.revision != Some(session.revision()) {
                self.lines = lines(session);
                self.revision = Some(session.revision());
            }
            let lines = &self.lines;
            let width = cx.turtle().inner_rect().size.x;
            let list = widget.as_portal_list();
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            self.rows.clear();
            list.set_item_range(cx, 0, lines.len());
            while let Some(index) = list.next_visible_item(cx) {
                let Some(line) = lines.get(index) else {
                    continue;
                };
                let row = match *line {
                    Line::Section(title, count) => {
                        let row = list.item(cx, index, live_id!(Section));
                        fill_section(cx, &row, title, Some(count));
                        row
                    }
                    Line::Status => {
                        let row = list.item(cx, index, live_id!(Status));
                        super::projects::fill_status(cx, &row, state, session);
                        row
                    }
                    Line::Thread(position) | Line::Recent(position) => {
                        let row = list.item(cx, index, live_id!(Need));
                        let source = if matches!(*line, Line::Recent(_)) {
                            &session.recent
                        } else {
                            &session.active
                        };
                        if let Some(thread) = source.get(position) {
                            self.rows.insert(index, thread.id.clone());
                            fill_need(cx, &row, thread, width);
                        }
                        row
                    }
                    Line::Note(text) => {
                        let row = list.item(cx, index, live_id!(Note));
                        set_label(cx, &row.label(ids!(text)), text);
                        row
                    }
                    Line::Tail => list.item(cx, index, live_id!(Tail)),
                };
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arco_mobile_core::proto::ThreadSummary;
    fn thread(id: &str, status: &str) -> ThreadSummary {
        serde_json::from_value(serde_json::json!({
            "id":id,"title":id,"agentId":"codex","nativeId":id,"updatedAt":1,
            "source":"arco","status":status,"live":true,"resumable":true,
            "childCount":0,"archived":false,"pinned":false,"internal":false
        }))
        .unwrap()
    }
    #[test]
    fn active_threads_appear_once_above_recent_conversations() {
        let mut s = Session::new("phone");
        s.active = vec![
            thread("running", "running"),
            thread("waiting", "awaiting_input"),
        ];
        s.recent = vec![
            thread("waiting", "idle"),
            thread("older", "idle"),
            thread("running", "running"),
        ];
        let rows: Vec<_> = lines(&s)
            .into_iter()
            .filter(|l| matches!(l, Line::Thread(_) | Line::Recent(_)))
            .collect();
        assert_eq!(rows, [Line::Thread(1), Line::Thread(0), Line::Recent(1)]);
    }
}
