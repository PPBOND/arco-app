//! The computer's home, laid out like Kettu's: a greeting with what needs the user, the
//! conversations waiting for an answer, then the project tree. Each project folds open on its
//! newest conversations (at most five, waiting and running ones first) and a footer to start a
//! new one or open the whole project. Hidden projects and missing folders are left out.

use crate::text;
use std::collections::{HashMap, HashSet};

use arco_mobile_core::{
    proto::{Project, ThreadStatus, ThreadSummary},
    session::{Link, Session},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    screens::{
        hosts::rgb,
        threads::{fill_agent_mark, fill_section, fill_session_row},
    },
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

    Greeting = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 4
        padding: {left: 20, right: 20, top: 2, bottom: 8}
        title = <LargeTitle> { width: Fill, flow: Right }
        <View> {
            width: Fill, height: Fit
            spacing: 5
            align: {y: 0.5}
            dot = <StateDot> { width: 8, height: 8, draw_bg: { color: (ARCO_SUCCESS) } }
            status = <Label> {
                width: Fill
                padding: 0
                flow: Right, draw_text: { color: (ARCO_TEXT2), text_style: <THEME_FONT_REGULAR> { font_size: 9.75 } }
            }
        }
    }

    NeedRow = <View> {
        width: Fill, height: Fit
        padding: {left: 16, right: 16, top: 10, bottom: 10}
        spacing: 12
        align: {y: 0.5}
        cursor: Hand
        <View> {
            width: 36, height: 36
            align: {x: 0.5, y: 0.5}
            show_bg: true
            draw_bg: {
                color: (ARCO_SUBTLE)
                fn pixel(self) -> vec4 {
                    let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                    sdf.circle(self.rect_size.x * 0.5, self.rect_size.y * 0.5, self.rect_size.x * 0.5);
                    sdf.fill(self.color);
                    return sdf.result;
                }
            }
            mark = <AgentMark> { width: 20, height: 20 }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 2
            title = <Label> {
                width: Fill
                padding: 0
                flow: Right, draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_BOLD> { font_size: 12.0 } }
            }
            summary = <Label> {
                width: Fill
                padding: 0
                flow: Right, draw_text: { color: (ARCO_TEXT2), text_style: <THEME_FONT_REGULAR> { font_size: 9.75 } }
            }
        }
        <View> {
            width: Fit, height: Fit
            spacing: 6
            align: {y: 0.5}
            <StateDot> { width: 8, height: 8 }
            when = <Label> {
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 9.75 } }
            }
        }
    }

    ProjectRow = <View> {
        width: Fill, height: 42
        padding: {left: 20, right: 20}
        spacing: 10
        align: {y: 0.5}
        cursor: Hand
        <View> {
            width: 20, height: 20
            align: {x: 0.5, y: 0.5}
            <Icon> {
                icon_walk: { width: 18, height: 18 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg"), color: #47A5F5 }
            }
        }
        <View> {
            width: Fill, height: Fit
            spacing: 6
            align: {y: 0.5}
            name = <Label> {
                padding: 0
                flow: Right, draw_text: { color: (ARCO_TEXT), text_style: <THEME_FONT_BOLD> { font_size: 12.0 } }
            }
            chevron_box = <View> {
                width: Fit, height: Fit
                chevron = <Icon> {
                    icon_walk: { width: 10, height: 10 }
                    draw_icon: { svg_file: dep("crate://self/resources/icons/down.svg"), color: (ARCO_FAINT) }
                }
            }
        }
        waiting = <View> {
            visible: false
            width: Fit, height: Fit
            spacing: 5
            align: {y: 0.5}
            <StateDot> {}
            waiting_count = <Label> {
                padding: 0
                draw_text: { color: (ARCO_ATT), text_style: <THEME_FONT_BOLD> { font_size: 9.4 } }
            }
        }
        failed = <View> {
            visible: false
            width: Fit, height: Fit
            spacing: 5
            align: {y: 0.5}
            <StateDot> { draw_bg: { color: (ARCO_DANGER) } }
            failed_count = <Label> {
                padding: 0
                draw_text: { color: (ARCO_DANGER), text_style: <THEME_FONT_BOLD> { font_size: 9.4 } }
            }
        }
        running = <View> {
            visible: false
            width: Fit, height: Fit
            spacing: 5
            align: {y: 0.5}
            <RunningMark> { width: 11, height: 11 }
            running_count = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT2), text_style: <THEME_FONT_BOLD> { font_size: 9.4 } }
            }
        }
        count_box = <View> {
            width: Fit, height: Fit
            count = <Label> {
                padding: 0
                draw_text: { color: (ARCO_FAINT), text_style: <THEME_FONT_REGULAR> { font_size: 9.4 } }
            }
        }
    }

    FooterRow = <View> {
        width: Fill, height: Fit
        padding: {left: 50, right: 20, top: 2, bottom: 8}
        spacing: 10
        align: {y: 0.5}
        new_box = <View> {
            width: Fit, height: Fit
            padding: {top: 6, bottom: 6, right: 6}
            spacing: 10
            align: {y: 0.5}
            cursor: Hand
            <View> {
                width: 20, height: 20
                align: {x: 0.5, y: 0.5}
                <Icon> {
                    icon_walk: { width: 13, height: 13 }
                    draw_icon: { svg_file: dep("crate://self/resources/icons/add.svg"), color: (ARCO_FAINT) }
                }
            }
            new_label = <Label> {
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_REGULAR> { font_size: 10.1 } }
            }
        }
        <View> { width: Fill, height: 1 }
        open_box = <View> {
            width: Fit, height: Fit
            padding: {top: 6, bottom: 6, left: 6}
            spacing: 3
            align: {y: 0.5}
            cursor: Hand
            open_label = <Label> {
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <THEME_FONT_BOLD> { font_size: 9.75 } }
            }
            <Icon> {
                icon_walk: { width: 10, height: 10 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_FAINT) }
            }
        }
    }

    pub ProjectsScreen = {{ProjectsScreen}} {
        icon_open: dep("crate://self/resources/icons/down.svg"),
        icon_closed: dep("crate://self/resources/icons/next.svg"),
        width: Fill, height: Fill
        flow: Down
        list = <PortalList> {
            width: Fill, height: Fill
            Greeting = <Greeting> {}
            Section = <KettuSection> {}
            Need = <NeedRow> {}
            Project = <ProjectRow> {}
            Session = <SessionRow> { padding: {top: 9, bottom: 9} }
            Footer = <FooterRow> {}
            Note = <View> {
                width: Fill, height: Fit
                padding: {left: 20, right: 20, top: 8, bottom: 8}
                text = <MutedText> { width: Fill }
            }
            Archived = <ArchivedFoot> {}
            Tail = <View> { width: Fill, height: 24 }
        }
    }
}

