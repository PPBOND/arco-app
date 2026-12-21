//! A project's Git history, read-only like the desktop's history view: the commits (of HEAD or
//! of every branch and tag) and the local branches; a commit with its message and changed
//! files; and one file's changes in that commit, line by line. Long lines are cut into parts
//! so a row never needs more glyphs than the phone's atlas holds.

use std::collections::HashMap;

use arco_mobile_core::{
    proto::rpc::{GitCommitResult, GitRefLabel, GitReviewRowKind},
    tr, trf,
    workbench::{Branches, short_id},
};
use makepad_widgets::*;

use crate::{
    screens::hosts::rgb,
    state::{AppAction, AppState},
    style::{self, set_label},
    text,
    workbench::{GitTab, WorkAction},
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    TabButton = <Button> {
        width: Fit, height: 30
        padding: {left: 14, right: 14, top: 0, bottom: 0}
        margin: 0
        align: {x: 0.5, y: 0.5}
        draw_text: {
            color: (ARCO_TEXT2)
            color_hover: (ARCO_TEXT2)
            color_down: (ARCO_TEXT2)
            color_focus: (ARCO_TEXT2)
            color_disabled: (ARCO_FAINT)
            text_style: <ConversationBody> { font_size: 9.5 }
        }
        draw_bg: {
            instance chosen: 0.0
            uniform theme_raised: (ARCO_RAISED)
            uniform theme_border: (ARCO_BORDER)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.5, 0.5, self.rect_size.x - 1.0, self.rect_size.y - 1.0, 3.5);
                sdf.fill_keep(mix(mix(#FFFFFF00, self.theme_border, self.down), self.theme_raised, self.chosen));
                sdf.stroke(mix(#FFFFFF00, self.theme_border, self.chosen), 1.0);
                return sdf.result;
            }
        }
    }

    CommitRow = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 3
        padding: {left: 20, right: 20, top: 10, bottom: 10}
        cursor: Hand
        subject = <Label> {
            width: Fill
            padding: 0
            flow: Right, draw_text: { color: (ARCO_TEXT), text_style: <ConversationBody> { font_size: 11.0 } }
        }
        meta = <Label> {
            width: Fill
            padding: 0
            flow: Right, draw_text: { color: (ARCO_FAINT), text_style: <ConversationBody> { font_size: 9.0 } }
        }
        refs_box = <View> {
            width: Fill, height: Fit
            refs = <Label> {
                width: Fill
                padding: 0
                flow: Right, draw_text: { color: (ARCO_PRIMARY), text_style: <ConversationBody> { font_size: 9.0 } }
            }
        }
    }

    BranchRow = <View> {
        width: Fill, height: Fit
        padding: {left: 20, right: 20, top: 11, bottom: 11}
        spacing: 10
        align: {y: 0.5}
        <Icon> {
            icon_walk: { width: 16, height: 16 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/branch.svg"), color: (ARCO_MUTED) }
        }
        name = <Label> {
            width: Fill
            padding: 0
            flow: Right, draw_text: { color: (ARCO_TEXT), text_style: <ConversationBody> { font_size: 11.0 } }
        }
        current = <View> {
            width: Fit, height: Fit
            <Tag> {}
        }
    }

    Note = <View> {
        width: Fill, height: Fit
        padding: {left: 20, right: 20, top: 8, bottom: 8}
        text = <MutedText> { width: Fill }
    }

    pub GitLogScreen = {{GitLogScreen}} {
        width: Fill, height: Fill
        flow: Down
        <View> {
            width: Fill, height: Fit
            padding: {left: 14, right: 14, top: 4, bottom: 6}
            spacing: 8
            align: {y: 0.5}
            <RoundedView> {
                width: Fit, height: Fit
                flow: Right, spacing: 2
                padding: 3
                draw_bg: { color: (ARCO_SUBTLE), border_radius: 5.0 }
                commits_tab = <TabButton> {}
                branches_tab = <TabButton> {}
            }
            <View> { width: Fill, height: 1 }
            scope = <ChipButton> {}
        }
        status = <View> {
            width: Fill, height: Fit
            padding: {left: 20, right: 20, top: 2, bottom: 4}
            text = <MutedText> { width: Fill }
        }
        list = <PortalList> {
            width: Fill, height: Fill
            Commit = <CommitRow> {}
            Branch = <BranchRow> {}
            More = <Note> { align: {x: 0.5} }
            Tail = <View> { width: Fill, height: 24 }
        }
    }

    FileRow = <View> {
        width: Fill, height: Fit
        padding: {left: 20, right: 16, top: 9, bottom: 9}
        spacing: 8
        align: {y: 0.5}
        cursor: Hand
        status = <Label> {
            width: 52
            padding: 0
            draw_text: { color: (ARCO_ACCENT), text_style: <ConversationBody> { font_size: 8.75 } }
        }
        path = <Label> {
            width: Fill
            padding: 0
            flow: Right, draw_text: { color: (ARCO_TEXT), text_style: <ConversationBody> { font_size: 10.0 } }
        }
        counts = <Label> {
            padding: 0
            draw_text: { color: (ARCO_FAINT), text_style: <ConversationBody> { font_size: 8.75 } }
        }
    }

    pub CommitScreen = {{CommitScreen}} {
        width: Fill, height: Fill
        flow: Down
        list = <PortalList> {
            width: Fill, height: Fill
            Head = <View> {
                width: Fill, height: Fit
                flow: Down, spacing: 5
                padding: {left: 20, right: 20, top: 6, bottom: 8}
                subject = <TitleText> { width: Fill }
                meta = <MutedText> { width: Fill }
                refs_box = <View> {
                    width: Fill, height: Fit
                    refs = <MutedText> { width: Fill, draw_text: { color: (ARCO_PRIMARY) } }
                }
            }
            Body = <View> {
                width: Fill, height: Fit
                padding: {left: 20, right: 20, top: 2, bottom: 2}
                text = <ArcoText> { width: Fill, draw_text: { text_style: { font_size: 10.5 } } }
            }
            Section = <SectionTitle> { padding: {left: 20, right: 20, top: 14, bottom: 4} }
            File = <FileRow> {}
            Note = <Note> {}
            Tail = <View> { width: Fill, height: 24 }
        }
    }

    DiffLine = <View> {
        width: Fill, height: Fit
        padding: {left: 6, right: 10, top: 1, bottom: 1}
        spacing: 4
        show_bg: true
        draw_bg: { color: (ARCO_RAISED) }
        old = <Label> {
            width: 34
            padding: 0
            draw_text: { text_style: <THEME_FONT_CODE> { font_size: 8.0 }, color: (ARCO_MUTED) }
        }
        new = <Label> {
            width: 34
            padding: 0
            draw_text: { text_style: <THEME_FONT_CODE> { font_size: 8.0 }, color: (ARCO_MUTED) }
        }
        text = <Label> {
            width: Fill
            padding: 0
            draw_text: { text_style: <ARCO_FONT_CODE> { font_size: 9.0 }, color: (ARCO_TEXT) }
        }
    }

    pub CommitDiffScreen = {{CommitDiffScreen}} {
        width: Fill, height: Fill
        flow: Down
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 4
            padding: {left: 18, right: 16, top: 2, bottom: 8}
            path = <StrongText> { width: Fill }
            note = <MutedText> { width: Fill }
        }
        lines = <PortalList> {
            width: Fill, height: Fill
            Line = <DiffLine> {}
        }
    }
}

// --- history -------------------------------------------------------------------------------

#[derive(Live, LiveHook, Widget)]
pub struct GitLogScreen {
    #[deref]
    view: View,
    /// The commit each row showed when it was drawn.
    #[rust]
    drawn: HashMap<usize, String>,
    #[rust]
    want_more: bool,
    /// The checkout the list showed, to start another one at its top.
    #[rust]
    shown_for: Option<String>,
}

impl Widget for GitLogScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let uid = self.widget_uid();
        if std::mem::take(&mut self.want_more) {
            cx.widget_action(uid, &scope.path, AppAction::Work(WorkAction::MoreLog));
        }
        let Event::Actions(actions) = event else {
            return;
        };
        let Some(state) = scope.data.get::<AppState>() else {
            return;
        };
        let mut intents = Vec::new();
        if self.button(ids!(commits_tab)).clicked(actions) {
            intents.push(WorkAction::GitTab(GitTab::Commits));
        }
        if self.button(ids!(branches_tab)).clicked(actions) {
            intents.push(WorkAction::GitTab(GitTab::Branches));
        }
        if self.button(ids!(scope)).clicked(actions)
            && let Some(session) = state.session()
        {
            intents.push(WorkAction::LogScope(!session.workbench.git.log.all));
        }
        let list = self.portal_list(ids!(list));
        for (row, _) in super::tapped_rows(&list, actions) {
            if let Some(id) = self.drawn.get(&row) {
                intents.push(WorkAction::OpenCommit(id.clone()));
            }
        }
        for intent in intents {
            cx.widget_action(uid, &scope.path, AppAction::Work(intent));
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
            let Some(session) = state.session() else {
                continue;
            };
            let git = &session.workbench.git;
            let list_ref = widget.as_portal_list();
            if self.shown_for != git.cwd {
                list_ref.set_first_id_and_scroll(0, 0.0);
                self.shown_for = git.cwd.clone();
            }
            let Some(mut list) = list_ref.borrow_mut() else {
                continue;
            };
            let width = cx.turtle().inner_rect().size.x;
            self.drawn.clear();
            match state.work.git_tab {
                GitTab::Commits => {
                    let commits = &git.log.commits;
                    let more = git.log.has_more() && !commits.is_empty();
                    list.set_item_range(cx, 0, commits.len() + usize::from(more) + 1);
                    while let Some(index) = list.next_visible_item(cx) {
                        let row = if let Some(commit) = commits.get(index) {
                            let row = list.item(cx, index, live_id!(Commit));
                            let subject = if commit.subject.trim().is_empty() {
                                tr!("（没有说明）", "(no message)").to_owned()
                            } else {
                                text::one_line(&commit.subject, text::columns(width - 40.0, 11.0))
                            };
                            set_label(cx, &row.label(ids!(subject)), &subject);
                            let meta = format!(
                                "{} · {} · {}",
                                short_id(&commit.id),
                                commit.author_name,
                                super::ago(commit.author_time.saturating_mul(1000))
                            );
                            set_label(
                                cx,
                                &row.label(ids!(meta)),
                                &text::one_line(&meta, text::columns(width - 40.0, 9.0)),
                            );
                            let refs = refs_text(&commit.refs);
                            row.view(ids!(refs_box)).set_visible(cx, !refs.is_empty());
                            set_label(
                                cx,
                                &row.label(ids!(refs)),
                                &text::one_line(&refs, text::columns(width - 40.0, 9.0)),
                            );
                            self.drawn.insert(index, commit.id.clone());
                            row
                        } else if more && index == commits.len() {
                            let row = list.item(cx, index, live_id!(More));
                            set_label(
                                cx,
                                &row.label(ids!(text)),
                                tr!("正在加载更多…", "Loading more…"),
                            );
                            self.want_more = !git.log.loading;
                            row
                        } else {
                            list.item(cx, index, live_id!(Tail))
                        };
                        row.draw_all(cx, &mut Scope::empty());
                    }
                }
                GitTab::Branches => {
                    let result = git.branches.result.as_ref();
                    let branches = result.map_or(&[][..], |result| &result.branches[..]);
                    let current = result.and_then(|result| result.current.as_deref());
                    list.set_item_range(cx, 0, branches.len() + 1);
                    while let Some(index) = list.next_visible_item(cx) {
                        let row = if let Some(branch) = branches.get(index) {
                            let row = list.item(cx, index, live_id!(Branch));
                            set_label(
                                cx,
                                &row.label(ids!(name)),
                                &text::one_line(branch, text::columns(width - 120.0, 11.0)),
                            );
                            let is_current = current == Some(branch.as_str());
                            row.view(ids!(current)).set_visible(cx, is_current);
                            set_label(cx, &row.label(ids!(current.text)), tr!("当前", "Current"));
                            row
                        } else {
                            list.item(cx, index, live_id!(Tail))
                        };
                        row.draw_all(cx, &mut Scope::empty());
                    }
                }
            }
        }
        DrawStep::done()
    }
}

