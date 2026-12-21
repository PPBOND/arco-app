//! The folder a new conversation starts in, like Kettu's folder picker: the subfolders of the
//! folder on screen, the Git worktrees of its repository and the other projects. The host lets a
//! paired phone into the folders of its known projects only, so the picker starts at the
//! project and goes no higher than a project's root. Creating a worktree is for the computer's
//! own window.

use std::collections::HashMap;

use arco_mobile_core::{tr, trf};
use makepad_widgets::*;

use crate::{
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

    FolderRow = <ListRow> {
        flow: Right, spacing: 10
        align: {y: 0.5}
        margin: {left: 14, right: 14, top: 3, bottom: 3}
        padding: {left: 14, right: 14, top: 11, bottom: 11}
        icon = <Icon> {
            icon_walk: { width: 18, height: 18 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg"), color: (ARCO_MUTED) }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 2
            name = <Label> {
                width: Fill
                padding: 0
                flow: Right, draw_text: { color: (ARCO_TEXT), text_style: <ConversationBody> { font_size: 10.5 } }
            }
            detail_box = <View> {
                width: Fill, height: Fit
                detail = <Label> {
                    width: Fill
                    padding: 0
                    flow: Right, draw_text: { color: (ARCO_FAINT), text_style: <ConversationBody> { font_size: 8.75 } }
                }
            }
        }
        <Icon> {
            icon_walk: { width: 10, height: 10 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_FAINT) }
        }
    }

    pub FoldersScreen = {{FoldersScreen}} {
        width: Fill, height: Fill
        flow: Overlay
        <View> {
            width: Fill, height: Fill
            flow: Down
            <View> {
                width: Fill, height: Fit
                flow: Down, spacing: 6
                padding: {left: 18, right: 16, top: 4, bottom: 6}
                <View> {
                    width: Fill, height: Fit
                    spacing: 8, align: {y: 0.5}
                    up = <ChipButton> {
                        draw_icon: { svg_file: dep("crate://self/resources/icons/back.svg") }
                    }
                    path = <StrongText> { width: Fill, flow: Right }
                }
                status = <View> {
                    width: Fill, height: Fit
                    text = <MutedText> { width: Fill }
                }
            }
            list = <PortalList> {
                width: Fill, height: Fill
                Section = <SectionTitle> {}
                Folder = <FolderRow> {}
                Worktree = <FolderRow> {
                    icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/branch.svg") } }
                }
                // Room under the last row for the floating button.
                Tail = <View> { width: Fill, height: 90 }
            }
        }
        bar = <View> {
            width: Fill, height: Fill
            align: {y: 1.0}
            padding: {left: 14, right: 14, bottom: 14}
            pick = <ArcoButton> { width: Fill }
        }
    }
}

/// One row of the picker and what tapping it does.
enum Row {
    Section(String),
    Folder {
        name: String,
        detail: String,
        action: WorkAction,
    },
    Worktree {
        name: String,
        detail: String,
        action: WorkAction,
    },
}

fn rows(state: &AppState) -> Vec<Row> {
    let Some(session) = state.session() else {
        return Vec::new();
    };
    let folders = &session.workbench.folders;
    let here = folders.shown_path().unwrap_or_default();
    let mut rows = Vec::new();
    let subfolders: Vec<_> = folders.folders().collect();
    if !subfolders.is_empty() {
        rows.push(Row::Section(tr!("子文件夹", "Folders").to_owned()));
        rows.extend(subfolders.into_iter().map(|entry| Row::Folder {
            name: entry.name.clone(),
            detail: String::new(),
            action: WorkAction::BrowseFolder(entry.path.clone()),
        }));
    }
    let worktrees = folders
        .worktrees
        .as_ref()
        .filter(|worktrees| worktrees.is_repo && worktrees.worktrees.len() > 1);
    if let Some(worktrees) = worktrees {
        rows.push(Row::Section(tr!("Git 工作树", "Git worktrees").to_owned()));
        rows.extend(worktrees.worktrees.iter().map(|worktree| {
            let branch = worktree.branch.clone().unwrap_or_else(|| {
                let head = worktree.head.as_deref().unwrap_or_default();
                trf!(
                    "游离于 {}",
                    "detached at {}",
                    arco_mobile_core::workbench::short_id(head)
                )
            });
            let mut detail = branch;
            if worktree.is_main {
                detail.push_str(tr!(" · 主工作树", " · main worktree"));
            }
            if worktree.path == here {
                detail.push_str(tr!(" · 当前", " · here"));
            }
            // A worktree beside the repository can sit outside every project, where the host
            // refuses to start a conversation. Opening it lets the host check it first, and only
            // a folder it listed can be picked.
            Row::Worktree {
                name: super::tail(&worktree.path, 40),
                detail,
                action: WorkAction::BrowseFolder(worktree.path.clone()),
            }
        }));
    }
    let others: Vec<_> = session
        .visible_projects()
        .filter(|project| project.path != here)
        .collect();
    if !others.is_empty() {
        rows.push(Row::Section(tr!("其他项目", "Other projects").to_owned()));
        rows.extend(others.into_iter().map(|project| Row::Folder {
            name: project.name.clone(),
            detail: super::tail(&project.path, 44),
            action: WorkAction::BrowseFolder(project.path.clone()),
        }));
    }
    rows
}

