//! Read-only workspace browsing: Git changes, folders, file previews and single-file diffs. The
//! same list picks a host file to attach to a draft.

use arco_mobile_core::{
    media,
    proto::rpc::FilePreviewContent,
    session::Session,
    tr, trf,
    workbench::{BLAME_LINES, Blame, short_id},
};
use makepad_widgets::*;

use crate::{
    images::Cache as ImageCache,
    services,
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

    pub FilesScreen = {{FilesScreen}} {
        width: Fill, height: Fill
        flow: Down
        show_bg: true
        draw_bg: { color: (ARCO_DESK) }
        // The folder on screen with the branch under it, and beside it the way up and the
        // project's history.
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 6
            padding: {left: 20, right: 16, top: 4, bottom: 11}
            <View> {
                width: Fill, height: Fit
                spacing: 8
                align: {y: 0.5}
                <View> {
                    width: Fill, height: Fit
                    flow: Down, spacing: 2
                    path = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_TITLE) } } }
                    git_box = <View> {
                        visible: false
                        width: Fill, height: Fit
                        git = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: { font_size: (ARCO_SIZE_FACTS) } } }
                    }
                }
                up = <MiniButton> {
                    visible: false
                    draw_icon: { svg_file: dep("crate://self/resources/icons/chevron_up.svg") }
                }
                history = <MiniButton> {
                    visible: false
                    draw_icon: { svg_file: dep("crate://self/resources/icons/clock.svg") }
                }
            }
            mode_box = <View> {
                visible: false
                width: Fill, height: Fit
                mode = <MutedText> { width: Fill, draw_text: { color: (ARCO_PRIMARY) } }
            }
            error_box = <View> {
                visible: false
                width: Fill, height: Fit
                error = <MutedText> { width: Fill }
            }
        }
        list = <PortalList> {
            width: Fill, height: Fill
            scroll_bar: { bar_size: 0.0 }
            Section = <SectionTitle> {}
            Change = <EntryRow> {}
            Folder = <FolderEntryRow> {}
            File = <EntryRow> {}
            Picture = <EntryRow> { icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/image.svg") } } }
            Tail = <View> { width: Fill, height: 28 }
        }
    }

    LineRow = <View> {
        width: Fill, height: Fit
        padding: {left: 10, right: 10, top: 1, bottom: 1}
        show_bg: true
        draw_bg: { color: (ARCO_BG) }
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
            draw_text: { text_style: <ARCO_FONT_CODE> { font_size: 8.25 }, color: (ARCO_FAINT) }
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
            spacing: 10
            align: {y: 0.5}
            padding: {left: 20, right: 16, top: 2, bottom: 10}
            <View> {
                width: Fill, height: Fit
                flow: Down, spacing: 2
                path_box = <View> {
                    width: Fill, height: Fit
                    path = <ArcoText> { width: Fill, draw_text: { text_style: { font_size: (ARCO_SIZE_SUB) } } }
                }
                note = <MutedText> { width: Fill }
            }
            blame = <MiniButton> { visible: false }
            download = <MiniButton> { visible: false }
        }
        <Hairline> {}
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
            padding: {top: 5}
            lines = <PortalList> {
                width: Fill, height: Fill
                scroll_bar: { bar_size: 0.0 }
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
        let cwd = state
            .session()
            .and_then(|session| session.files.cwd.clone());
        for (index, _) in super::tapped_rows(&list, actions) {
            match rows.get(index) {
                Some(Row::File { path, .. } | Row::Change { path, .. })
                    if !attaching
                        && services::offered().exchange
                        && services::is_video(path)
                        && !matches!(
                            rows.get(index),
                            Some(Row::Change {
                                status: "deleted",
                                ..
                            })
                        ) =>
                {
                    if let Some(cwd) = &cwd {
                        intents.push(AppAction::Work(WorkAction::FileMenu {
                            cwd: cwd.clone(),
                            path: (*path).to_owned(),
                        }));
                    }
                }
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
        for (index, _) in super::menu::held_rows(&list, actions) {
            let path = match rows.get(index) {
                Some(Row::Change { path, status }) if *status != "deleted" => path,
                Some(Row::File { path, .. }) => path,
                _ => continue,
            };
            if let Some(cwd) = cwd.clone().filter(|_| services::offered().exchange) {
                intents.push(AppAction::Work(WorkAction::FileMenu {
                    cwd,
                    path: (*path).to_owned(),
                }));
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
                Some(status) if status.is_repo => format!(
                    "{} · {}",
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
            // The project's name stands for its root.
            let path = if files.dir.is_empty() {
                crate::app::project_name(files.cwd.as_deref().unwrap_or_default())
            } else {
                files.dir.as_str()
            };
            style::set_label(cx, &self.label(ids!(path)), path);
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
            super::keep_in_range(&list, rows.len() + 1);
            let Some(mut list) = list.borrow_mut() else {
                continue;
            };
            list.set_item_range(cx, 0, rows.len() + 1);
            while let Some(index) = list.next_visible_item(cx) {
                let Some(row) = rows.get(index) else {
                    list.item(cx, index, live_id!(Tail))
                        .draw_all(cx, &mut Scope::empty());
                    continue;
                };
                let item = match row {
                    Row::Section(text) => {
                        let item = list.item(cx, index, live_id!(Section));
                        style::set_label(cx, &item.label(ids!(text)), text);
                        item
                    }
                    Row::Change { path, status } => {
                        let item = list.item(cx, index, live_id!(Change));
                        fill_change(cx, &item, path, status);
                        item
                    }
                    Row::Folder { name, .. } => {
                        let item = list.item(cx, index, live_id!(Folder));
                        style::fill_entry(cx, &item, name, "");
                        item
                    }
                    Row::File { name, .. } => {
                        let template = if is_picture(name) {
                            live_id!(Picture)
                        } else {
                            live_id!(File)
                        };
                        let item = list.item(cx, index, template);
                        style::fill_entry(cx, &item, name, "");
                        item
                    }
                };
                if !matches!(row, Row::Section(_)) {
                    let (first, last) =
                        super::run_ends(&rows, index, |row| !matches!(row, Row::Section(_)));
                    style::place_in_group(cx, &item, first, last);
                }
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

/// The text of the file at `path`, when the preview shows it.
pub(crate) fn shown_text<'a>(session: &'a Session, path: &str) -> Option<&'a str> {
    let preview = session.files.preview.as_ref()?;
    match &preview.file.as_ref()?.content {
        FilePreviewContent::Text { text, .. } if preview.path == path && !text.is_empty() => {
            Some(text.as_str())
        }
        _ => None,
    }
}

/// A changed file: its name over its folder, and what happened to it in that change's color.
pub(crate) fn fill_change(cx: &mut Cx, row: &WidgetRef, path: &str, status: &str) {
    let (place, name) = path.rsplit_once('/').unwrap_or(("", path));
    style::fill_entry(cx, row, name, place);
    let tag = row.label(ids!(tag));
    style::set_label(cx, &tag, change_label(status));
    let ink = style::rgb(change_tone(status));
    tag.apply_over(cx, live! { draw_text: { color: (ink) } });
}

fn change_tone(status: &str) -> u32 {
    match status {
        "added" | "copied" | "untracked" => style::GREEN_INK,
        "deleted" => style::RED_INK,
        "conflicted" | "unmerged" => style::PURPLE,
        _ => style::ORANGE_INK,
    }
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
            && self.button(ids!(download)).clicked(actions)
            && let Some(files) = scope
                .data
                .get::<AppState>()
                .and_then(AppState::session)
                .map(|s| &s.files)
            && let (Some(cwd), Some(preview)) = (&files.cwd, &files.preview)
        {
            cx.widget_action(
                self.widget_uid(),
                &scope.path,
                AppAction::TakeFile {
                    cwd: cwd.clone(),
                    path: preview.path.clone(),
                    how: services::Take::Save,
                },
            );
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
                        Some(b'+') if !text.starts_with("+++") => style::rgb(style::GREEN_SOFT),
                        Some(b'-') if !text.starts_with("---") => style::rgb(style::RED_SOFT),
                        Some(b'@') => style::rgb(style::BLUE_SOFT),
                        _ => style::rgb(style::BG),
                    };
                    (String::new(), color)
                } else {
                    ((index + 1).to_string(), style::rgb(style::BG))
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
        // The title has the name already.
        let download = self.button(ids!(download));
        download.set_visible(cx, services::offered().exchange && preview.diff.is_none());
        style::set_button(cx, &download, tr!("下载", "Download"));
        let nested = preview.path.contains(['/', '\\']);
        self.view(ids!(path_box)).set_visible(cx, nested);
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
                            "{}，只显示前一部分。",
                            "{}, showing the first part.",
                            crate::text::file_size(file.size_bytes)
                        )
                    } else {
                        crate::text::file_size(file.size_bytes)
                    };
                    (note, text.clone(), false)
                }
                FilePreviewContent::Image { mime_type, .. } => {
                    // The host may send a smaller copy of another type.
                    let mime_type = media::image_mime(&preview.path).unwrap_or(mime_type);
                    let note = trf!(
                        "{mime_type} 图片，{}。点按图片可全屏查看。",
                        "{mime_type} image, {}. Tap it to see it full screen.",
                        crate::text::file_size(file.size_bytes)
                    );
                    (note, String::new(), false)
                }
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