/// Conversations a folded-open project shows on the home.
const TREE_ROWS: usize = 5;

#[derive(Live, LiveHook, Widget)]
pub struct ProjectsScreen {
    #[deref]
    view: View,
    #[live]
    icon_open: LiveValue,
    #[live]
    icon_closed: LiveValue,
    #[rust]
    drawn: HashMap<usize, Target>,
    /// The menu each row opens on a long press, by row.
    #[rust]
    menus: HashMap<usize, WorkAction>,
    #[rust]
    host: String,
}

enum Target {
    Open(AppAction),
    Footer(String),
}

/// One project of the tree with its conversations among the newest ones.
#[derive(Debug)]
struct Node<'a> {
    project: &'a Project,
    /// Indices into `Session::recent`, waiting and running ones first.
    sessions: Vec<usize>,
    expanded: bool,
}

impl Node<'_> {
    fn total(&self) -> usize {
        (self.project.root_thread_count as usize).max(self.sessions.len())
    }
}

/// One line of the home.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    Greeting,
    All,
    NeedsHeader(usize),
    /// Index into `Session::active`.
    Need(usize),
    ProjectsHeader(usize),
    /// Index into the nodes.
    Project(usize),
    /// Index into `Session::recent`.
    Session(usize),
    /// The footer of a folded-open node.
    Footer(usize),
    Note(&'static str),
    /// The archived conversations of every project.
    Archived,
    Tail,
}

