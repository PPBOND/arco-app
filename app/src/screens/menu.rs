//! What opens over any screen: the long-press menu of a conversation or a project, as a bottom
//! sheet like Kettu's, and the field that renames one of them.

use arco_mobile_core::{
    proto::{ThreadStatus, ThreadSummary},
    session::Session,
    tr,
};
use makepad_widgets::*;

use crate::{
    kit::swipe_row::surface,
    screens::sheet::{self, SheetHit, SheetRow},
    services::Take,
    state::{AppAction, AppState},
    style::{self, set_label},
    text,
    workbench::{Menu, Renaming, WorkAction},
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::screens::sheet::Sheet;

    pub WorkLayer = {{WorkLayer}} {
        width: Fill, height: Fill
        flow: Overlay
        menu = <Sheet> {
            holder = { panel = { buttons = { visible: false } } }
        }
        prompt = <View> {
            visible: false
            width: Fill, height: Fill
            flow: Overlay
            scrim = <View> {
                width: Fill, height: Fill
                cursor: Default
                show_bg: true
                draw_bg: { color: (ARCO_SCRIM) }
            }
            <View> {
                width: Fill, height: Fill
                align: {x: 0.5, y: 0.35}
                padding: 22
                <Card> {
                    padding: 20, spacing: 12
                    draw_bg: { color: (ARCO_RAISED_CARD) }
                    title = <TitleText> { width: Fill }
                    field = <Field> {}
                    hint = <MutedText> { width: Fill }
                    <View> {
                        width: Fill, height: Fit
                        margin: {top: 6}
                        spacing: 10
                        cancel = <QuietButton> { width: Fill, height: 48 }
                        save = <ArcoButton> { width: Fill, height: 48 }
                    }
                }
            }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct WorkLayer {
    #[deref]
    view: View,
    /// What each menu row did when it was last drawn.
    #[rust]
    hits: Vec<SheetHit>,
    /// The host and menu those hits belong to.
    #[rust]
    shown: Option<(String, Menu)>,
    /// The rename the field was filled for, so typing is not overwritten.
    #[rust]
    filled: Option<Renaming>,
    /// The field was filled for a new rename and takes the keyboard once it is drawn.
    #[rust]
    focus_pending: bool,
}

impl Widget for WorkLayer {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        let Some(state) = scope.data.get::<AppState>() else {
            return;
        };
        let uid = self.widget_uid();
        if !crate::workbench::has_overlay(state) {
            return;
        }
        let menu_matches = self.same_menu(state);
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let mut intents = Vec::new();
        let close = || AppAction::Work(WorkAction::CloseOverlay);
        if self.view(ids!(menu.scrim)).finger_up(actions).is_some()
            || self.view(ids!(prompt.scrim)).finger_up(actions).is_some()
            || self.button(ids!(cancel)).clicked(actions)
        {
            intents.push(close());
        }
        if menu_matches {
            let list = self.portal_list(ids!(menu.list));
            for action in sheet::tapped_hits(&list, actions, &self.hits) {
                intents.push(close());
                intents.push(action);
            }
        }
        let field = self.text_input(ids!(field));
        if let Some(text) = field.changed(actions)
            && let Some(prompt) = scope
                .data
                .get_mut::<AppState>()
                .and_then(|state| state.work.prompt.as_mut())
        {
            prompt.text = text;
        }
        if self.button(ids!(save)).clicked(actions) || field.returned(actions).is_some() {
            intents.push(AppAction::Work(WorkAction::PromptSave));
        }
        for intent in intents {
            cx.widget_action(uid, &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let Some(state) = scope.data.get::<AppState>() else {
            return DrawStep::done();
        };
        if !self.same_menu(state) {
            self.shown = menu_identity(state).map(|(host, menu)| (host.to_owned(), menu.clone()));
            self.hits.clear();
            self.portal_list(ids!(menu.list)).set_first_id_and_scroll(0, 0.0);
        }
        let rows = menu_rows(state);
        let menu = self.view(ids!(menu));
        menu.set_visible(cx, state.work.menu.is_some());
        if let Some((title, rows)) = &rows {
            set_label(cx, &self.label(ids!(menu.title)), title);
            let height = cx.peek_walk_turtle(walk).size.y;
            sheet::fit_list(cx, &menu, rows, height);
        }
        self.fill_prompt(cx, state);
        let list_uid = self.portal_list(ids!(menu.list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() == list_uid
                && let Some((_, rows)) = &rows
            {
                // The menu builds its rows each frame, so each frame fills them.
                self.hits = sheet::hits(rows);
                sheet::draw_rows(cx, &widget, rows, true);
            }
        }
        // Only a field drawn in this frame can take the keyboard.
        if std::mem::take(&mut self.focus_pending) {
            self.text_input(ids!(field)).set_key_focus(cx);
        }
        DrawStep::done()
    }
}

impl WorkLayer {
    fn same_menu(&self, state: &AppState) -> bool {
        self.shown.as_ref().map(|(host, menu)| (host.as_str(), menu)) == menu_identity(state)
    }

    fn fill_prompt(&mut self, cx: &mut Cx2d, state: &AppState) {
        let prompt = state.work.prompt.as_ref();
        self.view(ids!(prompt)).set_visible(cx, prompt.is_some());
        let Some(prompt) = prompt else {
            self.filled = None;
            return;
        };
        let (title, hint) = match prompt.renaming {
            Renaming::Thread(_) => (
                tr!("重命名会话", "Rename the conversation"),
                tr!(
                    "只改 Arco 里显示的名称，智能体自己的记录不变。",
                    "Changes the name in Arco only; the agent's own records keep theirs."
                ),
            ),
            Renaming::Project(_) => (
                tr!("重命名项目", "Rename the project"),
                tr!(
                    "留空则使用文件夹的名称。文件夹本身不会改名。",
                    "Leave it empty to use the folder's name. The folder itself keeps its name."
                ),
            ),
            Renaming::SendBack { .. } => (
                tr!("退回修改", "Send back"),
                tr!(
                    "说明哪里要改，会原样交给上一步的智能体。",
                    "Say what has to change; the agent of the earlier step gets it as written."
                ),
            ),
            Renaming::NewProject(_) => (
                tr!("新建文件夹", "New folder"),
                tr!(
                    "在当前位置新建文件夹，并添加为项目。",
                    "Makes a folder here and adds it as a project."
                ),
            ),
        };
        let placeholder = match prompt.renaming {
            Renaming::Thread(_) => tr!("会话名称", "Conversation name"),
            Renaming::Project(_) | Renaming::NewProject(_) => tr!("文件夹名称", "Folder name"),
            Renaming::SendBack { .. } => tr!("哪里需要改", "What has to change"),
        };
        style::set_placeholder(cx, &self.text_input(ids!(field)), placeholder);
        set_label(cx, &self.label(ids!(prompt.title)), title);
        set_label(cx, &self.label(ids!(prompt.hint)), hint);
        style::set_button(cx, &self.button(ids!(cancel)), tr!("取消", "Cancel"));
        let save = match prompt.renaming {
            Renaming::SendBack { .. } => tr!("退回", "Send back"),
            Renaming::NewProject(_) => tr!("新建", "Create"),
            _ => tr!("保存", "Save"),
        };
        style::set_button(cx, &self.button(ids!(save)), save);
        let field = self.text_input(ids!(field));
        if self.filled.as_ref() != Some(&prompt.renaming) {
            self.filled = Some(prompt.renaming.clone());
            field.set_text(cx, &prompt.text);
            // Typing goes after the current name.
            let end = makepad_widgets::makepad_draw::text::selection::Cursor {
                index: prompt.text.len(),
                prefer_next_row: false,
            };
            field.set_cursor(cx, end, false);
            self.focus_pending = true;
        }
    }
}

/// How long a still press opens a row's menu on the desktop, which has no native long press.
const HOLD_SECONDS: f64 = 0.5;

/// Rows of `list` held down in this batch of actions.
pub fn held_rows(list: &PortalListRef, actions: &Actions) -> Vec<(usize, WidgetRef)> {
    list.items_with_actions(actions)
        .into_iter()
        .filter(|(_, item)| held(&surface(item).as_view(), actions))
        .collect()
}

/// A long press on `view`: the phone's own gesture, or on the desktop a press held still for
/// [`HOLD_SECONDS`]. A phone's long press is never reported again when the finger lifts.
pub fn held(view: &ViewRef, actions: &Actions) -> bool {
    let uid = view.widget_uid();
    actions
        .iter()
        .filter_map(|action| action.as_widget_action())
        .filter(|action| action.widget_uid == uid)
        .any(|action| match action.cast::<ViewAction>() {
            ViewAction::FingerLongPress(_) => true,
            ViewAction::FingerUp(up) => {
                !up.has_long_press_occurred
                    && up.is_over
                    && up.time - up.capture_time >= HOLD_SECONDS
                    && (up.abs - up.abs_start).length() < 10.0
            }
            _ => false,
        })
}

fn menu_identity(state: &AppState) -> Option<(&str, &Menu)> {
    Some((state.active.as_ref()?.record.id.as_str(), state.work.menu.as_ref()?))
}

/// The menu's title and rows, when a menu is open.
fn menu_rows(state: &AppState) -> Option<(String, Vec<SheetRow>)> {
    let menu = state.work.menu.as_ref()?;
    let session = state.session()?;
    Some(match menu {
        Menu::Thread(thread_id) => match session.find_summary(thread_id) {
            Some(thread) => {
                let selectable = matches!(
                    state.screen,
                    crate::state::Screen::Overview | crate::state::Screen::Threads
                );
                (title_of(thread), thread_rows(session, thread, selectable))
            }
            None => (
                String::new(),
                vec![SheetRow::Note(
                    tr!(
                        "这个会话已不在列表中。",
                        "This conversation is no longer listed."
                    )
                    .to_owned(),
                )],
            ),
        },
        Menu::Project(path) => {
            // "Open project" is no news on that project's own page.
            let on_page = state.screen == crate::state::Screen::Threads
                && session.list.project.as_deref() == Some(path.as_str());
            project_menu(session, path, on_page)
        }
        Menu::File { cwd, path } => file_menu(cwd, path, super::files::shown_text(session, path)),
        Menu::Web(url) => web_menu(url),
        Menu::WorkflowProject => (
            tr!("在哪个项目里运行", "Run in").to_owned(),
            session
                .visible_projects()
                .map(|project| SheetRow::Choice {
                    title: project.name.clone(),
                    detail: project.path.clone(),
                    chosen: state.work.workflow_form.project.as_deref()
                        == Some(project.path.as_str()),
                    danger: false,
                    action: AppAction::Work(WorkAction::ChooseWorkflowProject(
                        project.path.clone(),
                    )),
                })
                .collect(),
        ),
    })
}

fn title_of(thread: &ThreadSummary) -> String {
    let title = text::one_line(&thread.title, 40);
    if title.is_empty() {
        tr!("未命名会话", "Untitled").to_owned()
    } else {
        title
    }
}

fn row(icon: LiveId, title: &str, action: WorkAction) -> SheetRow {
    SheetRow::Command {
        icon,
        title: title.to_owned(),
        detail: String::new(),
        danger: false,
        action: AppAction::Work(action),
    }
}

/// What a paired device may change about a conversation: pin, rename, mark a failure as viewed,
/// archive or restore, and delete. From a list that lets the user choose several, this one can be
/// the first.
pub fn thread_rows(session: &Session, thread: &ThreadSummary, selectable: bool) -> Vec<SheetRow> {
    let id = thread.id.clone();
    let mut rows = Vec::new();
    if session.workbench.changing.contains(&id) {
        rows.push(SheetRow::Note(
            tr!(
                "正在等电脑确认上一个更改…",
                "Waiting for the computer to confirm the last change…"
            )
            .to_owned(),
        ));
    }
    if thread.parent.is_none() {
        let (title, pinned) = if thread.pinned {
            (tr!("取消置顶", "Unpin"), false)
        } else {
            (tr!("置顶", "Pin"), true)
        };
        rows.push(row(
            if pinned {
                live_id!(pin)
            } else {
                live_id!(unpin)
            },
            title,
            WorkAction::Pin {
                thread_id: id.clone(),
                pinned,
            },
        ));
    }
    rows.push(row(
        live_id!(edit),
        tr!("重命名…", "Rename…"),
        WorkAction::RenameThread(id.clone()),
    ));
    if has_unseen_failure(thread) {
        rows.push(row(
            live_id!(done),
            tr!("标为已查看", "Mark as viewed"),
            WorkAction::Acknowledge(id.clone()),
        ));
    }
    let (title, archived) = if thread.archived {
        (tr!("取消归档", "Restore"), false)
    } else {
        (tr!("归档", "Archive"), true)
    };
    rows.push(row(
        live_id!(archive),
        title,
        WorkAction::Archive {
            thread_id: id.clone(),
            archived,
        },
    ));
    if selectable {
        rows.push(row(
            live_id!(select),
            tr!("选择多个…", "Select several…"),
            WorkAction::Select(id.clone()),
        ));
    }
    rows.push(SheetRow::Divider);
    rows.push(SheetRow::Command {
        icon: live_id!(remove),
        title: tr!("删除…", "Delete…").to_owned(),
        detail: String::new(),
        danger: true,
        action: AppAction::Work(WorkAction::AskDelete(id)),
    });
    rows
}

/// A failure the user has not looked at yet, which the lists mark like the desktop's sidebar.
pub fn has_unseen_failure(thread: &ThreadSummary) -> bool {
    thread.status == ThreadStatus::Error && thread.unseen_failure_id.is_some()
}

fn web_menu(url: &str) -> (String, Vec<SheetRow>) {
    use crate::services::{Web, is_video, web_host};
    let host = web_host(url).unwrap_or_default();
    let command = |icon, title: &str, action| SheetRow::Command {
        icon,
        title: title.to_owned(),
        detail: String::new(),
        danger: false,
        action: AppAction::Web(url.to_owned(), action),
    };
    let mut rows = Vec::new();
    if is_video(url) {
        rows.push(command(
            live_id!(play),
            tr!("播放视频", "Play video"),
            Web::Play,
        ));
    }
    rows.push(command(
        live_id!(globe),
        tr!("打开网页", "Open in browser"),
        Web::Open,
    ));
    rows.push(command(
        live_id!(download),
        tr!("下载到手机", "Download to phone"),
        Web::Download,
    ));
    rows.push(SheetRow::Command {
        icon: live_id!(copy),
        title: tr!("复制链接", "Copy link").to_owned(),
        detail: text::one_line(url, 42),
        danger: false,
        action: AppAction::CopyText(url.to_owned()),
    });
    (host.to_owned(), rows)
}

#[cfg(test)]
#[test]
fn files_and_web_links_offer_the_right_actions() {
    use crate::services::{Web, web_host};
    let (_, video) = file_menu("/work", "out/demo.MP4", None);
    assert!(
        matches!(&video[0], SheetRow::Command { action: AppAction::TakeFile { how: Take::Play, path, .. }, .. } if path == "out/demo.MP4")
    );
    assert!(matches!(
        &video[1],
        SheetRow::Command {
            action: AppAction::TakeFile {
                how: Take::Save,
                ..
            },
            ..
        }
    ));
    let (_, zip) = file_menu("/work", "out/demo.zip", None);
    assert!(matches!(
        &zip[0],
        SheetRow::Command {
            action: AppAction::TakeFile {
                how: Take::Save,
                ..
            },
            ..
        }
    ));
    let (host, site) = web_menu("https://example.test/demo.webm?x=1");
    assert_eq!(host, "example.test");
    assert!(matches!(
        &site[0],
        SheetRow::Command {
            action: AppAction::Web(_, Web::Play),
            ..
        }
    ));
    for bad in [
        "javascript:alert(1)",
        "https://",
        "https://foo@bar",
        "https://foo\\bar",
        "https://a.b/\n",
    ] {
        assert!(web_host(bad).is_none());
    }
}

/// `text` is what the preview shows of the file.
fn file_menu(cwd: &str, path: &str, text: Option<&str>) -> (String, Vec<SheetRow>) {
    let name = crate::app::project_name(path).to_owned();
    let picture = crate::services::mime_type(&name).starts_with("image/");
    let take = |icon, title: &str, detail: &str, how| SheetRow::Command {
        icon,
        title: title.to_owned(),
        detail: detail.to_owned(),
        danger: false,
        action: AppAction::TakeFile {
            cwd: cwd.to_owned(),
            path: path.to_owned(),
            how,
        },
    };
    let place = if picture {
        tr!("存进相册的 Arco 目录。", "Goes to Arco in the gallery.")
    } else {
        tr!("存进“下载/Arco”。", "Goes to Download/Arco.")
    };
    let mut rows = vec![
        take(
            live_id!(download),
            tr!("下载到手机", "Download to phone"),
            place,
            Take::Save,
        ),
        take(
            live_id!(share),
            tr!("分享…", "Share…"),
            tr!("发给手机上的其他应用。", "Sends it to another app."),
            Take::Share,
        ),
        SheetRow::Command {
            icon: live_id!(copy),
            title: tr!("复制路径", "Copy the path").to_owned(),
            detail: String::new(),
            danger: false,
            action: AppAction::CopyText(path.to_owned()),
        },
    ];
    if crate::services::is_video(path) {
        rows.insert(
            0,
            take(
                live_id!(play),
                tr!("播放视频", "Play video"),
                tr!("从电脑取回后播放。", "Fetch from the computer and play."),
                Take::Play,
            ),
        );
    }
    if let Some(text) = text {
        rows.push(SheetRow::Command {
            icon: live_id!(select_text),
            title: tr!("选择文字…", "Select text…").to_owned(),
            detail: String::new(),
            danger: false,
            action: AppAction::SelectText {
                text: text.to_owned(),
                code: true,
            },
        });
    }
    (name, rows)
}

fn project_menu(session: &Session, path: &str, on_page: bool) -> (String, Vec<SheetRow>) {
    let project = session.projects.iter().find(|project| project.path == path);
    let name = project.map_or_else(
        || crate::app::project_name(path).to_owned(),
        |project| project.name.clone(),
    );
    let pinned = project.is_some_and(|project| project.pinned);
    let shell = |icon: LiveId, title: &str, action: AppAction| SheetRow::Command {
        icon,
        title: title.to_owned(),
        detail: String::new(),
        danger: false,
        action,
    };
    let path = path.to_owned();
    let mut rows = vec![shell(
        live_id!(write),
        tr!("新建会话", "New session"),
        AppAction::NewThreadIn(path.clone()),
    )];
    if !on_page {
        rows.push(shell(
            live_id!(folder),
            tr!("打开项目", "Open project"),
            AppAction::OpenProject(Some(path.clone())),
        ));
    }
    let (pin, pin_icon) = if pinned {
        (tr!("取消置顶", "Unpin"), live_id!(unpin))
    } else {
        (tr!("置顶", "Pin"), live_id!(pin))
    };
    rows.extend([
        SheetRow::Divider,
        row(
            live_id!(changes),
            tr!("文件与改动", "Files and changes"),
            WorkAction::OpenFiles(path.clone()),
        ),
        row(
            live_id!(branch),
            tr!("Git 历史", "Git history"),
            WorkAction::OpenGit(path.clone()),
        ),
        row(
            live_id!(workflow),
            tr!("工作流", "Workflows"),
            WorkAction::OpenWorkflows(path.clone()),
        ),
        row(
            live_id!(archive),
            tr!("已归档会话", "Archived conversations"),
            WorkAction::OpenArchived(Some(path.clone())),
        ),
        SheetRow::Divider,
        row(
            pin_icon,
            pin,
            WorkAction::PinProject {
                path: path.clone(),
                pinned: !pinned,
            },
        ),
        row(
            live_id!(edit),
            tr!("重命名…", "Rename…"),
            WorkAction::RenameProject(path.clone()),
        ),
        row(
            live_id!(tray),
            tr!("归档闲置会话…", "Archive idle conversations…"),
            WorkAction::AskArchiveProject(path.clone()),
        ),
        SheetRow::Divider,
        SheetRow::Command {
            icon: live_id!(hide),
            title: tr!("隐藏项目…", "Hide project…").to_owned(),
            detail: tr!(
                "只在列表里隐藏，文件和会话都保留。",
                "Only leaves the list; files and conversations stay."
            )
            .to_owned(),
            danger: true,
            action: AppAction::Work(WorkAction::AskHideProject(path)),
        },
    ]);
    (name, rows)
}