impl GitLogScreen {
    fn fill(&mut self, cx: &mut Cx2d, state: &AppState) {
        let tab = state.work.git_tab;
        for (id, label, chosen) in [
            (
                ids!(commits_tab),
                tr!("提交", "Commits"),
                tab == GitTab::Commits,
            ),
            (
                ids!(branches_tab),
                tr!("分支", "Branches"),
                tab == GitTab::Branches,
            ),
        ] {
            let button = self.button(id);
            style::set_button(cx, &button, label);
            let chosen = if chosen { 1.0 } else { 0.0 };
            button.apply_over(cx, live! { draw_bg: { chosen: (chosen) } });
        }
        let Some(session) = state.session() else {
            return;
        };
        let git = &session.workbench.git;
        let scope = self.button(ids!(scope));
        scope.set_visible(cx, tab == GitTab::Commits);
        style::set_button(
            cx,
            &scope,
            if git.log.all {
                tr!("全部分支", "All branches")
            } else {
                tr!("当前分支", "Current branch")
            },
        );
        let text = match tab {
            GitTab::Commits => {
                let log = &git.log;
                if let Some(error) = &log.error {
                    error.clone()
                } else if log.commits.is_empty() && (log.loading || !log.complete) {
                    tr!("正在读取提交历史…", "Reading the history…").to_owned()
                } else if log.commits.is_empty() {
                    tr!("还没有提交。", "No commits yet.").to_owned()
                } else if log.truncated && !log.has_more() {
                    trf!(
                        "{} 个提交（历史太长，只列出这些）",
                        "{} commits (the history is too long to list in full)",
                        log.commits.len()
                    )
                } else if log.has_more() {
                    trf!("已显示 {} 个提交", "{} commits so far", log.commits.len())
                } else {
                    trf!("{} 个提交", "{} commits", log.commits.len())
                }
            }
            GitTab::Branches => branches_status(&git.branches),
        };
        set_label(cx, &self.label(ids!(status.text)), &text);
    }
}