/// Projects by their latest activity, pinned ones first, each with its newest conversations.
fn nodes<'a>(session: &'a Session, collapsed: &HashSet<String>) -> Vec<Node<'a>> {
    let mut projects: Vec<&Project> = session.visible_projects().collect();
    projects.sort_by_key(|project| {
        let activity = project
            .last_root_activity_at
            .or(project.last_activity_at)
            .unwrap_or(0);
        (!project.pinned, std::cmp::Reverse(activity))
    });
    projects
        .into_iter()
        .map(|project| {
            let mut sessions: Vec<usize> = session
                .recent
                .iter()
                .enumerate()
                .filter(|(_, thread)| thread.cwd.as_deref() == Some(project.path.as_str()))
                .map(|(index, _)| index)
                .collect();
            // Stable: within each state the newest stays first.
            sessions.sort_by_key(|&index| match session.recent[index].status {
                ThreadStatus::AwaitingInput => 0,
                ThreadStatus::Running => 1,
                ThreadStatus::Idle | ThreadStatus::Error => 2,
            });
            let expanded = !sessions.is_empty() && !collapsed.contains(&project.path);
            Node {
                project,
                sessions,
                expanded,
            }
        })
        .collect()
}

fn lines(session: &Session, nodes: &[Node]) -> Vec<Line> {
    let mut lines = vec![Line::Greeting];
    let waiting: Vec<usize> = session
        .active
        .iter()
        .enumerate()
        .filter(|(_, thread)| thread.status == ThreadStatus::AwaitingInput)
        .map(|(index, _)| index)
        .collect();
    if !waiting.is_empty() {
        lines.push(Line::NeedsHeader(waiting.len()));
        lines.extend(waiting.into_iter().map(Line::Need));
    }
    lines.push(Line::All);
    lines.push(Line::ProjectsHeader(nodes.len()));
    if nodes.is_empty() {
        let hidden = session.projects.iter().any(|project| project.hidden);
        lines.push(Line::Note(if session.info().is_none() {
            tr!("正在加载项目…", "Loading projects…")
        } else if hidden {
            tr!(
                "项目都已隐藏。可在设置里重新显示。",
                "Every project is hidden. Show them again in Settings."
            )
        } else {
            tr!(
                "电脑还没有向这台设备共享项目。",
                "No projects are shared with this device yet."
            )
        }));
    }
    for (position, node) in nodes.iter().enumerate() {
        lines.push(Line::Project(position));
        if node.expanded {
            lines.extend(
                node.sessions
                    .iter()
                    .take(TREE_ROWS)
                    .map(|&index| Line::Session(index)),
            );
            lines.push(Line::Footer(position));
        }
    }
    lines.push(Line::Archived);
    lines.push(Line::Tail);
    lines
}

