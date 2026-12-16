//! Conversations of one project, grouped like Kettu's inbox: those waiting for the user, those
//! running, then the rest by recency. More pages load as the list reaches its end.

use arco_mobile_core::{
    proto::{ThreadStatus, ThreadSummary},
    tr,
};
use makepad_widgets::*;

use crate::{
    screens::hosts::rgb,
    state::{AppAction, AppState},
    style::{self, set_label},
};

live_design! {
    use link::theme::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    ThreadRow = <ListRow> {
        flow: Right, spacing: 12
        avatar = <View> {
            width: 32, height: 32
            margin: {top: 1}
            align: {x: 0.5, y: 0.5}
            show_bg: true
            draw_bg: {
                color: (ARCO_PRIMARY_SOFT)
                fn pixel(self) -> vec4 {
                    let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                    sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, self.rect_size.x * 0.5);
                    sdf.fill(self.color);
                    return sdf.result;
                }
            }
            letter = <ArcoText> {
                draw_text: { color: (ARCO_PRIMARY), text_style: <THEME_FONT_BOLD> { font_size: 10.0 } }
            }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 4
            <View> {
                width: Fill, height: Fit
                spacing: 8
                align: {y: 0.5}
                title = <StrongText> { width: Fill, draw_text: { wrap: Ellipsis } }
                when = <SmallText> {}
            }
            preview_box = <View> {
                width: Fill, height: Fit
                preview = <MutedText> { width: Fill, draw_text: { wrap: Ellipsis } }
            }
            <View> {
                width: Fill, height: Fit
                spacing: 6
                align: {y: 0.5}
                dot = <Dot> { width: 7, height: 7 }
                status = <SmallText> { width: Fill, draw_text: { color: (ARCO_MUTED), wrap: Ellipsis } }
            }
        }
    }

    pub ThreadsScreen = {{ThreadsScreen}} {
        width: Fill, height: Fill
        flow: Down
        actions = <View> {
            width: Fill, height: Fit
            padding: {left: 16, right: 16, top: 4, bottom: 6}
            spacing: 10
            new_thread = <ArcoButton> {
                width: Fill, height: 46
                draw_icon: { svg_file: dep("crate://self/resources/icons/add.svg") }
            }
            files = <QuietButton> {
                height: 46
                draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg") }
            }
        }
        status = <View> {
            width: Fill, height: Fit
            padding: {left: 22, right: 22, top: 10, bottom: 6}
            text = <MutedText> { width: Fill }
        }
        list = <PortalList> {
            width: Fill, height: Fill
            Header = <SectionTitle> {}
            Row = <ThreadRow> {}
            More = <View> {
                width: Fill, height: Fit
                padding: 14
                align: {x: 0.5}
                text = <MutedText> {}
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

/// One line of the grouped list.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Header(Group, usize),
    Thread(usize),
    More,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    NeedsYou,
    Running,
    Recent,
}

impl Group {
    fn of(thread: &ThreadSummary) -> Self {
        match thread.status {
            ThreadStatus::AwaitingInput => Self::NeedsYou,
            ThreadStatus::Running => Self::Running,
            ThreadStatus::Idle | ThreadStatus::Error => Self::Recent,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::NeedsYou => tr!("需要你处理", "Needs you"),
            Self::Running => tr!("进行中", "Running"),
            Self::Recent => tr!("最近", "Recent"),
        }
    }
}

/// The lines of the list: each non-empty group under its header, in list order within it.
fn lines(threads: &[ThreadSummary], more: bool) -> Vec<Line> {
    let mut lines = Vec::with_capacity(threads.len() + 4);
    for group in [Group::NeedsYou, Group::Running, Group::Recent] {
        let members: Vec<usize> = threads
            .iter()
            .enumerate()
            .filter(|(_, thread)| Group::of(thread) == group)
            .map(|(index, _)| index)
            .collect();
        if members.is_empty() {
            continue;
        }
        lines.push(Line::Header(group, members.len()));
        lines.extend(members.into_iter().map(Line::Thread));
    }
    if more {
        lines.push(Line::More);
    }
    lines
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
        let threads = &session.list.threads;
        let lines = lines(threads, session.list.next_cursor.is_some());
        let list = self.portal_list(ids!(list));
        let taps: Vec<_> = super::tapped_rows(&list, actions)
            .into_iter()
            .filter_map(|(row, _)| match lines.get(row) {
                Some(Line::Thread(index)) => threads.get(*index).map(|thread| thread.id.clone()),
                _ => None,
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
                tr!("正在加载会话…", "Loading conversations…")
            } else if list.loaded && list.threads.is_empty() {
                tr!(
                    "还没有会话。新建一个，让电脑上的智能体开始工作。",
                    "No conversations yet. Start one to put an agent to work on the computer."
                )
            } else {
                ""
            };
            set_label(cx, &self.label(ids!(status.text)), text);
            self.view(ids!(status)).set_visible(cx, !text.is_empty());
            let can_start = state.is_ready() && list.project.is_some();
            let new_thread = self.button(ids!(new_thread));
            style::set_button(cx, &new_thread, tr!("新建会话", "New conversation"));
            style::set_enabled(cx, &new_thread, can_start);
            new_thread.set_visible(cx, list.project.is_some());
            let files = self.button(ids!(files));
            style::set_button(cx, &files, tr!("文件", "Files"));
            files.set_visible(cx, list.project.is_some());
            self.view(ids!(actions))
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
            let lines = lines(threads, session.list.next_cursor.is_some());
            let show_project = session.list.project.is_none();
            let list = widget.as_portal_list();
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            list.set_item_range(cx, 0, lines.len());
            while let Some(index) = list.next_visible_item(cx) {
                match lines.get(index) {
                    Some(Line::Header(group, count)) => {
                        let row = list.item(cx, index, live_id!(Header));
                        set_label(cx, &row.label(ids!(text)), group.title());
                        set_label(cx, &row.label(ids!(count)), &count.to_string());
                        row.draw_all(cx, &mut Scope::empty());
                    }
                    Some(Line::Thread(position)) => {
                        let Some(thread) = threads.get(*position) else {
                            continue;
                        };
                        let row = list.item(cx, index, live_id!(Row));
                        fill_thread(cx, &row, thread, show_project);
                        row.draw_all(cx, &mut Scope::empty());
                    }
                    Some(Line::More) => {
                        let row = list.item(cx, index, live_id!(More));
                        set_label(cx, &row.label(ids!(text)), tr!("正在加载更多…", "Loading more…"));
                        row.draw_all(cx, &mut Scope::empty());
                        self.want_more = !session.list.loading;
                    }
                    None => {}
                }
            }
        }
        DrawStep::done()
    }
}

fn fill_thread(cx: &mut Cx2d, row: &WidgetRef, thread: &ThreadSummary, show_project: bool) {
    let title = thread.title.trim();
    let title = if title.is_empty() {
        tr!("未命名会话", "Untitled")
    } else {
        title
    };
    set_label(cx, &row.label(ids!(title)), title);
    set_label(cx, &row.label(ids!(when)), &super::ago(thread.updated_at));
    let preview = thread.preview.as_deref().unwrap_or_default();
    row.view(ids!(preview_box)).set_visible(cx, !preview.is_empty());
    set_label(cx, &row.label(ids!(preview)), crate::render::first_line(preview));
    let letter = thread
        .agent_id
        .chars()
        .next()
        .unwrap_or('A')
        .to_uppercase()
        .to_string();
    set_label(cx, &row.label(ids!(letter)), &letter);
    let (state, color, soft) = match thread.status {
        ThreadStatus::AwaitingInput => (tr!("等待你处理", "Needs you"), 0xF2661B, 0xFDEEE4),
        ThreadStatus::Running => (tr!("进行中", "Working"), 0x3366E6, 0xE8EEFD),
        ThreadStatus::Error => (tr!("出错", "Error"), 0xD14343, 0xFBECEC),
        ThreadStatus::Idle => ("", 0xAFADA6, 0xF0EFEA),
    };
    let mut parts: Vec<&str> = Vec::new();
    if !state.is_empty() {
        parts.push(state);
    }
    parts.push(&thread.agent_id);
    let project = thread
        .cwd
        .as_deref()
        .filter(|_| show_project)
        .map(crate::app::project_name);
    if let Some(project) = project {
        parts.push(project);
    }
    if !thread.resumable {
        parts.push(tr!("只读", "read-only"));
    }
    set_label(cx, &row.label(ids!(status)), &parts.join(" · "));
    let (color, soft) = (rgb(color), rgb(soft));
    row.view(ids!(dot))
        .apply_over(cx, live! { draw_bg: { color: (color) } });
    row.view(ids!(avatar))
        .apply_over(cx, live! { draw_bg: { color: (soft) } });
    row.label(ids!(letter))
        .apply_over(cx, live! { draw_text: { color: (color) } });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thread(id: &str, status: ThreadStatus) -> ThreadSummary {
        serde_json::from_value(serde_json::json!({
            "id": id, "agentId": "codex", "nativeId": id, "title": id, "updatedAt": 1,
            "source": "arco", "status": status, "live": true, "resumable": true,
            "childCount": 0, "archived": false, "pinned": false, "internal": false
        }))
        .unwrap()
    }

    #[test]
    fn waiting_and_running_threads_come_first_under_their_headers() {
        let threads = [
            thread("a", ThreadStatus::Idle),
            thread("b", ThreadStatus::AwaitingInput),
            thread("c", ThreadStatus::Running),
            thread("d", ThreadStatus::Error),
            thread("e", ThreadStatus::AwaitingInput),
        ];
        assert_eq!(
            lines(&threads, true),
            [
                Line::Header(Group::NeedsYou, 2),
                Line::Thread(1),
                Line::Thread(4),
                Line::Header(Group::Running, 1),
                Line::Thread(2),
                Line::Header(Group::Recent, 2),
                Line::Thread(0),
                Line::Thread(3),
                Line::More,
            ]
        );
        assert_eq!(lines(&[], false), []);
    }
}
