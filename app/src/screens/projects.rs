//! The projects tab: the projects' title with the
//! order they follow, then the project tree. Each project folds open on its newest
//! conversations (at most five, waiting and running ones first) and a footer to start a new one
//! or open the whole project. Hidden projects and missing folders are left out. What waits for
//! the user is in the overview of the top bar, and the archived conversations have a tab of
//! their own; while the computer cannot be reached, a line above the tree says why.

use crate::text;
use std::collections::{HashMap, HashSet};

use arco_mobile_core::{
    proto::{ThreadStatus, ThreadSummary},
    session::{Link, Session},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    screens::{hosts::rgb, threads::fill_session_row},
    state::{AppAction, AppState, ProjectSort},
    style::set_label,
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::screens::threads::*;

    // Why the computer cannot be reached, above the tree while it cannot.
    pub StatusRow = <View> {
        width: Fill, height: Fit
        padding: {left: 20, right: 20, top: 6, bottom: 4}
        spacing: 7
        align: {y: 0.5}
        dot = <StateDot> { width: 8, height: 8, draw_bg: { color: (ARCO_SUCCESS) } }
        status = <Label> {
            width: Fill
            padding: 0
            draw_text: { color: (ARCO_TEXT2), text_style: <THEME_FONT_REGULAR> { font_size: 9.75 } }
        }
    }

    // A single static illustration with the project count and sort order.
    ProjectsHead = <View> {
        width: Fill, height: 118, flow: Overlay
        margin: {left: 16, right: 16, top: 3, bottom: 10}
        <RoundImage> {
            width: Fill, height: Fill, fit: Stretch
            source: dep("crate://self/resources/galaxy.png")
            draw_bg: {radius: 9.0}
        }
        <View> {
            width: Fill, height: Fill
            flow: Down, spacing: 6
            padding: {left: 16, right: 16, top: 12, bottom: 10}
            text = <LargeTitle> { draw_text:{color:#FFFFFF} }
            count = <Label> {padding:0,draw_text:{color:#DEE9FF,text_style:<THEME_FONT_REGULAR>{font_size:10.0}}}
            <View> {width:1,height:Fill}
            sort = <RoundedView> {
                width: Fit, height: 30
                padding: {left: 10, right: 10}
                spacing: 6
                align: {y: 0.5}
                cursor: Hand
                draw_bg: {color: #42557BAB, border_radius: 7.5, border_size:0.7,border_color:#D4E5FF5A}
                <Icon> {
                    icon_walk: { width: 13, height: Fit }
                    draw_icon: { svg_file: dep("crate://self/resources/icons/clock.svg"), color: #FFFFFF }
                }
                sort_label = <Label> {
                    padding: 0
                    draw_text: { color: #FFFFFF, text_style: <THEME_FONT_REGULAR> { font_size: 9.5 } }
                }
                <Icon> {icon_walk: {width: 9,height: Fit} draw_icon: {svg_file:dep("crate://self/resources/icons/down.svg"), color:#FFFFFF}}
            }
        }
    }

    pub NeedRow = <RoundedView> {
        width: Fill, height: 64, flow: Down
        margin: {left: 16, right: 16, bottom: 6}
        cursor: Hand
        draw_bg: {color: (ARCO_SURFACE), border_radius: 8.0, border_size: 0.6, border_color: (ARCO_BORDER)}
        <View> {
            width: Fill, height: 64, spacing: 11
            padding: {left: 14,right: 14}
            align: {y: 0.5}
            badge = <RoundedView> {
                width: 36,height: 36,flow: Overlay,align: {x:0.5,y:0.5}
                draw_bg: {color: (ARCO_PRIMARY_SOFT),border_radius: 6.}
                idle_box = <View> {width:36,height:36,align:{x:0.5,y:0.5} idle_icon = <Icon> {icon_walk:{width:19,height:Fit} draw_icon:{svg_file:dep("crate://self/resources/icons/nav-chats.svg"),color:(ARCO_PRIMARY)}} }
                running_box = <View> {width:36,height:36,align:{x:0.5,y:0.5} running_icon = <Icon> {icon_walk:{width:21,height:Fit} draw_icon:{svg_file:dep("crate://self/resources/icons/nav-pulse.svg"),color:(ARCO_SUCCESS)}} }
                attention_box = <View> {width:36,height:36,align:{x:0.5,y:0.5} attention_icon = <Icon> {icon_walk:{width:20,height:Fit} draw_icon:{svg_file:dep("crate://self/resources/icons/nav-attention.svg"),color:(ARCO_WARNING)}} }
            }
            <View> {
                width: Fill, height: Fit
                flow: Down, spacing: 4
                title = <Label> {width:Fill, padding: 0,flow: Right,draw_text:{color:(ARCO_TEXT),text_style:<ConversationStrong>{font_size:11.7}}}
                summary = <Label> {width:Fill,padding: 0,flow: Right,draw_text:{color:(ARCO_MUTED),text_style:<ConversationBody>{font_size:9.9}}}
            }
            when = <Label> {padding:0,flow:Right,draw_text:{color:(ARCO_MUTED),text_style:<ConversationBody>{font_size:9.0}}}
        }

    }

    // Project, session and action rows share the icon centre (45), text inset
    // (70) and trailing inset (30). Keep the entire folder row tappable.
    ProjectRow = <RoundedView> {
        width: Fill, height: 48
        margin: {left:16,right:16,top:2,bottom:2}
        padding: {left: 14, right: 12}
        draw_bg: {color: (ARCO_SURFACE), border_radius: 8.0, border_size: 0.6, border_color: (ARCO_BORDER)}
        spacing: 10
        align: {y: 0.5}
        cursor: Hand
        <RoundedView> {
            width: 30, height: 30
            draw_bg: {color: (ARCO_PRIMARY_SOFT), border_radius: 5.0}
            align: {x: 0.5, y: 0.5}
            <Icon> {
                icon_walk: { width: 18, height: Fit }
                draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg"), color: (ARCO_PRIMARY) }
            }
        }
        <View> {
            width: Fill, height: Fit
            spacing: 6
            align: {y: 0.5}
            name = <Label> {
                padding: 0
                flow: Right, draw_text: { color: (ARCO_TEXT), text_style: <ConversationStrong> { font_size: 12.0 } }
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
                draw_text: { color: (ARCO_ATT), text_style: <ConversationStrong> { font_size: 9.4 } }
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
                draw_text: { color: (ARCO_DANGER), text_style: <ConversationStrong> { font_size: 9.4 } }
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
                draw_text: { color: (ARCO_TEXT2), text_style: <ConversationStrong> { font_size: 9.4 } }
            }
        }
        count_box = <View> {
            width: Fit, height: Fit
            count = <Label> {
                padding: 0
                draw_text: { color: (ARCO_FAINT), text_style: <ConversationBody> { font_size: 9.4 } }
            }
        }
    }

    FooterRow = <View> {
        width: Fill, height: Fit
        padding: {left: 35, right: 30, top: 0, bottom: 4}
        spacing: 10
        align: {y: 0.5}
        new_box = <View> {
            width: Fit, height: Fit
            padding: {top: 6, bottom: 6, right: 6}
            spacing: 15
            align: {y: 0.5}
            cursor: Hand
            <View> {
                width: 20, height: 20
                align: {x: 0.5, y: 0.5}
                <Icon> {
                    icon_walk: { width: 13, height: 13 }
                    draw_icon: { svg_file: dep("crate://self/resources/icons/add.svg"), color: (ARCO_PRIMARY) }
                }
            }
            new_label = <Label> {
                padding: 0
                draw_text: { color: (ARCO_PRIMARY), text_style: <THEME_FONT_REGULAR> { font_size: 10.1 } }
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
                draw_text: { color: (ARCO_PRIMARY), text_style: <THEME_FONT_BOLD> { font_size: 9.75 } }
            }
            <Icon> {
                icon_walk: { width: 10, height: 10 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_PRIMARY) }
            }
        }
    }

    pub ProjectsScreen = {{ProjectsScreen}} {
        show_bg: true, draw_bg: {color:(ARCO_DESK)}
        icon_open: dep("crate://self/resources/icons/down.svg"),
        icon_closed: dep("crate://self/resources/icons/next.svg"),
        width: Fill, height: Fill
        flow: Down
        list = <PortalList> {
            reuse_items: true
            width: Fill, height: Fill
            Status = <StatusRow> {}
            Head = <ProjectsHead> {}
            Project = <ProjectRow> {}
            Session = <SessionRow> { spacing: 10, padding: {left: 31, right: 28, top: 7, bottom: 7} }
            Footer = <FooterRow> {}
            Note = <RoundedView> {
                width: Fill, height: Fit,flow:Down,spacing:10
                padding: 22,margin:{left:16,right:16,top:4}
                draw_bg:{color:(ARCO_SURFACE),border_radius:9.0}
                box = <RoundedView> {
                    width: 44,height:44,align:{x:0.5,y:0.5}
                    draw_bg:{color:(ARCO_PRIMARY_SOFT),border_radius:6.5}
                    <Icon> { icon_walk:{width:24,height:Fit} draw_icon:{svg_file:dep("crate://self/resources/icons/folder.svg"),color:(ARCO_PRIMARY)} }
                }
                title = <TitleText> {width:Fill}
                text = <MutedText> { width: Fill }
                retry = <QuietButton> {enable_long_press:true}
            }
            // Room for the last rows above the dock.
            Tail = <View> { width: Fill, height: 96 }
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
            sessions.sort_by_key(|&index| match session.recent[index].status {
                ThreadStatus::AwaitingInput => 0,
                ThreadStatus::Running => 1,
                ThreadStatus::Idle | ThreadStatus::Error => 2,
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
    lines.push(Line::ProjectsHeader(nodes.len()));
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
                "在电脑端打开一个项目并共享给手机，然后刷新。",
                "Open and share a project on the computer, then refresh."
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
                Some(Target::Retry) if item.button(ids!(retry)).clicked(actions) => {
                    Some(AppAction::RefreshProjects)
                }
                Some(Target::Head) => {
                    tapped(item.view(ids!(sort))).then_some(AppAction::ToggleProjectSort)
                }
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
            let width = cx.turtle().inner_rect().size.x;
            let binding = (
                width.to_bits(),
                cx.current_dpi_factor().to_bits(),
                arco_mobile_core::now_ms() / 60_000,
            );
            let rebind = changed || self.binding != Some(binding);
            if rebind {
                self.binding = Some(binding);
                self.drawn.clear();
            }
            // Collapsing the last expanded project can shorten the list beyond
            // the current scroll anchor. Never ask PortalList for a missing row.
            if changed && list.first_id() >= lines.len() {
                list.set_first_id_and_scroll(lines.len().saturating_sub(1), 0.0);
            }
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
                        let summary = if count == 0 {
                            state
                                .active
                                .as_ref()
                                .map(|a| text::one_line(&a.record.label, 20))
                                .unwrap_or_default()
                        } else {
                            let total = self.tree.total;
                            trf!(
                                "{count} 个项目  ·  {total} 个会话",
                                "{count} projects  ·  {total} chats"
                            )
                        };
                        set_label(cx, &row.label(ids!(count)), &summary);
                        row.view(ids!(sort)).set_visible(cx, count > 1);
                        set_label(
                            cx,
                            &row.label(ids!(sort_label)),
                            match state.project_sort {
                                ProjectSort::Recent => tr!("最近活动", "Recent activity"),
                                ProjectSort::Name => tr!("名称", "Name"),
                            },
                        );
                        self.drawn.insert(index, Target::Head);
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
                            fill_session_row(
                                cx,
                                &row,
                                thread,
                                width - 35.0 - 30.0 - 20.0 - 2.0 * 15.0,
                            );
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
        Link::Ready => (tr!("已连接", "Connected").to_owned(), rgb(0x2FB26A)),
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

/// A conversation of the overview: its agent, title, project with what it last said, and when.
pub(crate) fn fill_need(cx: &mut Cx2d, row: &WidgetRef, thread: &ThreadSummary, width: f64) {
    let title = thread.title.trim();
    let text_title = text::one_line(title, text::columns(width - 155., 11.7));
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
        .unwrap_or(match thread.status {
            ThreadStatus::Running => tr!("运行中", "Running"),
            ThreadStatus::AwaitingInput => tr!("等你回答", "Waiting for you"),
            ThreadStatus::Error => tr!("失败", "Failed"),
            ThreadStatus::Idle => &thread.agent_id,
        });
    let fill = rgb(match thread.status {
        ThreadStatus::Running => 0xE1F7EC,
        ThreadStatus::AwaitingInput => 0xFFF1DB,
        ThreadStatus::Error => 0xFFEBEB,
        ThreadStatus::Idle => 0xE7F2FF,
    });
    row.view(ids!(badge))
        .apply_over(cx, live! {draw_bg:{color:(fill)}});
    row.view(ids!(idle_box))
        .set_visible(cx, thread.status == ThreadStatus::Idle);
    row.view(ids!(running_box))
        .set_visible(cx, thread.status == ThreadStatus::Running);
    let warning = row.widget(ids!(attention_icon));
    row.view(ids!(attention_box)).set_visible(
        cx,
        matches!(
            thread.status,
            ThreadStatus::Error | ThreadStatus::AwaitingInput
        ),
    );
    let ink = rgb(if thread.status == ThreadStatus::Error {
        0xDB3B34
    } else {
        0xD87600
    });
    warning.apply_over(cx, live! {draw_icon:{color:(ink)}});
    let summary = match project {
        Some(project) => format!("{project} · {preview}"),
        None => preview.to_owned(),
    };
    set_label(
        cx,
        &row.label(ids!(summary)),
        &text::one_line(&summary, text::columns(width - 155., 10.)),
    );
    set_label(
        cx,
        &row.label(ids!(when)),
        &super::short_ago(thread.updated_at),
    );
}

fn fill_project(cx: &mut Cx2d, row: &WidgetRef, node: &Node, session: &Session, width: f64) {
    set_label(
        cx,
        &row.label(ids!(name)),
        &text::one_line(
            &session.projects[node.project].name,
            text::columns(width - 162., 12.),
        ),
    );
    row.view(ids!(chevron_box))
        .set_visible(cx, !node.sessions.is_empty());
    // Expanded projects show status on the conversations themselves. Folded
    // ones show one counter: waiting, then unseen failures, then running.
    let (mut waiting, mut failed, mut running) = (0usize, 0usize, 0usize);
    if !node.expanded {
        for &index in &node.sessions {
            let thread = &session.recent[index];
            waiting += usize::from(thread.status == ThreadStatus::AwaitingInput);
            failed += usize::from(super::menu::has_unseen_failure(thread));
            running += usize::from(thread.status == ThreadStatus::Running);
        }
    }
    let mut show_total = !node.expanded;
    for (container, label, value) in [
        (ids!(waiting), ids!(waiting_count), waiting),
        (ids!(failed), ids!(failed_count), failed),
        (ids!(running), ids!(running_count), running),
    ] {
        let show = show_total && value > 0;
        row.view(container).set_visible(cx, show);
        if show {
            set_label(cx, &row.label(label), &value.to_string());
            show_total = false;
        }
    }
    row.view(ids!(count_box)).set_visible(cx, show_total);
    if show_total {
        let count = match node.total() {
            0 => tr!("空", "Empty").to_owned(),
            n => n.to_string(),
        };
        set_label(cx, &row.label(ids!(count)), &count);
    }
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
    use arco_mobile_core::proto::Project;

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
                Line::Status,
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
            lines(&session, &folded)[2..4],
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