/// What the branches tab says: read, being read, not read, or failed. Branches read before stay
/// listed while they are read again or cannot be, and the line says so.
fn branches_status(branches: &Branches) -> String {
    match (&branches.error, &branches.result) {
        (Some(error), Some(_)) => trf!(
            "显示的是之前读取的分支：{error}",
            "Showing the branches read before: {error}"
        ),
        (Some(error), None) => error.clone(),
        (None, Some(_)) if branches.loading => tr!(
            "正在更新，显示的是之前读取的分支。",
            "Updating; showing the branches read before."
        )
        .to_owned(),
        (None, Some(result)) if !result.is_repo => tr!(
            "这个文件夹不是 Git 仓库。",
            "This folder is not a Git repository."
        )
        .to_owned(),
        (None, Some(result)) => match &result.current {
            Some(current) => trf!(
                "{} 个本地分支，当前在 {current}",
                "{} local branches; on {current}",
                result.branches.len()
            ),
            None => trf!(
                "{} 个本地分支，当前不在任何分支上",
                "{} local branches; HEAD is detached",
                result.branches.len()
            ),
        },
        (None, None) if branches.loading => {
            tr!("正在读取分支…", "Reading the branches…").to_owned()
        }
        (None, None) => tr!("还没有读取分支。", "The branches have not been read.").to_owned(),
    }
}