impl Widget for ProjectsScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let list = self.portal_list(ids!(list));
        let tapped = |view: ViewRef| view.finger_up(actions).is_some_and(|up| up.was_tap());
        let mut intents = Vec::new();
        for (row, item) in list.items_with_actions(actions) {
            let intent = match self.drawn.get(&row) {
                Some(Target::Open(action)) if tapped(item.as_view()) => Some(action.clone()),
                Some(Target::Footer(path)) => {
                    if tapped(item.view(ids!(new_box))) {
                        Some(AppAction::NewThreadIn(path.clone()))
                    } else if tapped(item.view(ids!(open_box))) {
                        Some(AppAction::OpenProject(Some(path.clone())))
                    } else {
                        None
                    }
                }
                _ => None,
            };
            intents.extend(intent);
        }
        for (row, _) in super::menu::held_rows(&list, actions) {
            if let Some(menu) = self.menus.get(&row) {
                intents.push(AppAction::Work(menu.clone()));
            }
        }
        for intent in intents {
            cx.widget_action(self.widget_uid(), &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let Some(state) = scope.data.get::<AppState>() else {
                continue;
            };
            let Some(session) = state.session() else {
                continue;
            };
            let nodes = nodes(session, &state.collapsed);
            let lines = lines(session, &nodes);
            let list = widget.as_portal_list();
            let host = state.active.as_ref().map_or("", |a| &a.record.id);
            if self.host != host {
                list.set_first_id_and_scroll(0, 0.0);
                self.host = host.to_owned();
            }
            self.drawn.clear();
            self.menus.clear();
            let width = cx.turtle().inner_rect().size.x;
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            list.set_item_range(cx, 0, lines.len());
            while let Some(index) = list.next_visible_item(cx) {
                let Some(line) = lines.get(index) else {
                    continue;
                };
                let row = match *line {
                    Line::All => {
                        let row = list.item(cx, index, live_id!(Project));
                        set_label(cx, &row.label(ids!(name)), tr!("全部会话", "All sessions"));
                        for view in [
                            row.view(ids!(chevron_box)),
                            row.view(ids!(waiting)),
                            row.view(ids!(failed)),
                            row.view(ids!(running)),
                            row.view(ids!(count_box)),
                        ] {
                            view.set_visible(cx, false);
                        }
                        self.drawn
                            .insert(index, Target::Open(AppAction::OpenProject(None)));
                        row
                    }
                    Line::Greeting => {
                        let row = list.item(cx, index, live_id!(Greeting));
                        fill_greeting(cx, &row, state, session);
                        row
                    }
                    Line::NeedsHeader(count) => {
                        let row = list.item(cx, index, live_id!(Section));
                        fill_section(cx, &row, tr!("等你处理", "Needs you"), Some(count));
                        row
                    }
                    Line::Need(position) => {
                        let row = list.item(cx, index, live_id!(Need));
                        if let Some(thread) = session.active.get(position) {
                            self.drawn.insert(
                                index,
                                Target::Open(AppAction::OpenThread(thread.id.clone())),
                            );
                            self.menus
                                .insert(index, WorkAction::ThreadMenu(thread.id.clone()));
                            fill_need(cx, &row, thread, width);
                        }
                        row
                    }
                    Line::ProjectsHeader(count) => {
                        let row = list.item(cx, index, live_id!(Section));
                        fill_section(cx, &row, tr!("项目", "Projects"), Some(count));
                        row
                    }
                    Line::Project(position) => {
                        let row = list.item(cx, index, live_id!(Project));
                        if let Some(node) = nodes.get(position) {
                            let chevron = if node.expanded {
                                self.icon_open.clone()
                            } else {
                                self.icon_closed.clone()
                            };
                            row.widget(ids!(chevron))
                                .apply_over(cx, live! { draw_icon: { svg_file: (chevron) } });
                            let path = node.project.path.clone();
                            self.menus.insert(index, WorkAction::ProjectMenu(path.clone()));
                            self.drawn.insert(
                                index,
                                Target::Open(if node.sessions.is_empty() {
                                    AppAction::OpenProject(Some(path))
                                } else {
                                    AppAction::ToggleProject(path)
                                }),
                            );
                            fill_project(cx, &row, node, session, width);
                        }
                        row
                    }
                    Line::Session(position) => {
                        let row = list.item(cx, index, live_id!(Session));
                        if let Some(thread) = session.recent.get(position) {
                            self.drawn.insert(
                                index,
                                Target::Open(AppAction::OpenThread(thread.id.clone())),
                            );
                            self.menus
                                .insert(index, WorkAction::ThreadMenu(thread.id.clone()));
                            fill_session_row(cx, &row, thread, 50.0, width);
                        }
                        row
                    }
                    Line::Footer(position) => {
                        let row = list.item(cx, index, live_id!(Footer));
                        if let Some(node) = nodes.get(position) {
                            self.drawn
                                .insert(index, Target::Footer(node.project.path.clone()));
                            fill_footer(cx, &row, node);
                        }
                        row
                    }
                    Line::Note(text) => {
                        let row = list.item(cx, index, live_id!(Note));
                        set_label(cx, &row.label(ids!(text)), text);
                        row
                    }
                    Line::Archived => {
                        let row = list.item(cx, index, live_id!(Archived));
                        set_label(
                            cx,
                            &row.label(ids!(text)),
                            tr!("已归档会话", "Archived conversations"),
                        );
                        self.drawn.insert(
                            index,
                            Target::Open(AppAction::Work(WorkAction::OpenArchived(None))),
                        );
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

/// "On GEEK", then what needs the user and how the computer is reached.
fn fill_greeting(cx: &mut Cx2d, row: &WidgetRef, state: &AppState, session: &Session) {
    let host = state
        .active
        .as_ref()
        .map_or_else(String::new, |active| active.record.label.clone());
    set_label(
        cx,
        &row.label(ids!(title)),
        &trf!("在 {host} 上", "On {host}"),
    );
    let waiting = session
        .active
        .iter()
        .filter(|thread| thread.status == ThreadStatus::AwaitingInput)
        .count();
    let running = session.active.len() - waiting;
    let relay = state
        .active
        .as_ref()
        .is_some_and(|active| active.record.relay.is_some());
    let (text, color) = match session.link() {
        Link::Ready => {
            let mut parts = Vec::new();
            if waiting > 0 {
                parts.push(trf!("{waiting} 项待处理", "{waiting} need you"));
            }
            if running > 0 {
                parts.push(trf!("{running} 个运行中", "{running} running"));
            }
            if parts.is_empty() {
                parts.push(tr!("这里没有需要你处理的", "Nothing needs you here").to_owned());
            }
            parts.push(if relay {
                tr!("经加密中继", "through the relay").to_owned()
            } else {
                tr!("已连接", "connected").to_owned()
            });
            (parts.join(" · "), rgb(0x2FB26A))
        }
        Link::Connecting { attempt: 0 } => (
            trf!("正在连接 {host}…", "Connecting to {host}…"),
            rgb(0x0060E2),
        ),
        Link::Connecting { .. } => (
            trf!("正在重新连接 {host}…", "Reconnecting to {host}…"),
            rgb(0xF2581B),
        ),
        Link::Offline { reason } => (trf!("离线：{reason}", "Offline: {reason}"), rgb(0x9A9A9A)),
        Link::Rejected => (
            tr!(
                "电脑拒绝了这台设备，请移除后重新配对。",
                "The computer refused this device. Remove it and pair again."
            )
            .to_owned(),
            rgb(0xDC3F3A),
        ),
    };
    set_label(cx, &row.label(ids!(status)), &text);
    row.view(ids!(dot))
        .apply_over(cx, live! { draw_bg: { color: (color) } });
}

fn fill_need(cx: &mut Cx2d, row: &WidgetRef, thread: &ThreadSummary, width: f64) {
    let title = thread.title.trim();
    let text_title = text::one_line(title, text::columns(width - 132., 11.25));
    set_label(
        cx,
        &row.label(ids!(title)),
        if title.is_empty() {
            tr!("未命名会话", "Untitled")
        } else {
            &text_title
        },
    );
    let project = thread.cwd.as_deref().map(crate::app::project_name);
    let preview = thread
        .preview
        .as_deref()
        .map(crate::render::first_line)
        .filter(|preview| !preview.trim().is_empty())
        .unwrap_or(tr!("等你回答", "Waiting for you"));
    let summary = match project {
        Some(project) => format!("{project} · {preview}"),
        None => preview.to_owned(),
    };
    set_label(
        cx,
        &row.label(ids!(summary)),
        &text::one_line(&summary, text::columns(width - 132., 10.)),
    );
    set_label(
        cx,
        &row.label(ids!(when)),
        &super::short_ago(thread.updated_at),
    );
    fill_agent_mark(cx, &row.view(ids!(mark)), &thread.agent_id);
}

fn fill_project(cx: &mut Cx2d, row: &WidgetRef, node: &Node, session: &Session, width: f64) {
    set_label(
        cx,
        &row.label(ids!(name)),
        &text::one_line(&node.project.name, text::columns(width - 148., 12.)),
    );
    row.view(ids!(chevron_box))
        .set_visible(cx, !node.sessions.is_empty());
    let states = |status: ThreadStatus| {
        node.sessions
            .iter()
            .filter(|&&index| session.recent[index].status == status)
            .count()
    };
    let waiting = states(ThreadStatus::AwaitingInput);
    let running = states(ThreadStatus::Running);
    let failed = node
        .sessions
        .iter()
        .filter(|&&index| super::menu::has_unseen_failure(&session.recent[index]))
        .count();
    // Folded open, the conversations say it all; folded, the row sums them up: waiting first,
    // then failures nobody looked at, then running ones, like the desktop's sidebar.
    let folded = !node.expanded;
    row.view(ids!(waiting))
        .set_visible(cx, folded && waiting > 0);
    row.view(ids!(failed))
        .set_visible(cx, folded && waiting == 0 && failed > 0);
    row.view(ids!(running))
        .set_visible(cx, folded && waiting == 0 && failed == 0 && running > 0);
    set_label(cx, &row.label(ids!(waiting_count)), &waiting.to_string());
    set_label(cx, &row.label(ids!(failed_count)), &failed.to_string());
    set_label(cx, &row.label(ids!(running_count)), &running.to_string());
    let count = if node.total() == 0 {
        tr!("空", "Empty").to_owned()
    } else {
        node.total().to_string()
    };
    row.view(ids!(count_box))
        .set_visible(cx, folded && waiting == 0 && failed == 0 && running == 0);
    set_label(cx, &row.label(ids!(count)), &count);
}

fn fill_footer(cx: &mut Cx2d, row: &WidgetRef, node: &Node) {
    set_label(
        cx,
        &row.label(ids!(new_label)),
        tr!("新建会话", "New session"),
    );
    let total = node.total();
    let open = if total > TREE_ROWS {
        trf!("全部 {total}", "All {total}")
    } else {
        tr!("打开项目", "Open project").to_owned()
    };
    set_label(cx, &row.label(ids!(open_label)), &open);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(path: &str, activity: i64, roots: u32) -> Project {
        serde_json::from_value(serde_json::json!({
            "path": path, "name": path.trim_start_matches('/'), "exists": true, "pinned": false,
            "hidden": false, "threadCount": roots, "lastActivityAt": activity,
            "rootThreadCount": roots, "lastRootActivityAt": activity
        }))
        .unwrap()
    }

    fn thread(id: &str, cwd: &str, status: &str, updated_at: i64) -> ThreadSummary {
        serde_json::from_value(serde_json::json!({
            "id": id, "agentId": "codex", "nativeId": id, "title": id, "cwd": cwd,
            "updatedAt": updated_at, "source": "arco", "status": status, "live": true,
            "resumable": true, "childCount": 0, "archived": false, "pinned": false,
            "internal": false
        }))
        .unwrap()
    }

    #[test]
    fn the_tree_puts_recent_projects_first_and_folds_on_request() {
        let mut session = Session::new("device");
        session.projects = vec![
            project("/old", 1, 1),
            project("/busy", 9, 7),
            project("/empty", 5, 0),
        ];
        session.recent = vec![
            thread("a", "/busy", "idle", 9),
            thread("b", "/busy", "running", 8),
            thread("c", "/busy", "awaiting_input", 7),
            thread("d", "/old", "idle", 1),
        ];
        let open = nodes(&session, &HashSet::new());
        let order: Vec<_> = open.iter().map(|node| node.project.path.as_str()).collect();
        assert_eq!(order, ["/busy", "/empty", "/old"]);
        // Waiting, then running, then the rest.
        assert_eq!(open[0].sessions, [2, 1, 0]);
        assert!(open[0].expanded && !open[1].expanded);
        assert_eq!(open[0].total(), 7);
        assert_eq!(
            lines(&session, &open),
            [
                Line::Greeting,
                Line::All,
                Line::ProjectsHeader(3),
                Line::Project(0),
                Line::Session(2),
                Line::Session(1),
                Line::Session(0),
                Line::Footer(0),
                Line::Project(1),
                Line::Project(2),
                Line::Session(3),
                Line::Footer(2),
                Line::Archived,
                Line::Tail,
            ]
        );
        let folded = nodes(&session, &HashSet::from(["/busy".to_owned()]));
        assert!(!folded[0].expanded);
        assert_eq!(
            lines(&session, &folded)[3..5],
            [Line::Project(0), Line::Project(1)]
        );
    }
}
