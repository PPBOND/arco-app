//! The projects tab: the title with the order the projects follow, then a card per project. A
//! card unfolds to the project's newest conversations, one plain line each (at most five, waiting
//! and running ones first), and a footer to start a new one or open the whole project. Hidden
//! projects and missing folders are left out; while the computer cannot be reached, a line above
//! the cards says why.

use std::collections::{HashMap, HashSet};

use arco_mobile_core::{
    proto::ThreadStatus,
    session::{Link, Session},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    kit::swipe_row::{self, surface},
    screens::{
        hosts::rgb,
        threads::{ChatState, bind_swipe, fill_chat_line, fill_state, swipe_action},
    },
    state::{AppAction, AppState, ProjectSort},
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

    // Why the computer cannot be reached, above the rows while it cannot.
    pub StatusRow = <View> {
        width: Fill, height: Fit
        margin: {left: 16, right: 16, top: 8, bottom: 2}
        padding: {left: 14, right: 14, top: 10, bottom: 10}
        spacing: 9
        align: {y: 0.5}
        show_bg: true
        draw_bg: {
            color: (ARCO_FILL)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, 7.0);
                sdf.fill(self.color);
                return sdf.result;
            }
        }
        dot = <StateDot> { draw_bg: { color: (ARCO_SUCCESS) } }
        status = <Label> {
            width: Fill
            padding: 0
            draw_text: { color: (ARCO_TEXT2), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } }
        }
    }

    // What a page says when it has nothing to list.
    pub PageNote = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 6
        align: {x: 0.5}
        padding: {left: 40, right: 40, top: 96, bottom: 40}
        icon_box = <View> {
            width: Fit, height: Fit
            margin: {bottom: 8}
            note_icon = <Symbol> {
                icon_walk: { width: 52, height: 52 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/tab-chats.svg"), color: (ARCO_FAINT) }
            }
        }
        title = <Label> {
            padding: 0
            align: {x: 0.5}
            draw_text: { color: (ARCO_TEXT), text_style: <ArcoStrong> { font_size: 14.25 } }
        }
        text = <Label> {
            width: Fill
            padding: 0
            align: {x: 0.5}
            draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB), line_spacing: 1.36 } }
        }
        retry = <QuietButton> { visible: false, margin: {top: 12}, enable_long_press: true }
    }

    ProjectsHead = <View> {
        width: Fill, height: Fit
        padding: {left: 20, right: 16, top: 2, bottom: 2}
        align: {y: 0.5}
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 2
            text = <LargeTitle> {}
            count = <MutedText> {}
        }
        sort = <ChipButton> {
            enable_long_press: true
            icon_walk: { width: 17, height: 17, margin: {right: 4} }
            draw_icon: { svg_file: dep("crate://self/resources/icons/filter.svg") }
        }
    }

    // The top of a project's card: its folder and name, how much is in it, and what goes on in
    // it while it is folded.
    ProjectRow = <TapGroupRow> {
        margin: {top: 14}
        padding: {left: 14, right: 12, top: 11, bottom: 11}
        draw_bg: { inset: 64.0 }
        <View> {
            width: 38, height: 38
            align: {x: 0.5, y: 0.5}
            <Symbol> {
                icon_walk: { width: 34, height: 34 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/folder_fill.svg"), color: (ARCO_FOLDER) }
            }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 1
            name = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_HEAD) } } }
            facts = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } } }
        }
        state_box = <StateBox> {}
        chevron = <Symbol> {
            icon_walk: { width: 16, height: 16 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/down.svg"), color: (ARCO_FAINT) }
        }
    }

    // The end of an unfolded project's card, in line with its conversations: another one, or all
    // of them.
    FooterRow = <GroupRow> {
        padding: {left: 0, right: 0, top: 0, bottom: 0}
        spacing: 0
        new_box = <View> {
            width: Fill, height: 44
            padding: {left: 14}
            spacing: 12
            align: {y: 0.5}
            cursor: Hand
            <View> {
                width: 38, height: Fit
                align: {x: 0.5}
                <Symbol> { draw_icon: { svg_file: dep("crate://self/resources/icons/add.svg"), color: (ARCO_PRIMARY) } }
            }
            new_label = <Label> {
                padding: 0
                draw_text: { color: (ARCO_PRIMARY), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_PILL) } }
            }
        }
        open_box = <View> {
            width: Fit, height: 44
            padding: {left: 14, right: 12}
            spacing: 3
            align: {y: 0.5}
            cursor: Hand
            open_label = <Label> {
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB) } }
            }
            <ChevronMark> {}
        }
    }

    pub ProjectsScreen = {{ProjectsScreen}} {
        show_bg: true, draw_bg: { color: (ARCO_DESK) }
        icon_open: dep("crate://self/resources/icons/down.svg"),
        icon_closed: dep("crate://self/resources/icons/next.svg"),
        width: Fill, height: Fill
        flow: Down
        list = <PortalList> {
            reuse_items: true
            width: Fill, height: Fill
            scroll_bar: { bar_size: 0.0 }
            Status = <StatusRow> {}
            Head = <ProjectsHead> {}
            Changes = <LinkRow> {
                margin: {top: 12}
                icon_box = { link_icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/changes.svg") } } }
            }
            Add = <LinkRow> {
                icon_box = { link_icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/add.svg") } } }
            }
            Project = <ProjectRow> {}
            Session = <SwipeChatLine> {}
            Footer = <FooterRow> {}
            Note = <PageNote> {
                icon_box = { note_icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg") } } }
            }
            // Room for the last rows above the tab bar.
            Tail = <View> { width: Fill, height: 116 }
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
    #[rust]
    host: String,
    #[rust]
    tree: Tree,
    #[rust]
    binding: Option<(u64, u64, i64)>,
}

// An input action can arrive after the host reorders projects. Retain the
// IDs that were drawn, never a borrow into Session across frames.
enum Target {
    Open(AppAction),
    Footer(String),
    /// The projects' title, whose chip changes their order.
    Head,
    Retry,
}

impl Target {
    fn menu(&self) -> Option<WorkAction> {
        match self {
            Self::Open(AppAction::OpenThread(id)) => Some(WorkAction::ThreadMenu(id.clone())),
            Self::Open(AppAction::ToggleProject(path) | AppAction::OpenProject(Some(path))) => {
                Some(WorkAction::ProjectMenu(path.clone()))
            }
            _ => None,
        }
    }
}

/// One project of the tree with its conversations among the newest ones.
#[derive(Debug)]
struct Node {
    project: usize,
    roots: usize,
    /// Indices into `Session::recent`, waiting and running ones first.
    sessions: Vec<usize>,
    expanded: bool,
}

impl Node {
    fn total(&self) -> usize {
        self.roots.max(self.sessions.len())
    }
}

/// One line of the home.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Line {
    /// Why the computer cannot be reached.
    Status,
    ProjectsHeader(usize),
    /// Opens what is left uncommitted in every project.
    Changes,
    /// Makes another folder of the computer a project.
    Add,
    /// Index into the nodes.
    Project(usize),
    /// Index into `Session::recent`.
    Session(usize),
    /// The footer of a folded-open node.
    Footer(usize),
    Note(&'static str),
    Tail,
}

/// The projection owns only indices and counts. It never borrows a network snapshot.
#[derive(Default)]
struct Tree {
    revision: Option<(u64, u64)>,
    nodes: Vec<Node>,
    lines: Vec<Line>,
    total: usize,
}

impl Tree {
    // Session revisions cover the host's data. App revisions also cover local
    // changes such as sort, disclosure state, navigation and language.
    fn sync(&mut self, session: &Session, state: &AppState) -> bool {
        let key = (session.revision(), state.revision);
        if self.revision == Some(key) {
            return false;
        }
        self.nodes = nodes(session, &state.collapsed, state.project_sort);
        self.lines = lines(session, &self.nodes);
        self.total = self.nodes.iter().map(Node::total).sum();
        self.revision = Some(key);
        true
    }
}

/// Bucket recent conversations once, keeping the host order within a status.
fn nodes(session: &Session, collapsed: &HashSet<String>, sort: ProjectSort) -> Vec<Node> {
    let mut projects: Vec<_> = session.indexed_projects().collect();
    let mut by_path = HashMap::<&str, Vec<usize>>::new();
    for (index, thread) in session.recent.iter().enumerate() {
        if let Some(path) = thread.cwd.as_deref() {
            by_path.entry(path).or_default().push(index);
        }
    }
    match sort {
        ProjectSort::Recent => projects.sort_by_key(|(_, project)| {
            let activity = project
                .last_root_activity_at
                .or(project.last_activity_at)
                .unwrap_or(0);
            (!project.pinned, std::cmp::Reverse(activity))
        }),
        ProjectSort::Name => projects
            .sort_by_cached_key(|(_, project)| (!project.pinned, project.name.to_lowercase())),
    }
    projects
        .into_iter()
        .map(|(project_index, project)| {
            let mut sessions = by_path.remove(project.path.as_str()).unwrap_or_default();
            // Stable: within each state the newest stays first.
            sessions.sort_by_key(|&index| {
                let thread = &session.recent[index];
                match thread.status {
                    ThreadStatus::AwaitingInput => 0,
                    ThreadStatus::Running => 1,
                    ThreadStatus::Idle | ThreadStatus::Error if thread.pinned => 2,
                    ThreadStatus::Idle | ThreadStatus::Error => 3,
                }
            });
            let expanded = !sessions.is_empty() && !collapsed.contains(&project.path);
            Node {
                project: project_index,
                roots: project.root_thread_count as usize,
                sessions,
                expanded,
            }
        })
        .collect()
}

fn lines(session: &Session, nodes: &[Node]) -> Vec<Line> {
    let mut lines = Vec::new();
    if session.link() != &Link::Ready {
        lines.push(Line::Status);
    }
    lines.insert(0, Line::ProjectsHeader(nodes.len()));
    if nodes.is_empty() {
        let hidden = session.projects.iter().any(|project| project.hidden);
        lines.push(Line::Note(if session.link() != &Link::Ready {
            tr!(
                "连接后将自动显示这台电脑上的项目。",
                "Projects appear once the computer connects."
            )
        } else if session.loading_projects() {
            tr!(
                "正在获取项目和最近会话。",
                "Fetching projects and recent conversations."
            )
        } else if session.projects_failed() {
            tr!(
                "无法读取项目，请重试。",
                "Could not load projects. Try again."
            )
        } else if hidden {
            tr!(
                "项目都已隐藏。可在设置里重新显示。",
                "Every project is hidden. Show them again in Settings."
            )
        } else {
            tr!(
                "点“添加项目”，选择电脑上的一个文件夹。",
                "Tap \"Add a project\" and choose a folder of the computer."
            )
        }));
    }
    if !nodes.is_empty() {
        lines.push(Line::Changes);
    }
    // In reach before the first project, and beside the other row about all of them.
    if session.link() == &Link::Ready && !session.loading_projects() {
        let note = lines.iter().position(|line| matches!(line, Line::Note(_)));
        lines.insert(note.unwrap_or(lines.len()), Line::Add);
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
    lines.push(Line::Tail);
    lines
}

impl Widget for ProjectsScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        let steady = swipe_row::steady(cx, event);
        self.view
            .handle_event(cx, steady.as_ref().unwrap_or(event), scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let list = self.portal_list(ids!(list));
        let tapped = |view: ViewRef| view.finger_up(actions).is_some_and(|up| up.was_tap());
        let mut intents = Vec::new();
        for (row, item) in list.items_with_actions(actions) {
            let intent = match self.drawn.get(&row) {
                Some(Target::Open(action)) if tapped(surface(&item).as_view()) => {
                    Some(action.clone())
                }
                Some(Target::Retry) if item.button(ids!(retry)).clicked(actions) => {
                    Some(AppAction::RefreshProjects)
                }
                Some(Target::Head) => item
                    .button(ids!(sort))
                    .clicked(actions)
                    .then_some(AppAction::ToggleProjectSort),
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
            if let Some(menu) = self.drawn.get(&row).and_then(Target::menu) {
                intents.push(AppAction::Work(menu));
            }
        }
        for (row, action) in swipe_row::chosen(&list, actions) {
            if let Some(Target::Open(AppAction::OpenThread(id))) = self.drawn.get(&row) {
                intents.extend(swipe_action(id, action, scope.data.get::<AppState>()));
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

            let list = widget.as_portal_list();
            let host = state.active.as_ref().map_or("", |a| &a.record.id);
            if self.host != host {
                list.set_first_id_and_scroll(0, 0.0);
                self.host = host.to_owned();
                self.tree.revision = None;
            }
            let changed = self.tree.sync(session, state);
            let nodes = &self.tree.nodes;
            let lines = &self.tree.lines;
            let binding = (
                cx.turtle().inner_rect().size.x.to_bits(),
                cx.current_dpi_factor().to_bits(),
                arco_mobile_core::now_ms() / 60_000,
            );
            let rebind = changed || self.binding != Some(binding);
            if rebind {
                self.binding = Some(binding);
                self.drawn.clear();
            }
            super::keep_in_range(&list, lines.len());
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            list.set_item_range(cx, 0, lines.len());
            while let Some(index) = list.next_visible_item(cx) {
                let Some(line) = lines.get(index) else {
                    continue;
                };
                // Register the retained widget as visible. A recycled widget
                // has no entry at this index yet and must be bound below.
                if !rebind && let Some((template, _)) = list.get_item(index) {
                    list.item(cx, index, template)
                        .draw_all(cx, &mut Scope::empty());
                    continue;
                }
                let row = match *line {
                    Line::Status => {
                        let row = list.item(cx, index, live_id!(Status));
                        fill_status(cx, &row, state, session);
                        row
                    }
                    Line::ProjectsHeader(count) => {
                        let row = list.item(cx, index, live_id!(Head));
                        set_label(cx, &row.label(ids!(text)), tr!("项目", "Projects"));
                        let total = self.tree.total;
                        let summary = if count == 0 {
                            state
                                .active
                                .as_ref()
                                .map_or_else(String::new, |active| active.record.label.clone())
                        } else {
                            let projects = if count == 1 {
                                tr!("1 个项目", "1 project").to_owned()
                            } else {
                                trf!("{count} 个项目", "{count} projects")
                            };
                            format!("{projects} · {}", chats_text(total))
                        };
                        set_label(cx, &row.label(ids!(count)), &summary);
                        let sort = row.button(ids!(sort));
                        sort.set_visible(cx, count > 1);
                        style::set_button(
                            cx,
                            &sort,
                            match state.project_sort {
                                ProjectSort::Recent => tr!("最近活动", "Recent"),
                                ProjectSort::Name => tr!("名称", "Name"),
                            },
                        );
                        self.drawn.insert(index, Target::Head);
                        row
                    }
                    Line::Changes => {
                        let row = list.item(cx, index, live_id!(Changes));
                        let last = lines.get(index + 1) != Some(&Line::Add);
                        style::place_in_group(cx, &row, true, last);
                        set_label(
                            cx,
                            &row.label(ids!(text)),
                            tr!("未提交的改动", "Uncommitted changes"),
                        );
                        self.drawn.insert(
                            index,
                            Target::Open(AppAction::Work(WorkAction::OpenChanges)),
                        );
                        row
                    }
                    Line::Add => {
                        let row = list.item(cx, index, live_id!(Add));
                        let first = index.checked_sub(1).and_then(|before| lines.get(before))
                            != Some(&Line::Changes);
                        style::place_in_group(cx, &row, first, true);
                        let gap = if first { 12.0 } else { 0.0 };
                        row.apply_over(cx, live! { margin: { top: (gap) } });
                        set_label(cx, &row.label(ids!(text)), tr!("添加项目", "Add a project"));
                        self.drawn.insert(
                            index,
                            Target::Open(AppAction::Work(WorkAction::ChooseProject)),
                        );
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
                            let path = session.projects[node.project].path.clone();
                            self.drawn.insert(
                                index,
                                Target::Open(if node.sessions.is_empty() {
                                    AppAction::OpenProject(Some(path))
                                } else {
                                    AppAction::ToggleProject(path)
                                }),
                            );
                            style::place_in_group(cx, &row, true, !node.expanded);
                            fill_project(cx, &row, node, session);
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
                            style::place_in_group(cx, &row, false, false);
                            fill_chat_line(cx, &row, thread);
                            bind_swipe(cx, &row, thread, state);
                        }
                        row
                    }
                    Line::Footer(position) => {
                        let row = list.item(cx, index, live_id!(Footer));
                        if let Some(node) = nodes.get(position) {
                            self.drawn.insert(
                                index,
                                Target::Footer(session.projects[node.project].path.clone()),
                            );
                            style::place_in_group(cx, &row, false, true);
                            fill_footer(cx, &row, node);
                        }
                        row
                    }
                    Line::Note(text) => {
                        let row = list.item(cx, index, live_id!(Note));
                        let busy = session.loading_projects();
                        let title = if !state.is_ready() {
                            tr!("等待连接", "Waiting for connection")
                        } else if busy {
                            tr!("正在同步", "Syncing")
                        } else if session.projects_failed() {
                            tr!("同步失败", "Sync failed")
                        } else {
                            tr!("暂无可见项目", "No visible projects")
                        };
                        set_label(cx, &row.label(ids!(title)), title);
                        let retry = row.button(ids!(retry));
                        retry.set_visible(cx, state.is_ready() && !busy);
                        crate::style::set_button(cx, &retry, tr!("刷新项目", "Refresh projects"));
                        self.drawn.insert(index, Target::Retry);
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

/// How the computer is reached while it cannot be: connecting, offline or refused.
pub(crate) fn fill_status(cx: &mut Cx2d, row: &WidgetRef, state: &AppState, session: &Session) {
    let host = state
        .active
        .as_ref()
        .map_or_else(String::new, |active| active.record.label.clone());
    let (text, color) = match session.link() {
        Link::Ready => (
            tr!("已连接", "Connected").to_owned(),
            rgb(crate::style::GREEN),
        ),
        Link::Connecting { attempt: 0 } => (
            trf!("正在连接 {host}…", "Connecting to {host}…"),
            rgb(crate::style::BLUE),
        ),
        Link::Connecting { .. } => (
            trf!("正在重新连接 {host}…", "Reconnecting to {host}…"),
            rgb(crate::style::ORANGE),
        ),
        Link::Offline { reason } => (
            trf!("离线：{reason}", "Offline: {reason}"),
            rgb(crate::style::GRAY),
        ),
        Link::Rejected => (
            tr!(
                "电脑拒绝了这台设备，请移除后重新配对。",
                "The computer refused this device. Remove it and pair again."
            )
            .to_owned(),
            rgb(crate::style::RED),
        ),
    };
    set_label(cx, &row.label(ids!(status)), &text);
    row.view(ids!(dot))
        .apply_over(cx, live! { draw_bg: { color: (color) } });
}

fn chats_text(count: usize) -> String {
    match count {
        0 => tr!("还没有会话", "No conversations").to_owned(),
        1 => tr!("1 个会话", "1 chat").to_owned(),
        n => trf!("{n} 个会话", "{n} chats"),
    }
}

fn fill_project(cx: &mut Cx2d, row: &WidgetRef, node: &Node, session: &Session) {
    let project = &session.projects[node.project];
    set_label(cx, &row.label(ids!(name)), &project.name);
    let count = chats_text(node.total());
    let when = project
        .last_root_activity_at
        .or(project.last_activity_at)
        .map(super::ago)
        .filter(|when| !when.is_empty());
    let facts = match when {
        Some(when) if node.total() > 0 => format!("{count} · {when}"),
        _ => count,
    };
    set_label(cx, &row.label(ids!(facts)), &facts);
    // An unfolded project shows states on the conversations themselves. A folded one shows the
    // most urgent: waiting, then unseen failures, then running.
    let state = [ChatState::Waiting, ChatState::Failed, ChatState::Running]
        .into_iter()
        .filter(|_| !node.expanded)
        .find_map(|state| {
            let count = node
                .sessions
                .iter()
                .filter(|&&index| ChatState::of(&session.recent[index]) == Some(state))
                .count();
            (count > 0).then_some((state, count))
        });
    let (state, count) = state.unzip();
    fill_state(cx, row, state, count);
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
    use arco_mobile_core::proto::{Project, ThreadSummary};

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
        let open = nodes(&session, &HashSet::new(), ProjectSort::Recent);
        let order: Vec<_> = open
            .iter()
            .map(|node| session.projects[node.project].path.as_str())
            .collect();
        assert_eq!(order, ["/busy", "/empty", "/old"]);

        // Waiting, then running, then the rest.
        assert_eq!(open[0].sessions, [2, 1, 0]);
        assert!(open[0].expanded && !open[1].expanded);
        assert_eq!(open[0].total(), 7);
        // Not connected, a line says so above the tree.
        assert_eq!(
            lines(&session, &open),
            [
                Line::ProjectsHeader(3),
                Line::Status,
                Line::Changes,
                Line::Project(0),
                Line::Session(2),
                Line::Session(1),
                Line::Session(0),
                Line::Footer(0),
                Line::Project(1),
                Line::Project(2),
                Line::Session(3),
                Line::Footer(2),
                Line::Tail,
            ]
        );
        let folded = nodes(
            &session,
            &HashSet::from(["/busy".to_owned()]),
            ProjectSort::Recent,
        );
        assert!(!folded[0].expanded);
        assert_eq!(
            lines(&session, &folded)[3..5],
            [Line::Project(0), Line::Project(1)]
        );
    }

    #[test]
    fn scrolling_reuses_the_tree_and_folding_rebuilds_it() {
        let mut state = AppState::default();
        let mut session = Session::new("test");
        session.projects = vec![project("/work", 2, 4), project("/empty", 1, 0)];
        session.recent = vec![thread("a", "/work", "running", 2)];
        let mut tree = Tree::default();
        assert!(tree.sync(&session, &state));
        assert_eq!(tree.total, 4);
        assert!(tree.lines.contains(&Line::Session(0)));
        assert!(!tree.sync(&session, &state));
        state.collapsed.insert("/work".into());
        state.revision += 1;
        assert!(tree.sync(&session, &state));
        assert!(!tree.lines.contains(&Line::Session(0)));
        session.set_draft_text("a", "updated");
        assert!(tree.sync(&session, &state));
    }

    #[test]
    fn menu_uses_the_displayed_target_even_after_a_list_update() {
        let thread = Target::Open(AppAction::OpenThread("one".into()));
        assert!(matches!(thread.menu(), Some(WorkAction::ThreadMenu(id)) if id=="one"));
        for action in [
            AppAction::ToggleProject("/a".into()),
            AppAction::OpenProject(Some("/a".into())),
        ] {
            assert!(
                matches!(Target::Open(action).menu(), Some(WorkAction::ProjectMenu(path)) if path=="/a")
            );
        }
        assert!(Target::Footer("/a".into()).menu().is_none());
    }

    /// The chip beside the projects' title orders them by their latest activity or by name.
    #[test]
    fn the_chip_orders_projects_by_activity_or_by_name() {
        let mut session = Session::new("device");
        session.projects = vec![project("/busy", 9, 1), project("/aaa", 1, 1)];
        let order = |sort| -> Vec<String> {
            nodes(&session, &HashSet::new(), sort)
                .iter()
                .map(|node| session.projects[node.project].path.clone())
                .collect()
        };
        assert_eq!(order(ProjectSort::Recent), ["/busy", "/aaa"]);
        assert_eq!(order(ProjectSort::Name), ["/aaa", "/busy"]);
    }
}
