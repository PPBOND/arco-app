//! Read-only workspace browsing: Git changes, folders, file previews and single-file diffs. The
//! same list picks a host file to attach to a draft.

use arco_mobile_core::{
    proto::rpc::FilePreviewContent,
    tr, trf,
    workbench::{BLAME_LINES, Blame, short_id},
};
use makepad_widgets::*;

use crate::{
    images::Cache as ImageCache,
    state::{AppAction, AppState, ImageKey},
    style,
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    EntryRow = <ListRow> {
        flow: Right, spacing: 10
        align: {y: 0.5}
        margin: {left: 14, right: 14, top: 3, bottom: 3}
        padding: {left: 14, right: 14, top: 11, bottom: 11}
        icon = <Icon> {
            icon_walk: { width: 20, height: 20 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/file.svg"), color: (ARCO_FAINT) }
        }
        name = <ArcoText> { width: Fill, flow: Right }
        tag = <SmallText> { draw_text: { color: (ARCO_ACCENT) } }
    }

    pub FilesScreen = {{FilesScreen}} {
        width: Fill, height: Fill
        flow: Down
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 6
            padding: {left: 18, right: 16, top: 4, bottom: 6}
            mode_box = <View> {
                visible: false
                width: Fill, height: Fit
                mode = <ArcoText> {width: Fill, draw_text: {color: (ARCO_PRIMARY), text_style: {font_size: 10.0}}}
            }
            git_box = <View> {
                visible: false
                width: Fill, height: Fit
                spacing: 8, align: {y: 0.5}
                git = <MutedText> { width: Fill }
                history = <ChipButton> {
                    visible: false
                    draw_icon: { svg_file: dep("crate://self/resources/icons/branch.svg") }
                }
            }
            location = <View> {
                width: Fill, height: Fit
                spacing: 8, align: {y: 0.5}
                up = <ChipButton> {
                    draw_icon: { svg_file: dep("crate://self/resources/icons/back.svg") }
                }
                path = <StrongText> { width: Fill, flow: Right }
            }
            error_box = <View> {
                visible: false
                width: Fill, height: Fit
                error = <ErrorText> {width: Fill}
            }
        }
        list = <PortalList> {
            width: Fill, height: Fill
            Section = <SectionTitle> {}
            Change = <EntryRow> {}
            Folder = <EntryRow> {
                icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg"), color: (ARCO_MUTED) } }
            }
            File = <EntryRow> {}
        }
    }

    LineRow = <View> {
        width: Fill, height: Fit
        padding: {left: 10, right: 10, top: 1, bottom: 1}
        show_bg: true
        draw_bg: { color: (ARCO_SURFACE) }
        // Which commit last changed the line, on the first line of each run.
        who_box = <View> {
            visible: false
            width: 86, height: Fit
            padding: {right: 6}
            who = <Label> {
                width: Fill
                padding: 0
                flow: Right, draw_text: { text_style: <ConversationBody> { font_size: 8.0 }, color: (ARCO_PRIMARY) }
            }
        }
        number = <Label> {
            width: 40
            padding: 0
            draw_text: { text_style: <THEME_FONT_CODE> { font_size: 8.5 }, color: (ARCO_MUTED) }
        }
        text = <Label> {
            width: Fill
            padding: 0
            draw_text: { text_style: <ARCO_FONT_CODE> { font_size: 9.0 }, color: (ARCO_TEXT) }
        }
    }

    pub PreviewScreen = {{PreviewScreen}} {
        width: Fill, height: Fill
        flow: Down
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 4
            padding: {left: 18, right: 16, top: 2, bottom: 8}
            <View> {
                width: Fill, height: Fit
                spacing: 8, align: {y: 0.5}
                path = <StrongText> { width: Fill }
                blame = <ChipButton> { visible: false }
            }
            note = <MutedText> { width: Fill }
        }
        // An image file: the picture as wide as the screen, scrolling when it is tall; a tap
        // opens it full screen.
        picture_box = <ScrollYView> {
            visible: false
            width: Fill, height: Fill
            flow: Down
            padding: {left: 16, right: 16, top: 6, bottom: 16}
            cursor: Hand
            picture = <RoundImage> { width: Fill, height: 100, fit: Horizontal, draw_bg: { radius: 4.0 } }
        }
        text_box = <View> {
            width: Fill, height: Fill
            lines = <PortalList> {
                width: Fill, height: Fill
                Line = <LineRow> {}
            }
        }
    }
}