/// Ref names as Git prints them beside a commit: the current branch first.
fn refs_text(refs: &[GitRefLabel]) -> String {
    let mut names: Vec<&GitRefLabel> = refs.iter().collect();
    names.sort_by_key(|label| !label.current);
    names
        .iter()
        .map(|label| label.name.as_str())
        .collect::<Vec<_>>()
        .join(" · ")
}

// --- one commit ----------------------------------------------------------------------------

/// One line of the commit page.
#[derive(Debug, Clone, PartialEq)]
enum CommitLine {
    Head,
    Body(String),
    Files(usize),
    File(usize),
    Note(String),
    Tail,
}

fn commit_lines(commit: &GitCommitResult) -> Vec<CommitLine> {
    let mut lines = vec![CommitLine::Head];
    let body = commit
        .message
        .split_once('\n')
        .map_or("", |(_, body)| body)
        .trim();
    if !body.is_empty() {
        lines.extend(text::plain_parts(body).into_iter().map(CommitLine::Body));
    }
    lines.push(CommitLine::Files(commit.files.len()));
    lines.extend((0..commit.files.len()).map(CommitLine::File));
    if commit.files_truncated {
        lines.push(CommitLine::Note(
            tr!(
                "改动的文件太多，只列出了一部分。",
                "Too many files changed; only some are listed."
            )
            .to_owned(),
        ));
    }
    lines.push(CommitLine::Tail);
    lines
}

#[derive(Live, LiveHook, Widget)]
pub struct CommitScreen {
    #[deref]
    view: View,
    /// The file each row showed when it was drawn: its path and its path before a rename.
    #[rust]
    drawn: HashMap<usize, (String, Option<String>)>,
    #[rust]
    shown_for: Option<String>,
}

