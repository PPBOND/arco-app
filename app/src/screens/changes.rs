//! The changes tab, where Kettu lists artifacts: an agent's work in Arco is the code it changed,
//! so each project shows its branch and how many files are left uncommitted
//! (`workspace.gitStatus`, asked for when the tab opens). A tap opens the project's files,
//! which start with those changes; a long press opens the project's menu.

use std::collections::HashMap;

use arco_mobile_core::{
    proto::Project,
    session::{Link, ProjectChanges, Session},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    screens::threads::fill_section,
    state::{AppAction, AppState},
    style::set_label,
    text,
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::screens::threads::*;

    // One project: its folder, name, branch and changes, and a chevron.
    ChangeRow = <View> {
        width: Fill, height: Fit
        padding: {left: 20, right: 16, top: 11, bottom: 11}
        spacing: 12
        align: {y: 0.5}
        cursor: Hand
        <View> {
            width: 20, height: 20
            align: {x: 0.5, y: 0.5}
            <Icon> {
                icon_walk: { width: 18, height: 18 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg"), color: (ARCO_FOLDER) }
            }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 3
            name = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT), text_style: <ConversationStrong> { font_size: 12.0 } }
            }
            facts = <Label> {
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: 9.75 } }
            }
        }
        count_box = <RoundedView> {
            visible: false
            width: Fit, height: 22
            padding: {left: 8, right: 8}
            align: {x: 0.5, y: 0.5}
            draw_bg: { color: (ARCO_ACCENT_SOFT), border_radius: 5.5 }
            count = <Label> {
                padding: 0
                draw_text: { color: (ARCO_ACCENT_DOWN), text_style: <ConversationStrong> { font_size: 9.0 } }
            }
        }
        <Icon> {
            icon_walk: { width: 10, height: 10 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_FAINT) }
        }
    }

    pub ChangesScreen = {{ChangesScreen}} {
        width: Fill, height: Fill
        flow: Down
        list = <PortalList> {
            width: Fill, height: Fill
            Section = <KettuSection> {}
            Change = <ChangeRow> {}
            Note = <View> {
                width: Fill, height: Fit
                padding: {left: 20, right: 20, top: 8, bottom: 8}
                text = <MutedText> { width: Fill }
            }
            // Room for the last rows above the dock.
            Tail = <View> { width: Fill, height: 96 }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct ChangesScreen {
    #[deref]
    view: View,
    /// The project each drawn row stands for, by row.
    #[rust]
    rows: HashMap<usize, String>,
}

/// One line of the tab.
enum Line<'a> {
    Section(usize),
    Change(&'a Project),
    Note(&'static str),
    Tail,
}

/// The projects the home lists, those with uncommitted changes first, each group by its latest
/// activity.
fn projects(session: &Session) -> Vec<&Project> {
    let mut projects: Vec<&Project> = session.visible_projects().collect();
    let changed = |project: &Project| match session.changes.by_project.get(&project.path) {
        Some(ProjectChanges::Ready(git)) => git.is_repo && !git.files.is_empty(),
        _ => false,
    };
    projects.sort_by_key(|project| {
        let activity = project
            .last_root_activity_at
            .or(project.last_activity_at)
            .unwrap_or(0);
        (!changed(project), std::cmp::Reverse(activity))
    });
    projects
}

fn lines(session: &Session) -> Vec<Line<'_>> {
    let projects = projects(session);
    let mut lines = vec![Line::Section(projects.len())];
    if projects.is_empty() {
        lines.push(Line::Note(if session.info().is_none() {
            tr!("正在加载项目…", "Loading projects…")
        } else {
            tr!(
                "电脑还没有向这台设备共享项目。",
                "No projects are shared with this device yet."
            )
        }));
    }
    lines.extend(projects.into_iter().map(Line::Change));
    lines.push(Line::Tail);
    lines
}

/// What the row says under the project's name, and how many files changed when any did.
/// `online`: the computer is connected, so a project without an answer was never asked about
/// (beyond the projects the tab asks about) rather than waiting for the connection.
fn facts(changes: Option<&ProjectChanges>, online: bool) -> (String, Option<usize>) {
    match changes {
        None if online => (
            tr!("点开查看改动", "Open it to see its changes").to_owned(),
            None,
        ),
        None | Some(ProjectChanges::Loading) => (tr!("正在读取…", "Reading…").to_owned(), None),
        Some(ProjectChanges::Failed(error)) => (
            trf!("读不到 Git 状态：{error}", "Could not read its Git state: {error}"),
            None,
        ),
        Some(ProjectChanges::Ready(git)) if !git.is_repo => {
            (tr!("不是 Git 仓库", "Not a Git repository").to_owned(), None)
        }
        Some(ProjectChanges::Ready(git)) => {
            let branch = git
                .branch
                .clone()
                .unwrap_or_else(|| tr!("分离的 HEAD", "detached HEAD").to_owned());
            if git.files.is_empty() {
                (
                    trf!("{branch} · 没有未提交的改动", "{branch} · nothing uncommitted"),
                    None,
                )
            } else {
                let count = git.files.len();
                (
                    trf!("{branch} · {count} 处变更", "{branch} · {count} changes"),
                    Some(count),
                )
            }
        }
    }
}

impl Widget for ChangesScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let list = self.portal_list(ids!(list));
        let mut intents = Vec::new();
        for (row, _) in super::tapped_rows(&list, actions) {
            if let Some(path) = self.rows.get(&row) {
                intents.push(AppAction::Work(WorkAction::OpenFiles(path.clone())));
            }
        }
        for (row, _) in super::menu::held_rows(&list, actions) {
            if let Some(path) = self.rows.get(&row) {
                intents.push(AppAction::Work(WorkAction::ProjectMenu(path.clone())));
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
            let Some(session) = scope.data.get::<AppState>().and_then(AppState::session) else {
                continue;
            };
            let lines = lines(session);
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
                let row = match line {
                    Line::Section(count) => {
                        let row = list.item(cx, index, live_id!(Section));
                        fill_section(cx, &row, tr!("变更", "Changes"), Some(*count));
                        row
                    }
                    Line::Change(project) => {
                        let row = list.item(cx, index, live_id!(Change));
                        let (facts, count) = facts(
                            session.changes.by_project.get(&project.path),
                            *session.link() == Link::Ready,
                        );
                        set_label(
                            cx,
                            &row.label(ids!(name)),
                            &text::one_line(&project.name, text::columns(width - 150., 12.)),
                        );
                        set_label(
                            cx,
                            &row.label(ids!(facts)),
                            &text::one_line(&facts, text::columns(width - 150., 9.75)),
                        );
                        row.view(ids!(count_box)).set_visible(cx, count.is_some());
                        set_label(
                            cx,
                            &row.label(ids!(count)),
                            &count.map(|count| count.to_string()).unwrap_or_default(),
                        );
                        self.rows.insert(index, project.path.clone());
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
    use arco_mobile_core::proto::rpc::{GitFileChange, GitStatusResult};

    use super::*;

    #[test]
    fn a_project_says_its_branch_and_how_many_files_changed() {
        let status = |files: usize, is_repo: bool| {
            ProjectChanges::Ready(GitStatusResult {
                is_repo,
                root: Some("/w".into()),
                branch: Some("main".into()),
                dirty: files > 0,
                files: (0..files)
                    .map(|index| GitFileChange {
                        path: format!("f{index}"),
                        status: "modified".into(),
                        additions: None,
                        deletions: None,
                        old_path: None,
                    })
                    .collect(),
            })
        };
        assert_eq!(
            facts(Some(&status(3, true)), true),
            ("main · 3 处变更".to_owned(), Some(3))
        );
        assert_eq!(facts(Some(&status(0, true)), true).1, None);
        assert!(facts(Some(&status(0, true)), true).0.contains("没有未提交"));
        assert_eq!(facts(Some(&status(0, false)), true).0, "不是 Git 仓库");
        assert_eq!(facts(Some(&ProjectChanges::Loading), true).0, "正在读取…");
        // Offline every project waits for the connection; online one never asked about says
        // how to see its changes instead of reading forever.
        assert_eq!(facts(None, false).0, "正在读取…");
        assert_eq!(facts(None, true).0, "点开查看改动");
    }
}