#[derive(Live, LiveHook, Widget)]
pub struct FoldersScreen {
    #[deref]
    view: View,
    /// What each row did when it was drawn.
    #[rust]
    drawn: HashMap<usize, WorkAction>,
}

impl Widget for FoldersScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let Some(folders) = scope
            .data
            .get::<AppState>()
            .and_then(AppState::session)
            .map(|session| &session.workbench.folders)
        else {
            return;
        };
        let mut intents = Vec::new();
        if self.button(ids!(up)).clicked(actions)
            && let Some(parent) = folders.listing.as_ref().and_then(|l| l.parent.clone())
        {
            intents.push(WorkAction::BrowseFolder(parent));
        }
        if self.button(ids!(pick)).clicked(actions)
            && let Some(path) = folders.listing.as_ref().map(|listing| listing.path.clone())
        {
            intents.push(WorkAction::PickFolder(path));
        }
        let list = self.portal_list(ids!(list));
        for (row, _) in super::tapped_rows(&list, actions) {
            if let Some(action) = self.drawn.get(&row) {
                intents.push(action.clone());
            }
        }
        for intent in intents {
            cx.widget_action(self.widget_uid(), &scope.path, AppAction::Work(intent));
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(state) = scope.data.get::<AppState>() {
            self.fill(cx, state);
        }
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let Some(state) = scope.data.get::<AppState>() else {
                continue;
            };
            let rows = rows(state);
            let list = widget.as_portal_list();
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            let width = cx.turtle().inner_rect().size.x;
            self.drawn.clear();
            list.set_item_range(cx, 0, rows.len() + 1);
            while let Some(index) = list.next_visible_item(cx) {
                let item = match rows.get(index) {
                    Some(Row::Section(title)) => {
                        let item = list.item(cx, index, live_id!(Section));
                        set_label(cx, &item.label(ids!(text)), title);
                        set_label(cx, &item.label(ids!(count)), "");
                        item
                    }
                    Some(Row::Folder {
                        name,
                        detail,
                        action,
                    }) => {
                        let item = list.item(cx, index, live_id!(Folder));
                        fill_row(cx, &item, name, detail, width);
                        self.drawn.insert(index, action.clone());
                        item
                    }
                    Some(Row::Worktree {
                        name,
                        detail,
                        action,
                    }) => {
                        let item = list.item(cx, index, live_id!(Worktree));
                        fill_row(cx, &item, name, detail, width);
                        self.drawn.insert(index, action.clone());
                        item
                    }
                    None => list.item(cx, index, live_id!(Tail)),
                };
                item.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}

impl FoldersScreen {
    fn fill(&mut self, cx: &mut Cx2d, state: &AppState) {
        let Some(session) = state.session() else {
            return;
        };
        let folders = &session.workbench.folders;
        let width = cx.turtle().rect().size.x;
        let path = folders.shown_path().unwrap_or_default();
        set_label(
            cx,
            &self.label(ids!(path)),
            &super::tail(path, text::columns(width - 150.0, 12.0)),
        );
        let up = self.button(ids!(up));
        up.set_visible(
            cx,
            folders
                .listing
                .as_ref()
                .is_some_and(|listing| listing.parent.is_some()),
        );
        style::set_button(cx, &up, tr!("上一级", "Up"));
        let text = match (&folders.error, folders.loading) {
            (Some(error), _) => error.clone(),
            (None, true) => tr!("正在读取文件夹…", "Reading the folder…").to_owned(),
            (None, false) => tr!(
                "新会话会在下方按钮所示的文件夹里开始。只能选择电脑上已有项目里的文件夹。",
                "The new conversation starts in the folder the button names. Only folders inside the computer's projects can be chosen."
            )
            .to_owned(),
        };
        set_label(cx, &self.label(ids!(status.text)), &text);
        let pick = self.button(ids!(pick));
        let chosen = folders
            .listing
            .as_ref()
            .map(|listing| listing.path.as_str());
        let label = match chosen {
            Some(path) if Some(path) == session.new_thread.cwd.as_deref() => {
                tr!("继续使用这个文件夹", "Keep this folder").to_owned()
            }
            Some(path) => trf!(
                "在“{}”开始",
                "Start in \"{}\"",
                text::one_line(crate::app::project_name(path), 24)
            ),
            None => tr!("在这里开始", "Start here").to_owned(),
        };
        style::set_button(cx, &pick, &label);
        style::set_enabled(cx, &pick, chosen.is_some() && !folders.loading);
    }
}

fn fill_row(cx: &mut Cx2d, item: &WidgetRef, name: &str, detail: &str, width: f64) {
    set_label(
        cx,
        &item.label(ids!(name)),
        &text::one_line(name, text::columns(width - 110.0, 10.5)),
    );
    item.view(ids!(detail_box))
        .set_visible(cx, !detail.is_empty());
    set_label(
        cx,
        &item.label(ids!(detail)),
        &text::one_line(detail, text::columns(width - 110.0, 8.75)),
    );
}

#[cfg(test)]
mod tests {
    use arco_mobile_core::{
        hosts::HostRecord,
        pairing::HostOrigin,
        proto::rpc::{WorktreeInfo, WorktreesResult},
        session::Session,
    };
    use serde_json::json;

    use super::*;
    use crate::state::Active;

    fn worktree(path: &str, is_main: bool) -> WorktreeInfo {
        WorktreeInfo {
            path: path.into(),
            branch: Some("main".into()),
            head: None,
            is_main,
            is_current: is_main,
            detached: false,
        }
    }

    #[test]
    fn worktrees_open_for_the_host_to_check_before_one_can_be_picked() {
        let mut session = Session::new("device");
        let folders = &mut session.workbench.folders;
        folders.listing = Some(
            serde_json::from_value(json!({"path": "/repo", "parent": null, "entries": []}))
                .unwrap(),
        );
        // The host just refused to list the worktree beside the repository.
        folders.path = Some("/feature".into());
        folders.worktrees = Some(WorktreesResult {
            is_repo: true,
            main_root: Some("/repo".into()),
            worktrees: vec![worktree("/repo", true), worktree("/feature", false)],
        });
        let record = HostRecord {
            id: "host".into(),
            origin: HostOrigin::parse("https://desk.example.test").unwrap(),
            relay: None,
            label: "desk".into(),
            device_name: "Phone".into(),
            device_id: "d".repeat(32),
            paired_at: 1,
            last_connected_at: None,
        };
        let state = AppState {
            active: Some(Active { record, session }),
            ..Default::default()
        };
        let worktrees: Vec<_> = rows(&state)
            .into_iter()
            .filter_map(|row| match row {
                Row::Worktree { detail, action, .. } => Some((detail, action)),
                _ => None,
            })
            .collect();
        assert_eq!(worktrees.len(), 2);
        // Nothing is picked unseen: each worktree opens, and the host lists it or refuses.
        assert!(matches!(&worktrees[0].1, WorkAction::BrowseFolder(path) if path == "/repo"));
        assert!(matches!(&worktrees[1].1, WorkAction::BrowseFolder(path) if path == "/feature"));
        // "Here" is the folder on screen, not the refused one, and so is the title.
        assert!(worktrees[0].0.ends_with("当前"), "{}", worktrees[0].0);
        assert!(!worktrees[1].0.contains("当前"), "{}", worktrees[1].0);
        let (_, subtitle) = crate::workbench::titles(&state, crate::state::Screen::Folders);
        assert_eq!(subtitle, "repo");
    }
}