impl Widget for CommitScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let list = self.portal_list(ids!(list));
        let taps: Vec<_> = super::tapped_rows(&list, actions)
            .into_iter()
            .filter_map(|(row, _)| self.drawn.get(&row).cloned())
            .collect();
        for (path, old_path) in taps {
            cx.widget_action(
                self.widget_uid(),
                &scope.path,
                AppAction::Work(WorkAction::OpenCommitFile { path, old_path }),
            );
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
            let view = &session.workbench.git.commit;
            let list_ref = widget.as_portal_list();
            if self.shown_for.as_deref() != Some(view.id.as_str()) {
                list_ref.set_first_id_and_scroll(0, 0.0);
                self.shown_for = Some(view.id.clone());
            }
            let Some(mut list) = list_ref.borrow_mut() else {
                continue;
            };
            let width = cx.turtle().inner_rect().size.x;
            self.drawn.clear();
            let Some(commit) = view.commit.as_ref() else {
                let text = view
                    .error
                    .clone()
                    .unwrap_or_else(|| tr!("正在读取提交…", "Reading the commit…").to_owned());
                list.set_item_range(cx, 0, 2);
                while let Some(index) = list.next_visible_item(cx) {
                    let row = match index {
                        0 => {
                            let row = list.item(cx, index, live_id!(Note));
                            set_label(cx, &row.label(ids!(text)), &text);
                            row
                        }
                        1 => list.item(cx, index, live_id!(Tail)),
                        _ => continue,
                    };
                    row.draw_all(cx, &mut Scope::empty());
                }
                continue;
            };
            let lines = commit_lines(commit);
            list.set_item_range(cx, 0, lines.len());
            while let Some(index) = list.next_visible_item(cx) {
                let row = match lines.get(index) {
                    Some(CommitLine::Head) => {
                        let row = list.item(cx, index, live_id!(Head));
                        fill_head(cx, &row, commit);
                        row
                    }
                    Some(CommitLine::Body(text)) => {
                        let row = list.item(cx, index, live_id!(Body));
                        set_label(cx, &row.label(ids!(text)), text);
                        row
                    }
                    Some(CommitLine::Files(count)) => {
                        let row = list.item(cx, index, live_id!(Section));
                        set_label(
                            cx,
                            &row.label(ids!(text)),
                            &trf!("改动的文件（{count}）", "Changed files ({count})"),
                        );
                        set_label(cx, &row.label(ids!(count)), "");
                        row
                    }
                    Some(CommitLine::File(position)) => {
                        let Some(file) = commit.files.get(*position) else {
                            continue;
                        };
                        let row = list.item(cx, index, live_id!(File));
                        set_label(
                            cx,
                            &row.label(ids!(status)),
                            super::files::change_label(&file.status),
                        );
                        let path = match &file.old_path {
                            Some(old) if *old != file.path => format!("{old} → {}", file.path),
                            _ => file.path.clone(),
                        };
                        set_label(
                            cx,
                            &row.label(ids!(path)),
                            &super::tail(&path, text::columns(width - 150.0, 10.0)),
                        );
                        let counts = match (file.additions, file.deletions) {
                            (None, None) => String::new(),
                            (added, removed) => {
                                format!("+{} −{}", added.unwrap_or(0), removed.unwrap_or(0))
                            }
                        };
                        set_label(cx, &row.label(ids!(counts)), &counts);
                        self.drawn
                            .insert(index, (file.path.clone(), file.old_path.clone()));
                        row
                    }
                    Some(CommitLine::Note(text)) => {
                        let row = list.item(cx, index, live_id!(Note));
                        set_label(cx, &row.label(ids!(text)), text);
                        row
                    }
                    Some(CommitLine::Tail) => list.item(cx, index, live_id!(Tail)),
                    None => continue,
                };
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}

fn fill_head(cx: &mut Cx2d, row: &WidgetRef, commit: &GitCommitResult) {
    let subject = commit.message.lines().next().unwrap_or_default().trim();
    let subject = if subject.is_empty() {
        tr!("（没有说明）", "(no message)").to_owned()
    } else {
        // A subject is one line; keep its glyphs within one row's share.
        text::plain_parts(subject)
            .into_iter()
            .next()
            .unwrap_or_default()
    };
    set_label(cx, &row.label(ids!(subject)), &subject);
    let author = &commit.author;
    let mut meta = trf!(
        "{} 提交于 {}",
        "{} committed {}",
        author.name,
        super::ago(author.time.saturating_mul(1000))
    );
    if commit.committer.name != author.name {
        meta.push_str(&trf!(
            "，由 {} 合入",
            ", applied by {}",
            commit.committer.name
        ));
    }
    if commit.parents.len() > 1 {
        meta.push_str(&trf!(
            " · 合并 {} 个父提交",
            " · merges {} parents",
            commit.parents.len()
        ));
    }
    set_label(cx, &row.label(ids!(meta)), &meta);
    let refs = refs_text(&commit.refs);
    row.view(ids!(refs_box)).set_visible(cx, !refs.is_empty());
    set_label(cx, &row.label(ids!(refs)), &refs);
}

// --- one file of a commit ------------------------------------------------------------------

/// One drawn row of a diff: a part of a line, with its line numbers on the first part.
#[derive(Debug, Clone, PartialEq)]
struct DiffRow {
    old: String,
    new: String,
    text: String,
    kind: GitReviewRowKind,
}

/// The rows of a diff, long lines cut into parts that each stay within one row's glyphs.
fn diff_rows(rows: &[arco_mobile_core::proto::rpc::GitReviewRow]) -> Vec<DiffRow> {
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let number = |line: Option<u32>| line.map_or_else(String::new, |line| line.to_string());
        for (part, text) in text::plain_parts(&row.text).into_iter().enumerate() {
            out.push(DiffRow {
                old: if part == 0 {
                    number(row.old_line)
                } else {
                    String::new()
                },
                new: if part == 0 {
                    number(row.new_line)
                } else {
                    String::new()
                },
                text,
                kind: row.kind,
            });
        }
    }
    out
}