/// One row of the file browser.
enum Row<'a> {
    Section(String),
    Change { path: &'a str, status: &'a str },
    Folder { name: &'a str, path: &'a str },
    File { name: &'a str, path: &'a str },
}

fn rows(state: &AppState) -> Vec<Row<'_>> {
    let Some(files) = state.session().map(|session| &session.files) else {
        return Vec::new();
    };
    let mut rows = Vec::new();
    if files.dir.is_empty()
        && let Some(status) = files
            .status
            .as_ref()
            .filter(|status| !status.files.is_empty())
    {
        rows.push(Row::Section(trf!(
            "改动（{}）",
            "Changes ({})",
            status.files.len()
        )));
        rows.extend(status.files.iter().map(|change| Row::Change {
            path: &change.path,
            status: &change.status,
        }));
        rows.push(Row::Section(tr!("文件", "Files").to_owned()));
    }
    rows.extend(files.entries.iter().map(|entry| {
        if entry.is_dir {
            Row::Folder {
                name: &entry.name,
                path: &entry.path,
            }
        } else {
            Row::File {
                name: &entry.name,
                path: &entry.path,
            }
        }
    }));
    rows
}

#[derive(Live, LiveHook, Widget)]
pub struct FilesScreen {
    #[deref]
    view: View,
}

