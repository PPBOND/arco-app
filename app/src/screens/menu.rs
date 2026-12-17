//! What opens over any screen: the long-press menu of a conversation or a project, as a bottom
//! sheet like Kettu's, and the field that renames one of them.

use arco_mobile_core::{
    proto::{ThreadStatus, ThreadSummary},
    session::Session,
    tr,
};
use makepad_widgets::*;

use crate::{
    screens::sheet::{self, SheetHit, SheetRow},
    state::{AppAction, AppState},
    style::{self, set_label},
    text,
    workbench::{Menu, Renaming, WorkAction},
};

live_design! {
    use link::theme::*;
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
                draw_bg: { color: #x1F1F1F66 }
            }
            <View> {
                width: Fill, height: Fill
                align: {x: 0.5, y: 0.35}
                padding: 22
                <Card> {
                    padding: 20, spacing: 12
                    draw_bg: { border_radius: 10.0 }
                    title = <TitleText> { width: Fill }
                    field = <Field> {}
                    hint = <MutedText> { width: Fill }
                    <View> {
                        width: Fill, height: Fit
                        spacing: 10
                        cancel = <QuietButton> { width: Fill, height: 46 }
                        save = <ArcoButton> { width: Fill, height: 46 }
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
    /// The rename the field was filled for, so typing is not overwritten.
    #[rust]
    filled: Option<Renaming>,
    /// The field was filled for a new rename and takes the keyboard once it is drawn.
    #[rust]
    focus_pending: bool,
}

impl Widget for WorkLayer {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        let open = scope
            .data
            .get::<AppState>()
            .is_some_and(crate::workbench::has_overlay);
        if !open {
            return;
        }
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let uid = self.widget_uid();
        let mut intents = Vec::new();
        let close = || AppAction::Work(WorkAction::CloseOverlay);
        if self.view(ids!(menu.scrim)).finger_up(actions).is_some()
            || self.view(ids!(prompt.scrim)).finger_up(actions).is_some()
            || self.button(ids!(cancel)).clicked(actions)
        {
            intents.push(close());
        }
        let list = self.portal_list(ids!(menu.list));
        for action in sheet::tapped_hits(&list, actions, &self.hits) {
            // Every entry closes the menu first, also those the shell carries out.
            intents.push(close());
            intents.push(action);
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
        };
        set_label(cx, &self.label(ids!(prompt.title)), title);
        set_label(cx, &self.label(ids!(prompt.hint)), hint);
        style::set_button(cx, &self.button(ids!(cancel)), tr!("取消", "Cancel"));
        style::set_button(cx, &self.button(ids!(save)), tr!("保存", "Save"));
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
        .filter(|(_, item)| held(&item.as_view(), actions))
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

/// The menu's title and rows, when a menu is open.
fn menu_rows(state: &AppState) -> Option<(String, Vec<SheetRow>)> {
    let menu = state.work.menu.as_ref()?;
    let session = state.session()?;
    Some(match menu {
        Menu::Thread(thread_id) => match session.find_summary(thread_id) {
            Some(thread) => (title_of(thread), thread_rows(session, thread)),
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

fn row(title: &str, action: WorkAction) -> SheetRow {
    SheetRow::Choice {
        title: title.to_owned(),
        detail: String::new(),
        chosen: false,
        danger: false,
        action: AppAction::Work(action),
    }
}

/// Kettu's conversation menu, as far as a paired device may change a conversation: pin,
/// rename, mark a failure as viewed, archive or restore, and delete.
pub fn thread_rows(session: &Session, thread: &ThreadSummary) -> Vec<SheetRow> {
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
            title,
            WorkAction::Pin {
                thread_id: id.clone(),
                pinned,
            },
        ));
    }
    rows.push(row(
        tr!("重命名…", "Rename…"),
        WorkAction::RenameThread(id.clone()),
    ));
    if has_unseen_failure(thread) {
        rows.push(row(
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
        title,
        WorkAction::Archive {
            thread_id: id.clone(),
            archived,
        },
    ));
    rows.push(SheetRow::Choice {
        title: tr!("删除…", "Delete…").to_owned(),
        detail: String::new(),
        chosen: false,
        danger: true,
        action: AppAction::Work(WorkAction::AskDelete(id)),
    });
    rows
}

/// A failure the user has not looked at yet, which the lists mark like the desktop's sidebar.
pub fn has_unseen_failure(thread: &ThreadSummary) -> bool {
    thread.status == ThreadStatus::Error && thread.unseen_failure_id.is_some()
}

fn project_menu(session: &Session, path: &str, on_page: bool) -> (String, Vec<SheetRow>) {
    let project = session.projects.iter().find(|project| project.path == path);
    let name = project.map_or_else(
        || crate::app::project_name(path).to_owned(),
        |project| project.name.clone(),
    );
    let pinned = project.is_some_and(|project| project.pinned);
    let shell = |title: &str, action: AppAction| SheetRow::Choice {
        title: title.to_owned(),
        detail: String::new(),
        chosen: false,
        danger: false,
        action,
    };
    let path = path.to_owned();
    let mut rows = vec![
        shell(
            tr!("新建会话", "New session"),
            AppAction::NewThreadIn(path.clone()),
        ),
        shell(
            tr!("打开项目", "Open project"),
            AppAction::OpenProject(Some(path.clone())),
        ),
        row(
            tr!("文件与改动", "Files and changes"),
            WorkAction::OpenFiles(path.clone()),
        ),
        row(
            tr!("Git 历史", "Git history"),
            WorkAction::OpenGit(path.clone()),
        ),
        row(
            tr!("已归档会话", "Archived conversations"),
            WorkAction::OpenArchived(Some(path.clone())),
        ),
        row(
            tr!("重命名…", "Rename…"),
            WorkAction::RenameProject(path.clone()),
        ),
        row(
            if pinned {
                tr!("取消置顶", "Unpin")
            } else {
                tr!("置顶", "Pin")
            },
            WorkAction::PinProject {
                path: path.clone(),
                pinned: !pinned,
            },
        ),
        row(
            tr!("归档闲置会话…", "Archive idle conversations…"),
            WorkAction::AskArchiveProject(path.clone()),
        ),
    ];
    if on_page {
        rows.retain(|row| {
            !matches!(
                row,
                SheetRow::Choice {
                    action: AppAction::OpenProject(_),
                    ..
                }
            )
        });
    }
    rows.push(SheetRow::Choice {
        title: tr!("隐藏项目…", "Hide project…").to_owned(),
        detail: tr!(
            "添加或移除项目只能在电脑上进行。",
            "Projects are added and removed on the computer."
        )
        .to_owned(),
        chosen: false,
        danger: true,
        action: AppAction::Work(WorkAction::AskHideProject(path)),
    });
    (name, rows)
}