#[derive(Live, LiveHook, Widget)]
pub struct CommitDiffScreen {
    #[deref]
    view: View,
    /// The rows of the diff on screen, cut once per loaded diff.
    #[rust]
    rows: Vec<DiffRow>,
    #[rust]
    key: Option<(String, usize)>,
}

impl Widget for CommitDiffScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(session) = scope.data.get::<AppState>().and_then(AppState::session) {
            let diff = &session.workbench.git.diff;
            set_label(cx, &self.label(ids!(path)), &diff.path);
            let note = match (&diff.error, &diff.diff) {
                (Some(error), _) => error.clone(),
                (None, None) => tr!("正在读取改动…", "Reading the changes…").to_owned(),
                (None, Some(result)) if result.binary => {
                    tr!("二进制文件，没有文本差异。", "Binary file; no text diff.").to_owned()
                }
                (None, Some(result)) if result.truncated && result.rows.is_empty() => {
                    tr!("文件太大，无法比较。", "The file is too large to compare.").to_owned()
                }
                (None, Some(result)) if result.truncated => tr!(
                    "改动太长，只显示前一部分。",
                    "Long change; showing the first part."
                )
                .to_owned(),
                (None, Some(result)) => match &result.old_path {
                    Some(old) if *old != result.path => {
                        trf!("从 {old} 重命名而来。", "Renamed from {old}.")
                    }
                    _ => String::new(),
                },
            };
            set_label(cx, &self.label(ids!(note)), &note);
            // The commit, the file and its size name the diff on screen.
            let commit = session
                .workbench
                .git
                .commit
                .commit
                .as_ref()
                .map_or("", |commit| commit.id.as_str());
            let key = diff
                .diff
                .as_ref()
                .map(|result| (format!("{commit}:{}", diff.path), result.rows.len()));
            if key != self.key {
                self.rows = diff
                    .diff
                    .as_ref()
                    .map_or_else(Vec::new, |result| diff_rows(&result.rows));
                self.key = key;
                self.portal_list(ids!(lines))
                    .set_first_id_and_scroll(0, 0.0);
            }
        }
        let list_uid = self.portal_list(ids!(lines)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let list = widget.as_portal_list();
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            list.set_item_range(cx, 0, self.rows.len());
            while let Some(index) = list.next_visible_item(cx) {
                let Some(row) = self.rows.get(index) else {
                    continue;
                };
                let item = list.item(cx, index, live_id!(Line));
                let color = match row.kind {
                    GitReviewRowKind::Added => rgb(0xDCFAE6),
                    GitReviewRowKind::Removed => rgb(0xFFE8E8),
                    GitReviewRowKind::Hunk => rgb(0xEDF2FF),
                    GitReviewRowKind::Meta => rgb(0xF4F4F5),
                    GitReviewRowKind::Context => rgb(0xFFFFFF),
                };
                item.apply_over(cx, live! { draw_bg: { color: (color) } });
                item.label(ids!(old)).set_text(cx, &row.old);
                item.label(ids!(new)).set_text(cx, &row.new);
                item.label(ids!(text)).set_text(cx, &row.text);
                item.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arco_mobile_core::proto::rpc::{GitFileChange, GitRefKind, GitReviewRow};

    #[test]
    fn a_commit_page_lists_its_message_and_files() {
        let commit = GitCommitResult {
            id: "abc".into(),
            message: "Subject line\n\nBody paragraph.\n".into(),
            files: vec![GitFileChange {
                path: "a.rs".into(),
                status: "modified".into(),
                additions: Some(1),
                deletions: Some(2),
                old_path: None,
            }],
            files_truncated: true,
            ..Default::default()
        };
        let lines = commit_lines(&commit);
        assert_eq!(lines[0], CommitLine::Head);
        assert_eq!(lines[1], CommitLine::Body("Body paragraph.".into()));
        assert_eq!(lines[2], CommitLine::Files(1));
        assert_eq!(lines[3], CommitLine::File(0));
        assert!(matches!(lines[4], CommitLine::Note(_)));
        assert_eq!(lines[5], CommitLine::Tail);
        let subject_only = GitCommitResult {
            message: "Only a subject".into(),
            ..Default::default()
        };
        assert_eq!(
            commit_lines(&subject_only),
            [CommitLine::Head, CommitLine::Files(0), CommitLine::Tail]
        );
    }

    #[test]
    fn long_diff_lines_are_cut_and_keep_their_numbers_on_the_first_part() {
        let long: String = (0..600)
            .map(|index| char::from_u32(0x4E00 + index).unwrap())
            .collect();
        let rows = diff_rows(&[
            GitReviewRow {
                kind: GitReviewRowKind::Hunk,
                text: "@@ -1 +1 @@".into(),
                old_line: None,
                new_line: None,
            },
            GitReviewRow {
                kind: GitReviewRowKind::Added,
                text: long.clone(),
                old_line: None,
                new_line: Some(1),
            },
        ]);
        assert!(rows.len() > 3, "{} rows", rows.len());
        assert_eq!(rows[1].new, "1");
        assert!(
            rows[2..]
                .iter()
                .all(|row| row.new.is_empty() && row.kind == GitReviewRowKind::Added)
        );
        let joined: String = rows[1..].iter().map(|row| row.text.as_str()).collect();
        assert_eq!(joined, long);
    }

    #[test]
    fn the_current_branch_leads_the_refs() {
        let label = |name: &str, current| GitRefLabel {
            name: name.into(),
            kind: GitRefKind::Branch,
            current,
        };
        assert_eq!(
            refs_text(&[label("origin/main", false), label("main", true)]),
            "main · origin/main"
        );
        assert_eq!(refs_text(&[]), "");
    }

    #[test]
    fn the_branch_line_tells_unread_reading_failed_and_earlier_branches_apart() {
        let offline = arco_mobile_core::session::Refusal::Offline.to_string();
        let mut branches = Branches::default();
        assert_eq!(branches_status(&branches), "还没有读取分支。");
        branches.loading = true;
        assert_eq!(branches_status(&branches), "正在读取分支…");
        // Opened offline: no endless reading.
        branches.loading = false;
        branches.error = Some(offline.clone());
        assert_eq!(branches_status(&branches), offline);
        branches.error = None;
        branches.result = Some(arco_mobile_core::proto::rpc::GitBranchesResult {
            is_repo: true,
            current: Some("main".into()),
            branches: vec!["main".into(), "dev".into()],
        });
        assert_eq!(branches_status(&branches), "2 个本地分支，当前在 main");
        // Read again: the earlier list stays, and the line says it is the earlier one.
        branches.loading = true;
        assert_eq!(
            branches_status(&branches),
            "正在更新，显示的是之前读取的分支。"
        );
        branches.loading = false;
        branches.error = Some(offline.clone());
        assert_eq!(
            branches_status(&branches),
            format!("显示的是之前读取的分支：{offline}")
        );
    }
}