impl Widget for FilesScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let Some(state) = scope.data.get::<AppState>() else {
            return;
        };
        let mut intents = Vec::new();
        if self.button(ids!(history)).clicked(actions)
            && let Some(cwd) = state.session().and_then(|session| session.files.cwd.clone())
        {
            intents.push(AppAction::Work(WorkAction::OpenGit(cwd)));
        }
        if self.button(ids!(up)).clicked(actions)
            && let Some(files) = state.session().map(|session| &session.files)
        {
            let parent = files.dir.rsplit_once('/').map_or("", |(parent, _)| parent);
            intents.push(AppAction::Browse(parent.to_owned()));
        }
        let list = self.portal_list(ids!(list));
        let rows = rows(state);
        let attaching = state.attach_to.is_some();
        for (index, _) in super::tapped_rows(&list, actions) {
            match rows.get(index) {
                Some(Row::Change { path, status }) => intents.push(if attaching {
                    AppAction::PickFile((*path).to_owned())
                } else if is_picture(path) && *status != "deleted" {
                    // A picture's diff only says "binary"; show the picture instead.
                    AppAction::PreviewFile((*path).to_owned())
                } else {
                    AppAction::PreviewDiff((*path).to_owned())
                }),
                Some(Row::Folder { path, .. }) => {
                    intents.push(AppAction::Browse((*path).to_owned()))
                }
                Some(Row::File { path, .. }) => intents.push(if attaching {
                    AppAction::PickFile((*path).to_owned())
                } else {
                    AppAction::PreviewFile((*path).to_owned())
                }),
                Some(Row::Section(_)) | None => {}
            }
        }
        for intent in intents {
            cx.widget_action(self.widget_uid(), &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(state) = scope.data.get::<AppState>()
            && let Some(files) = state.session().map(|session| &session.files)
        {
            let mode = if state.attach_to.is_some() {
                tr!(
                    "点一个文件附加到消息里。智能体会在电脑上读取它。",
                    "Tap a file to attach it. The agent reads it on the host."
                )
            } else {
                ""
            };
            self.view(ids!(mode_box)).set_visible(cx, !mode.is_empty());
            style::set_label(cx, &self.label(ids!(mode)), mode);
            let git = match &files.status {
                Some(status) if status.is_repo => trf!(
                    "分支 {} · {}",
                    "Branch {} · {}",
                    status
                        .branch
                        .as_deref()
                        .unwrap_or(tr!("（游离）", "(detached)")),
                    if status.dirty {
                        tr!("有未提交的改动", "uncommitted changes")
                    } else {
                        tr!("没有改动", "clean")
                    }
                ),
                Some(_) => tr!("不是 Git 仓库", "Not a Git repository").to_owned(),
                None => String::new(),
            };
            self.view(ids!(git_box)).set_visible(cx, !git.is_empty());
            style::set_label(cx, &self.label(ids!(git)), &git);
            let history = self.button(ids!(history));
            let repo = files.status.as_ref().is_some_and(|status| status.is_repo);
            history.set_visible(cx, repo && state.attach_to.is_none());
            style::set_button(cx, &history, tr!("历史", "History"));
            let path = if files.dir.is_empty() {
                "/"
            } else {
                files.dir.as_str()
            };
            self.label(ids!(path)).set_text(cx, path);
            let up = self.button(ids!(up));
            up.set_visible(cx, !files.dir.is_empty());
            style::set_button(cx, &up, tr!("上一级", "Up"));
            let error = match (&files.error, files.loading) {
                (Some(error), _) => error.clone(),
                (None, true) => tr!("正在加载…", "Loading…").to_owned(),
                (None, false) => String::new(),
            };
            self.view(ids!(error_box)).set_visible(cx, !error.is_empty());
            style::set_label(cx, &self.label(ids!(error)), &error);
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
            list.set_item_range(cx, 0, rows.len());
            while let Some(index) = list.next_visible_item(cx) {
                let Some(row) = rows.get(index) else {
                    continue;
                };
                let item = match row {
                    Row::Section(text) => {
                        let item = list.item(cx, index, live_id!(Section));
                        item.label(ids!(text)).set_text(cx, text);
                        item.label(ids!(count)).set_text(cx, "");
                        item
                    }
                    Row::Change { path, status } => {
                        let item = list.item(cx, index, live_id!(Change));
                        item.label(ids!(name)).set_text(cx, path);
                        item.label(ids!(tag)).set_text(cx, change_label(status));
                        item
                    }
                    Row::Folder { name, .. } => {
                        let item = list.item(cx, index, live_id!(Folder));
                        item.label(ids!(name)).set_text(cx, name);
                        item.label(ids!(tag)).set_text(cx, "");
                        item
                    }
                    Row::File { name, .. } => {
                        let item = list.item(cx, index, live_id!(File));
                        item.label(ids!(name)).set_text(cx, name);
                        item.label(ids!(tag)).set_text(cx, "");
                        item
                    }
                };
                item.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}

/// A raster picture the host previews as an image.
fn is_picture(path: &str) -> bool {
    let path = path.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"]
        .iter()
        .any(|extension| path.ends_with(extension))
}

/// A Git change status as the host reports it, in the interface language when it is a known one.
pub(crate) fn change_label(status: &str) -> &str {
    match status {
        "modified" => tr!("已修改", "modified"),
        "added" => tr!("新增", "added"),
        "deleted" => tr!("已删除", "deleted"),
        "renamed" => tr!("已重命名", "renamed"),
        "copied" => tr!("已复制", "copied"),
        "untracked" => tr!("未跟踪", "untracked"),
        "replaced" => tr!("已替换", "replaced"),
        "conflicted" | "unmerged" => tr!("有冲突", "conflicted"),
        "typechange" => tr!("类型改变", "type changed"),
        other => other,
    }
}

/// What the preview shows, split into lines once per loaded preview.
#[derive(Default)]
struct Lines {
    key: Option<(String, usize, bool)>,
    text: String,
    ranges: Vec<std::ops::Range<usize>>,
    diff: bool,
}

#[derive(Live, LiveHook, Widget)]
pub struct PreviewScreen {
    #[deref]
    view: View,
    #[rust]
    lines: Lines,
    /// The picture of an image file, decoded once per preview.
    #[rust]
    pictures: ImageCache,
    #[rust]
    picture_key: Option<String>,
}

impl Widget for PreviewScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.view.handle_event(cx, event, scope);
        if let Event::Signal = event
            && self.pictures.poll(cx)
        {
            self.redraw(cx);
        }
        if let Event::Actions(actions) = event
            && self.button(ids!(blame)).clicked(actions)
        {
            cx.widget_action(
                self.widget_uid(),
                &scope.path,
                AppAction::Work(WorkAction::ToggleBlame),
            );
        }
        if let Event::Actions(actions) = event
            && self
                .view(ids!(picture_box))
                .finger_up(actions)
                .is_some_and(|up| up.was_tap())
        {
            cx.widget_action(
                self.widget_uid(),
                &scope.path,
                AppAction::ViewImage(ImageKey::Preview),
            );
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        if let Some(state) = scope.data.get::<AppState>() {
            self.load(cx, state);
        }
        let list_uid = self.portal_list(ids!(lines)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            let blame = scope
                .data
                .get::<AppState>()
                .filter(|state| state.work.blame && !self.lines.diff)
                .and_then(AppState::session)
                .map(|session| &session.workbench.git.blame);
            let list = widget.as_portal_list();
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            list.set_item_range(cx, 0, self.lines.ranges.len());
            while let Some(index) = list.next_visible_item(cx) {
                let Some(range) = self.lines.ranges.get(index) else {
                    continue;
                };
                let text = &self.lines.text[range.clone()];
                let row = list.item(cx, index, live_id!(Line));
                let (number, color) = if self.lines.diff {
                    let color = match text.as_bytes().first() {
                        Some(b'+') if !text.starts_with("+++") => crate::style::rgb(0xDCFAE6),
                        Some(b'-') if !text.starts_with("---") => crate::style::rgb(0xFFE8E8),
                        Some(b'@') => crate::style::rgb(0xEDF2FF),
                        _ => crate::style::rgb(0xFFFFFF),
                    };
                    (String::new(), color)
                } else {
                    ((index + 1).to_string(), crate::style::rgb(0xFFFFFF))
                };
                row.apply_over(cx, live! { draw_bg: { color: (color) } });
                row.label(ids!(number)).set_text(cx, &number);
                row.label(ids!(text)).set_text(cx, text);
                row.view(ids!(who_box)).set_visible(cx, blame.is_some());
                if let Some(blame) = blame {
                    style::set_label(cx, &row.label(ids!(who)), &blame_text(blame, index));
                }
                row.draw_all(cx, &mut Scope::empty());
            }
        }
        DrawStep::done()
    }
}

impl PreviewScreen {
    fn load(&mut self, cx: &mut Cx2d, state: &AppState) {
        let Some(preview) = state
            .session()
            .and_then(|session| session.files.preview.as_ref())
        else {
            return;
        };
        self.label(ids!(path)).set_text(cx, &preview.path);
        let (note, text, diff) = if preview.loading {
            (
                tr!("正在加载…", "Loading…").to_owned(),
                String::new(),
                false,
            )
        } else if let Some(error) = &preview.error {
            (error.clone(), String::new(), false)
        } else if let Some(diff) = &preview.diff {
            let note = match (diff.binary, diff.truncated) {
                (true, _) => tr!("二进制文件，没有文本差异。", "Binary file; no text diff."),
                (false, true) => tr!(
                    "未提交的改动（已截断）。",
                    "Uncommitted changes (shortened)."
                ),
                (false, false) => tr!("未提交的改动。", "Uncommitted changes."),
            }
            .to_owned();
            let text = diff
                .diff
                .clone()
                .or_else(|| diff.new_text.clone())
                .unwrap_or_default();
            (note, text, true)
        } else if let Some(file) = &preview.file {
            match &file.content {
                FilePreviewContent::Text {
                    text, truncated, ..
                } => {
                    let note = if *truncated {
                        trf!(
                            "{} 字节，只显示前一部分。",
                            "{} bytes, showing the first part.",
                            file.size_bytes
                        )
                    } else {
                        trf!("{} 字节", "{} bytes", file.size_bytes)
                    };
                    (note, text.clone(), false)
                }
                FilePreviewContent::Image { mime_type, .. } => (
                    trf!(
                        "{mime_type} 图片，{} 字节。点按图片可全屏查看。",
                        "{mime_type} image, {} bytes. Tap it to see it full screen.",
                        file.size_bytes
                    ),
                    String::new(),
                    false,
                ),
                FilePreviewContent::Unsupported { reason } => {
                    (reason.clone(), String::new(), false)
                }
            }
        } else {
            (String::new(), String::new(), false)
        };
        let note = self.fill_blame(cx, state, note);
        self.label(ids!(note)).set_text(cx, &note);
        let picture = state
            .session()
            .and_then(crate::screens::viewer::preview_image);
        // The key names the computer, the project, the file and its content, so a picture of
        // another file or another computer never shows in its place.
        let host = state
            .active
            .as_ref()
            .map_or("", |active| active.record.id.as_str());
        let cwd = state
            .session()
            .and_then(|session| session.files.cwd.as_deref())
            .unwrap_or_default();
        let key = picture.map(|image| {
            crate::images::content_key(
                &format!("preview/{host}/{cwd}/{}", preview.path),
                image.data,
            )
        });
        let decoded = match (&key, picture) {
            (Some(key), Some(image)) => {
                // Only the picture on screen stays decoded: a full-size texture is large.
                if self.picture_key.as_ref() != Some(key) {
                    self.pictures.clear();
                    self.picture_key = Some(key.clone());
                }
                self.pictures
                    .get(key, crate::images::FULL_SIDE, || Some(image.data))
            }
            _ => None,
        };
        let decoding = key.as_ref().is_some_and(|key| self.pictures.pending(key));
        self.view(ids!(picture_box))
            .set_visible(cx, decoded.is_some());
        self.view(ids!(text_box)).set_visible(cx, decoded.is_none());
        if let Some(decoded) = decoded {
            self.view
                .image(ids!(picture))
                .set_texture(cx, Some(decoded.texture));
        } else if decoding {
            self.label(ids!(note))
                .set_text(cx, tr!("正在显示图片…", "Opening the picture…"));
        } else if picture.is_some() && !preview.loading {
            self.label(ids!(note)).set_text(
                cx,
                tr!(
                    "这种图片格式无法在手机上显示。",
                    "This picture format cannot be shown on the phone."
                ),
            );
        }
        let key = (preview.path.clone(), text.len(), diff);
        if self.lines.key.as_ref() != Some(&key) {
            let mut ranges = Vec::new();
            let mut start = 0;
            for (offset, byte) in text.bytes().enumerate() {
                if byte == b'\n' {
                    let end = if offset > start && text.as_bytes()[offset - 1] == b'\r' {
                        offset - 1
                    } else {
                        offset
                    };
                    ranges.push(start..end);
                    start = offset + 1;
                }
            }
            if start < text.len() {
                ranges.push(start..text.len());
            }
            self.lines = Lines {
                key: Some(key),
                text,
                ranges,
                diff,
            };
            self.portal_list(ids!(lines))
                .set_first_id_and_scroll(0, 0.0);
        }
    }
}

impl PreviewScreen {
    /// Shows the blame button for text files of a repository, and adds what the note should say
    /// about the commits shown beside the lines.
    fn fill_blame(&mut self, cx: &mut Cx2d, state: &AppState, note: String) -> String {
        let session = state.session();
        let preview = session.and_then(|session| session.files.preview.as_ref());
        let file = preview.and_then(|preview| preview.file.as_ref());
        let text_file =
            file.is_some_and(|file| matches!(file.content, FilePreviewContent::Text { .. }));
        let repo = session
            .and_then(|session| session.files.status.as_ref())
            .is_some_and(|status| status.is_repo);
        let button = self.button(ids!(blame));
        button.set_visible(cx, text_file && repo);
        style::set_button(
            cx,
            &button,
            if state.work.blame {
                tr!("隐藏提交", "Hide commits")
            } else {
                tr!("逐行提交", "Blame")
            },
        );
        let Some(blame) = session
            .map(|session| &session.workbench.git.blame)
            .filter(|_| state.work.blame && text_file)
        else {
            return note;
        };
        let extra = if let Some(error) = &blame.error {
            error.clone()
        } else if blame.loading {
            tr!("正在读取每一行的提交…", "Reading the commit of each line…").to_owned()
        } else if let Some(result) = &blame.blame {
            let shown = file
                .and_then(|file| file.review.as_ref())
                .map(|review| review.snapshot.as_str());
            if result.file_snapshot.is_some() && shown.is_some() && result.file_snapshot.as_deref() != shown {
                tr!(
                    "文件在读取后有变化，提交信息可能对不上。请返回后重新打开。",
                    "The file changed since it was read; the commits may not match. Go back and open it again."
                )
                .to_owned()
            } else if result.line_count > BLAME_LINES {
                trf!(
                    "只标出前 {BLAME_LINES} 行的提交。",
                    "Commits are shown for the first {BLAME_LINES} lines."
                )
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        match (note.is_empty(), extra.is_empty()) {
            (_, true) => note,
            (true, false) => extra,
            (false, false) => format!("{note} {extra}"),
        }
    }
}

/// Columns of the blame beside a line: the short ID and the start of the author's name.
const BLAME_COLUMNS: usize = 15;

/// The commit that last changed line `index` (0-based), on the first line of its run.
fn blame_text(blame: &Blame, index: usize) -> String {
    match blame.line(index as u32 + 1) {
        Some((Some(commit), true)) => crate::text::one_line(
            &format!("{} {}", short_id(&commit.id), commit.author_name),
            BLAME_COLUMNS,
        ),
        Some((None, true)) => tr!("未提交", "Not committed").to_owned(),
        _ => String::new(),
    }
}
