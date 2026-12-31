//! What the screens of search, conversation and project management, the archived list, the
//! folder picker, Git history and settings ask for, and how the app carries it out. The app
//! shell forwards [`AppAction::Work`](crate::state::AppAction::Work) here.

use std::collections::BTreeSet;

use arco_mobile_core::{
    session::{Refusal, Session, StepAction},
    tr, trf,
    usage::Period,
    workbench::BulkChange,
};

use crate::{
    prefs::Prefs,
    screens::usage_tokens::By,
    state::{AppState, Confirm, Screen},
};

/// What one of these screens asked for.
#[derive(Debug, Clone)]
pub enum WorkAction {
    /// Which conversations the first tab shows.
    FilterChats(ChatFilter),
    /// Search conversations, narrowed to a project when opened from its page.
    OpenSearch(Option<String>),
    /// The search text after the user paused typing.
    Search(String),
    /// Narrows the search to a project, or widens it to all.
    SearchProject(Option<String>),
    /// The long-press menu of a conversation, by ID.
    ThreadMenu(String),
    /// The menu of a project, by path.
    ProjectMenu(String),
    Link(String),
    /// The menu of a file of a project.
    FileMenu {
        cwd: String,
        path: String,
    },
    CloseOverlay,
    RenameThread(String),
    RenameProject(String),
    PromptSave,
    Pin {
        thread_id: String,
        pinned: bool,
    },
    Archive {
        thread_id: String,
        archived: bool,
    },
    AskDelete(String),
    Acknowledge(String),
    PinProject {
        path: String,
        pinned: bool,
    },
    AskHideProject(String),
    ShowProject(String),
    AskArchiveProject(String),
    /// The files and Git changes of a project, by path.
    OpenFiles(String),
    /// The archived conversations, of one project or of all.
    OpenArchived(Option<String>),
    /// What is left uncommitted in every project.
    OpenChanges,
    /// The workflow runs of a project.
    OpenWorkflows(String),
    RefreshWorkflows,
    MoreWorkflows,
    /// The page of one run, by ID.
    OpenWorkflow(String),
    ActOnStep {
        run_id: String,
        step_id: String,
        action: StepAction,
    },
    /// Asks what has to change before the work goes back.
    AskSendBack {
        run_id: String,
        step_id: String,
    },
    AskStopWorkflow(String),
    ArchiveWorkflow(String),
    /// The form that starts a run.
    NewWorkflow,
    ChooseTemplate(String),
    /// The projects a run can work in.
    PickWorkflowProject,
    ChooseWorkflowProject(String),
    StartWorkflow,
    MoreArchived,
    OpenSettings,
    /// A project's Git history, by checkout.
    OpenGit(String),
    GitTab(GitTab),
    /// Every branch and tag, or HEAD only.
    LogScope(bool),
    MoreLog,
    OpenCommit(String),
    OpenCommitFile {
        path: String,
        old_path: Option<String>,
    },
    /// Shows or hides which commit changed each line of the previewed file.
    ToggleBlame,
    /// Chooses the folder of the new conversation, starting at the given one.
    OpenFolders(String),
    BrowseFolder(String),
    PickFolder(String),
    /// Chooses a folder of the computer that becomes a project.
    ChooseProject,
    AddProject(String),
    /// Asks for the name of a new folder in this one, which becomes a project.
    AskNewProject(String),
    /// Starts choosing conversations of the list on screen, with this one.
    Select(String),
    ToggleSelected(String),
    EndSelection,
    ActOnSelected(Bulk),
    /// Every agent's sign-in and rate limits.
    OpenUsage,
    /// The tokens, context, output speed and limits of the open conversation.
    OpenThreadUsage,
    /// Detects the agents again, which reads their limits anew (`agents.refresh`), and counts the
    /// tokens again.
    RefreshUsage,
    /// The open usage page asks for the newest token counts.
    PollUsage,
    UsagePeriod(Period),
    UsageBy(By),
}

/// A question about one of these actions, asked before it runs.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkConfirm {
    DeleteThread { thread_id: String, title: String },
    DeleteThreads(Vec<String>),
    HideProject { path: String, name: String },
    ArchiveProject { path: String, name: String },
    StopWorkflow { run_id: String, name: String },
}

/// What can be done with several conversations at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bulk {
    Archive,
    /// Or unpin, when all of them are pinned.
    Pin,
    Delete,
}

/// Which conversations the first tab shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ChatFilter {
    #[default]
    All,
    /// Those that wait for the user.
    Waiting,
    Running,
    Pinned,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum GitTab {
    #[default]
    Commits,
    Branches,
}

/// What the long-press menu is about.
#[derive(Debug, Clone, PartialEq)]
pub enum Menu {
    Web(String),
    Thread(String),
    Project(String),
    /// The projects a workflow can run in.
    WorkflowProject,
    File {
        cwd: String,
        path: String,
    },
}

/// What the field over the page asks for.
#[derive(Debug, Clone, PartialEq)]
pub enum Renaming {
    /// A new name.
    Thread(String),
    Project(String),
    /// What has to change in the work a human step sends back.
    SendBack {
        run_id: String,
        step_id: String,
    },
    /// The name of a new folder in this one.
    NewProject(String),
}

/// The form that starts a workflow.
#[derive(Debug, Clone, Default)]
pub struct WorkflowForm {
    pub template: Option<String>,
    pub project: Option<String>,
    pub task: String,
    /// Bumped each time the form opens, so its field is filled once.
    pub opened: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Prompt {
    pub renaming: Renaming,
    pub text: String,
}

/// State of these screens that is not the host's.
#[derive(Debug, Clone, Default)]
pub struct WorkUi {
    pub menu: Option<Menu>,
    pub prompt: Option<Prompt>,
    pub chat_filter: ChatFilter,
    /// The conversations chosen in the list on screen, while the user chooses.
    pub selection: Option<BTreeSet<String>>,
    /// What the usage page shows of the tokens.
    pub usage_period: Period,
    pub usage_by: By,
    /// The run on the workflow page.
    pub workflow: Option<String>,
    pub workflow_form: WorkflowForm,
    pub prefs: Prefs,
    /// The choices as they were last read or saved; `None` before that. After a failed save they
    /// differ from `prefs`, so making the same choice again saves it.
    pub saved_prefs: Option<Prefs>,
    pub git_tab: GitTab,
    /// The preview shows which commit changed each line.
    pub blame: bool,
    /// Bumped each time the search opens, so its field takes the keyboard once.
    pub search_opened: u64,
}

/// A menu or the rename field is open over the screen.
pub fn has_overlay(state: &AppState) -> bool {
    state.work.menu.is_some() || state.work.prompt.is_some()
}

/// Which of the header's search, settings and project menu buttons show: search and settings
/// on the home, search and the project's menu on a project's page.
pub fn header_buttons(state: &AppState) -> (bool, bool, bool) {
    let connected = state.active.is_some();
    match state.screen {
        Screen::Projects => (connected, connected, false),
        Screen::Threads => {
            let project = state
                .session()
                .is_some_and(|session| session.list.project.is_some());
            (connected, false, connected && project)
        }
        Screen::Preview => (false, false, previewed(state).is_some()),
        _ => (false, false, false),
    }
}

/// The menu of the file in the preview, on a phone that can do something with it.
pub fn previewed(state: &AppState) -> Option<WorkAction> {
    let files = &state.session()?.files;
    let (cwd, preview) = (files.cwd.clone()?, files.preview.as_ref()?);
    crate::services::offered()
        .exchange
        .then(|| WorkAction::FileMenu {
            cwd,
            path: preview.path.clone(),
        })
}

pub fn dispatch(state: &mut AppState, action: WorkAction) {
    match action {
        WorkAction::FilterChats(filter) => state.work.chat_filter = filter,
        WorkAction::OpenSearch(project) => {
            if let Some(session) = state.session_mut() {
                session.end_search();
                session.search_threads("", project);
            }
            state.work.search_opened += 1;
            state.show(Screen::Search);
        }
        WorkAction::Search(text) => {
            // A typing pause can end after the user left the search.
            if state.screen == Screen::Search
                && let Some(session) = state.session_mut()
            {
                let project = session.workbench.search.project.clone();
                session.search_threads(&text, project);
            }
        }
        WorkAction::SearchProject(project) => {
            if let Some(session) = state.session_mut() {
                let query = session.workbench.search.query.clone();
                session.search_threads(&query, project);
            }
        }
        WorkAction::ThreadMenu(thread_id) => state.work.menu = Some(Menu::Thread(thread_id)),
        WorkAction::ProjectMenu(path) => state.work.menu = Some(Menu::Project(path)),
        WorkAction::Link(href) => {
            let cwd = state
                .session()
                .and_then(|s| s.thread.as_ref())
                .and_then(|t| t.summary.as_ref()?.cwd.as_deref());
            if !crate::services::offered().exchange {
                state.toast(
                    tr!(
                        "此设备不支持打开链接。",
                        "Links are unavailable on this device."
                    ),
                    true,
                );
            } else if crate::services::web_host(&href).is_some() {
                state.work.menu = Some(Menu::Web(href));
            } else if let Some(cwd) = cwd
                && let Some(path) = arco_mobile_core::media::file_path(cwd, &href)
            {
                state.work.menu = Some(Menu::File {
                    cwd: cwd.to_owned(),
                    path,
                });
            } else {
                state.toast(
                    tr!(
                        "仅支持当前项目内的文件和网页链接。",
                        "Only project files and web links are supported."
                    ),
                    true,
                );
            }
        }
        WorkAction::FileMenu { cwd, path } => {
            state.work.menu = Some(Menu::File { cwd, path });
        }
        WorkAction::CloseOverlay => {
            state.work.menu = None;
            state.work.prompt = None;
        }
        WorkAction::RenameThread(thread_id) => {
            let text = state
                .session()
                .and_then(|session| session.find_summary(&thread_id))
                .map(|summary| summary.title.clone())
                .unwrap_or_default();
            state.work.menu = None;
            state.work.prompt = Some(Prompt {
                renaming: Renaming::Thread(thread_id),
                text,
            });
        }
        WorkAction::RenameProject(path) => {
            let text = project_name(state, &path);
            state.work.menu = None;
            state.work.prompt = Some(Prompt {
                renaming: Renaming::Project(path),
                text,
            });
        }
        WorkAction::PromptSave => save_prompt(state),
        WorkAction::Pin { thread_id, pinned } => {
            state.work.menu = None;
            let result = state
                .session_mut()
                .map(|session| session.pin_thread(&thread_id, pinned));
            report(state, result);
        }
        WorkAction::Archive {
            thread_id,
            archived,
        } => {
            state.work.menu = None;
            let result = state
                .session_mut()
                .map(|session| session.archive_thread(&thread_id, archived));
            report(state, result);
        }
        WorkAction::AskDelete(thread_id) => {
            state.work.menu = None;
            let title = state
                .session()
                .and_then(|session| session.find_summary(&thread_id))
                .map(|summary| summary.title.trim().to_owned())
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| tr!("未命名会话", "Untitled").to_owned());
            state.confirm = Some(Confirm::Work(WorkConfirm::DeleteThread {
                thread_id,
                title,
            }));
        }
        WorkAction::Select(thread_id) => {
            state.work.menu = None;
            state.work.selection = Some(BTreeSet::from([thread_id]));
        }
        WorkAction::ToggleSelected(thread_id) => {
            if let Some(selection) = state.work.selection.as_mut() {
                if !selection.remove(&thread_id) {
                    selection.insert(thread_id);
                }
                if selection.is_empty() {
                    state.work.selection = None;
                }
            }
        }
        WorkAction::EndSelection => state.work.selection = None,
        WorkAction::ActOnSelected(bulk) => {
            let pinned = !all_pinned(state);
            let ids: Vec<String> = state.work.selection.iter().flatten().cloned().collect();
            let change = match bulk {
                Bulk::Archive => BulkChange::Archive,
                Bulk::Pin => BulkChange::Pin(pinned),
                Bulk::Delete => {
                    state.confirm = Some(Confirm::Work(WorkConfirm::DeleteThreads(ids)));
                    return;
                }
            };
            change_selected(state, ids, change);
        }
        WorkAction::Acknowledge(thread_id) => {
            state.work.menu = None;
            let result = state
                .session_mut()
                .map(|session| session.acknowledge_failure(&thread_id));
            report(state, result);
        }
        WorkAction::PinProject { path, pinned } => {
            state.work.menu = None;
            let result = state
                .session_mut()
                .map(|session| session.pin_project(&path, pinned));
            report(state, result);
        }
        WorkAction::AskHideProject(path) => {
            state.work.menu = None;
            let name = project_name(state, &path);
            state.confirm = Some(Confirm::Work(WorkConfirm::HideProject { path, name }));
        }
        WorkAction::ShowProject(path) => {
            let result = state
                .session_mut()
                .map(|session| session.hide_project(&path, false));
            report(state, result);
        }
        WorkAction::AskArchiveProject(path) => {
            state.work.menu = None;
            let name = project_name(state, &path);
            state.confirm = Some(Confirm::Work(WorkConfirm::ArchiveProject { path, name }));
        }
        WorkAction::OpenFiles(path) => {
            state.work.menu = None;
            if let Some(session) = state.session_mut() {
                session.browse(&path, "");
            }
            state.attach_to = None;
            state.show(Screen::Files);
        }
        WorkAction::OpenArchived(project) => {
            state.work.menu = None;
            if let Some(session) = state.session_mut() {
                session.show_archived(project);
            }
            state.show(Screen::Archived);
        }
        WorkAction::OpenChanges => {
            if let Some(session) = state.session_mut() {
                session.ask_changes();
            }
            state.show(Screen::Changes);
        }
        WorkAction::OpenWorkflows(project) => {
            state.work.menu = None;
            if let Some(session) = state.session_mut() {
                session.show_workflows(Some(project));
            }
            state.show(Screen::Workflows);
        }
        WorkAction::RefreshWorkflows => {
            if let Some(session) = state.session_mut() {
                session.refresh_workflows();
            }
        }
        WorkAction::MoreWorkflows => {
            if let Some(session) = state.session_mut() {
                session.more_workflows();
            }
        }
        WorkAction::OpenWorkflow(run_id) => {
            state.work.workflow = Some(run_id);
            state.show(Screen::Workflow);
        }
        WorkAction::ActOnStep {
            run_id,
            step_id,
            action,
        } => {
            let result = state
                .session_mut()
                .map(|session| session.act_on_step(&run_id, &step_id, action));
            report(state, result);
        }
        WorkAction::AskSendBack { run_id, step_id } => {
            state.work.prompt = Some(Prompt {
                renaming: Renaming::SendBack { run_id, step_id },
                text: String::new(),
            });
        }
        WorkAction::AskStopWorkflow(run_id) => {
            let name = state
                .session()
                .and_then(|session| session.workflows.run(&run_id))
                .map_or_else(String::new, |run| run.template.name.clone());
            state.confirm = Some(Confirm::Work(WorkConfirm::StopWorkflow { run_id, name }));
        }
        WorkAction::ArchiveWorkflow(run_id) => {
            let result = state
                .session_mut()
                .map(|session| session.archive_workflow(&run_id));
            if matches!(result, Some(Ok(()))) && state.screen == Screen::Workflow {
                state.go_back();
            }
            report(state, result);
        }
        WorkAction::NewWorkflow => {
            let project = state.session().and_then(|session| {
                session.workflows.project.clone().or_else(|| {
                    session
                        .visible_projects()
                        .max_by_key(|project| {
                            project.last_root_activity_at.or(project.last_activity_at)
                        })
                        .map(|project| project.path.clone())
                })
            });
            state.work.workflow_form = WorkflowForm {
                project,
                opened: state.work.workflow_form.opened + 1,
                ..Default::default()
            };
            if let Some(session) = state.session_mut() {
                session.load_workflow_templates();
            }
            state.show(Screen::NewWorkflow);
        }
        WorkAction::ChooseTemplate(id) => state.work.workflow_form.template = Some(id),
        WorkAction::PickWorkflowProject => state.work.menu = Some(Menu::WorkflowProject),
        WorkAction::ChooseWorkflowProject(path) => {
            state.work.menu = None;
            state.work.workflow_form.project = Some(path);
        }
        WorkAction::StartWorkflow => {
            let form = state.work.workflow_form.clone();
            if let (Some(template), Some(project)) = (form.template, form.project) {
                let result = state
                    .session_mut()
                    .map(|session| session.start_workflow(&template, &project, &form.task));
                report(state, result);
            }
        }
        WorkAction::MoreArchived => {
            if let Some(session) = state.session_mut() {
                session.more_archived();
            }
        }
        WorkAction::OpenSettings => {
            if let Some(session) = state.session_mut() {
                session.load_device();
            }
            state.show(Screen::Settings);
        }
        WorkAction::OpenGit(cwd) => {
            state.work.menu = None;
            state.work.git_tab = GitTab::Commits;
            if let Some(session) = state.session_mut() {
                session.open_git(&cwd);
            }
            state.show(Screen::GitLog);
        }
        WorkAction::GitTab(tab) => state.work.git_tab = tab,
        WorkAction::LogScope(all) => {
            if let Some(session) = state.session_mut() {
                session.set_log_scope(all);
            }
        }
        WorkAction::MoreLog => {
            if let Some(session) = state.session_mut() {
                session.more_log();
            }
        }
        WorkAction::OpenCommit(id) => {
            if let Some(session) = state.session_mut() {
                session.open_commit(&id);
            }
            state.show(Screen::Commit);
        }
        WorkAction::OpenCommitFile { path, old_path } => {
            if let Some(session) = state.session_mut() {
                session.open_commit_diff(&path, old_path);
            }
            state.show(Screen::CommitDiff);
        }
        WorkAction::ToggleBlame => toggle_blame(state),
        WorkAction::OpenFolders(path) => {
            if let Some(session) = state.session_mut() {
                session.open_folders(&path);
            }
            state.show(Screen::Folders);
        }
        WorkAction::BrowseFolder(path) => {
            if let Some(session) = state.session_mut() {
                session.browse_folders(&path);
            }
        }
        WorkAction::PickFolder(path) => {
            if let Some(session) = state.session_mut() {
                session.begin_new_thread(&path);
            }
            if state.screen == Screen::Folders {
                state.go_back();
            }
        }
        WorkAction::ChooseProject => {
            if let Some(session) = state.session_mut() {
                session.open_folders_to_add();
            }
            state.show(Screen::Folders);
        }
        WorkAction::AddProject(path) => {
            let result = state
                .session_mut()
                .map(|session| session.add_project(&path, None));
            report(state, result);
        }
        WorkAction::AskNewProject(path) => {
            state.work.prompt = Some(Prompt {
                renaming: Renaming::NewProject(path),
                text: String::new(),
            });
        }
        WorkAction::OpenUsage => {
            state.show(Screen::Usage);
            show_usage(state);
        }
        WorkAction::OpenThreadUsage => {
            if state
                .session()
                .is_some_and(|session| session.thread.is_some())
            {
                state.show(Screen::ThreadUsage);
            }
        }
        WorkAction::RefreshUsage => {
            let result = state.session_mut().map(Session::refresh_agents);
            report(state, result);
            show_usage(state);
        }
        WorkAction::PollUsage => {
            if let Some(session) = state.session_mut() {
                session.poll_usage();
            }
        }
        WorkAction::UsagePeriod(period) => state.work.usage_period = period,
        WorkAction::UsageBy(by) => state.work.usage_by = by,
    }
}

/// The usage page opened: reads the token counts by the phone's calendar.
pub fn show_usage(state: &mut AppState) {
    if let Some(session) = state.session_mut() {
        session.show_usage(crate::screens::threads::local_offset_ms);
    }
}

/// Every chosen conversation is pinned already.
pub fn all_pinned(state: &AppState) -> bool {
    let (Some(session), Some(selection)) = (state.session(), &state.work.selection) else {
        return false;
    };
    let pinned = |id: &String| session.find_summary(id).is_some_and(|thread| thread.pinned);
    selection.iter().all(pinned)
}

fn change_selected(state: &mut AppState, ids: Vec<String>, change: BulkChange) {
    let result = state
        .session_mut()
        .map(|session| session.change_threads(ids, change));
    if matches!(result, Some(Ok(()))) {
        state.work.selection = None;
    }
    report(state, result);
}

/// Runs a confirmed question.
pub fn confirmed(state: &mut AppState, confirm: WorkConfirm) {
    if let WorkConfirm::DeleteThreads(ids) = confirm {
        change_selected(state, ids, BulkChange::Delete);
        return;
    }
    // Hiding a project from its own page goes back to the home, where it no longer shows.
    let leave = match &confirm {
        WorkConfirm::HideProject { path, .. } => {
            state.screen == Screen::Threads
                && state
                    .session()
                    .is_some_and(|session| session.list.project.as_deref() == Some(path.as_str()))
        }
        _ => false,
    };
    let result = state.session_mut().map(|session| match confirm {
        WorkConfirm::DeleteThread { thread_id, .. } => session.delete_thread(&thread_id),
        WorkConfirm::DeleteThreads(_) => Ok(()),
        WorkConfirm::HideProject { path, .. } => session.hide_project(&path, true),
        WorkConfirm::ArchiveProject { path, .. } => session.archive_project_threads(&path),
        WorkConfirm::StopWorkflow { run_id, .. } => session.stop_workflow(&run_id),
    });
    if leave && matches!(result, Some(Ok(()))) {
        state.go_back();
    }
    report(state, result);
}

/// The question and the button that confirms it.
pub fn confirm_text(confirm: &WorkConfirm) -> (String, &'static str) {
    match confirm {
        WorkConfirm::DeleteThreads(ids) => (
            trf!(
                "删除选中的 {} 个会话？它们会从 Arco 的列表和搜索中消失。电脑上的记录和文件会保留。正在进行或等你处理的会话不会删除。",
                "Delete the {} selected conversations? They leave Arco's lists and search. Their records and files stay on the computer. Those running or waiting are not deleted.",
                ids.len()
            ),
            tr!("删除", "Delete"),
        ),
        WorkConfirm::DeleteThread { title, .. } => (
            trf!(
                "删除“{title}”？它会从 Arco 的列表和搜索中消失。电脑上的记录和文件会保留。正在进行或等你处理的会话不能删除。",
                "Delete \"{title}\"? It leaves Arco's lists and search. Its records and files stay on the computer. A conversation that is running or waiting cannot be deleted."
            ),
            tr!("删除", "Delete"),
        ),
        WorkConfirm::HideProject { name, .. } => (
            trf!(
                "隐藏“{name}”？它和它的会话会从列表中消失，文件夹和会话仍留在电脑上。可在设置里重新显示。",
                "Hide \"{name}\"? It and its conversations leave the lists; the folder and conversations stay on the computer. Show it again in Settings."
            ),
            tr!("隐藏", "Hide"),
        ),
        WorkConfirm::ArchiveProject { name, .. } => (
            trf!(
                "归档“{name}”里的闲置会话？没有置顶、也没有连着智能体的会话会被归档，之后可在“已归档会话”里恢复。",
                "Archive the idle conversations of \"{name}\"? Those not pinned and without an agent attached are archived; restore them from Archived conversations."
            ),
            tr!("归档", "Archive"),
        ),
        WorkConfirm::StopWorkflow { name, .. } => (
            trf!(
                "停止“{name}”？正在进行的步骤会中断，已完成的结果和会话会保留。",
                "Stop \"{name}\"? Running steps are interrupted; finished results and conversations stay."
            ),
            tr!("停止", "Stop"),
        ),
    }
}

/// Leaving one of these screens: a search still running on the host stops, and the blame of a
/// preview goes with the preview.
pub fn left(state: &mut AppState, screen: Screen) {
    state.work.selection = None;
    match screen {
        Screen::Search => {
            if let Some(session) = state.session_mut() {
                session.end_search();
            }
        }
        Screen::Preview => {
            state.work.blame = false;
            if let Some(session) = state.session_mut() {
                session.close_blame();
            }
        }
        _ => {}
    }
}

/// The header of these screens: the title and its context.
pub fn titles(state: &AppState, screen: Screen) -> (String, String) {
    let session = state.session();
    let host = state
        .active
        .as_ref()
        .map_or_else(String::new, |active| active.record.label.clone());
    let project = |path: Option<&str>| {
        path.map(crate::app::project_name)
            .unwrap_or_default()
            .to_owned()
    };
    match screen {
        Screen::Search => (tr!("搜索", "Search").to_owned(), host),
        Screen::Archived => {
            let scope = session.and_then(|s| s.workbench.archived.project.as_deref());
            let subtitle = match scope {
                Some(path) => project(Some(path)),
                None => host,
            };
            (
                tr!("已归档会话", "Archived conversations").to_owned(),
                subtitle,
            )
        }
        Screen::Settings => (tr!("设置", "Settings").to_owned(), host),
        Screen::GitLog => (
            tr!("Git 历史", "Git history").to_owned(),
            project(session.and_then(|s| s.workbench.git.cwd.as_deref())),
        ),
        Screen::Commit => {
            let id = session.map_or("", |s| s.workbench.git.commit.id.as_str());
            let id = session
                .and_then(|s| s.workbench.git.commit.commit.as_ref())
                .map_or(id, |commit| commit.id.as_str());
            (
                tr!("提交", "Commit").to_owned(),
                arco_mobile_core::workbench::short_id(id).to_owned(),
            )
        }
        Screen::CommitDiff => {
            let path = session.map_or("", |s| s.workbench.git.diff.path.as_str());
            let name = path.rsplit('/').next().unwrap_or(path).to_owned();
            (
                name,
                tr!("提交中的改动", "Changes in the commit").to_owned(),
            )
        }
        Screen::Folders if session.is_some_and(|s| s.workbench.folders.adding) => {
            (tr!("添加项目", "Add a project").to_owned(), host)
        }
        Screen::Folders => (
            tr!("选择工作文件夹", "Choose the folder").to_owned(),
            project(session.and_then(|s| s.workbench.folders.shown_path())),
        ),
        Screen::Usage => (tr!("用量", "Usage").to_owned(), host),
        Screen::Workflows => (
            tr!("工作流", "Workflows").to_owned(),
            project(session.and_then(|s| s.workflows.project.as_deref())),
        ),
        Screen::Workflow => session
            .and_then(|s| s.workflows.run(state.work.workflow.as_deref()?))
            .map_or_else(
                || (tr!("工作流", "Workflow").to_owned(), host),
                |run| (run.template.name.clone(), project(Some(&run.cwd))),
            ),
        Screen::NewWorkflow => (tr!("启动工作流", "Start a workflow").to_owned(), host),
        Screen::ThreadUsage => {
            let title = session
                .and_then(|s| s.thread.as_ref())
                .and_then(|thread| thread.summary.as_ref())
                .map(|summary| summary.title.trim())
                .filter(|title| !title.is_empty())
                .unwrap_or(tr!("会话", "Conversation"));
            (
                tr!("会话用量", "Conversation usage").to_owned(),
                title.to_owned(),
            )
        }
        _ => (String::new(), String::new()),
    }
}

/// What the session did since the last look that these screens act on.
pub fn apply_outcomes(state: &mut AppState) {
    let Some(session) = state.session_mut() else {
        return;
    };
    // The only workflow there is needs no choice.
    let only = match &session.workflows.templates.list[..] {
        [template] => Some(template.id.clone()),
        _ => None,
    };
    let added = session.take_added_project();
    let started = session.take_started_workflow();
    if state.work.workflow_form.template.is_none() {
        state.work.workflow_form.template = only;
    }
    if let Some(path) = added
        && state.screen == Screen::Folders
    {
        // A project is added to start something in it, and one without conversations is the last
        // of the list. Back goes to the projects.
        state.go_back();
        if let Some(session) = state.session_mut() {
            session.begin_new_thread(&path);
            state.show(Screen::NewThread);
        }
        state.revision += 1;
    }
    if let Some(run_id) = started {
        if state.screen == Screen::NewWorkflow {
            // Back goes to the list, not to the form.
            state.screen = Screen::Workflow;
            state.work.workflow = Some(run_id);
            state.revision += 1;
        } else {
            state.toast(tr!("工作流已启动。", "The workflow has started."), false);
        }
    }
}

fn project_name(state: &AppState, path: &str) -> String {
    state
        .session()
        .and_then(|session| session.projects.iter().find(|project| project.path == path))
        .map_or_else(
            || crate::app::project_name(path).to_owned(),
            |project| project.name.clone(),
        )
}

fn save_prompt(state: &mut AppState) {
    let Some(prompt) = state.work.prompt.clone() else {
        return;
    };
    let result = state.session_mut().map(|session| match &prompt.renaming {
        Renaming::Thread(thread_id) => session.rename_thread(thread_id, &prompt.text),
        Renaming::Project(path) => session.rename_project(path, &prompt.text),
        Renaming::SendBack { run_id, step_id } => {
            session.act_on_step(run_id, step_id, StepAction::SendBack(prompt.text.clone()))
        }
        Renaming::NewProject(path) => session.add_project(path, Some(&prompt.text)),
    });
    match result {
        Some(Err(Refusal::Empty)) => {
            state.toast(tr!("请先输入内容。", "Type something first."), true)
        }
        Some(Err(refusal)) => state.toast(refusal.to_string(), true),
        _ => state.work.prompt = None,
    }
}

fn toggle_blame(state: &mut AppState) {
    state.work.blame = !state.work.blame;
    let on = state.work.blame;
    let Some(session) = state.session_mut() else {
        return;
    };
    let Some(preview) = session.files.preview.as_ref() else {
        return;
    };
    if !on {
        session.close_blame();
        return;
    }
    let path = preview.path.clone();
    let lines = preview
        .file
        .as_ref()
        .and_then(|file| match &file.content {
            arco_mobile_core::proto::rpc::FilePreviewContent::Text { text, .. } => {
                Some(text.lines().count() as u32)
            }
            _ => None,
        })
        .unwrap_or(1);
    session.load_blame(&path, lines);
}

fn report(state: &mut AppState, result: Option<Result<(), Refusal>>) {
    if let Some(Err(refusal)) = result {
        state.toast(refusal.to_string(), true);
    }
}

#[cfg(test)]
mod tests {
    use arco_mobile_core::{
        hosts::HostRecord, net::NetEvent, pairing::HostOrigin, proto::rpc::AppInfo,
        session::Session,
    };
    use serde_json::Value;

    use super::*;
    use crate::{screens::search, state::Active};

    /// The app connected to a host whose session is ready, with nothing sent yet.
    fn connected() -> AppState {
        let mut session = Session::new("device");
        session.on_net(NetEvent::Ready {
            info: AppInfo {
                relay_actions_v1: false,
                version: "1.1.5".into(),
                protocol_version: 1,
                platform: "windows".into(),
                hostname: "desk".into(),
                home_dir: "C:/Users/me".into(),
                data_dir: "C:/Users/me/.arco".into(),
                remote_client: true,
                content_connections: false,
                full_access: true,
            },
            device_id: None,
        });
        session.take_outbox();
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
        AppState {
            active: Some(Active { record, session }),
            ..Default::default()
        }
    }

    #[test]
    fn a_started_workflow_replaces_its_form() {
        use arco_mobile_core::{
            rpc::{ReplyKind, decode},
            workbench::WorkKind,
        };
        let answer = |state: &mut AppState, kind, body: Value| {
            let session = state.session_mut().unwrap();
            let id = session.take_outbox().pop().unwrap().id;
            let raw = serde_json::value::to_raw_value(&body).unwrap();
            let result = decode(ReplyKind::Work(kind), Some(&raw));
            session.on_net(NetEvent::Reply { id, result });
            apply_outcomes(state);
        };
        let template = serde_json::json!({ "id": "t", "name": "Nightly", "updatedAt": 2, "steps": [
            { "id": "a", "title": "Run", "kind": "agent", "prompt": "", "agentId": "codex" }
        ] });
        let mut state = connected();
        state.reset_to(Screen::Hosts);
        state.show(Screen::Workflows);
        state.session_mut().unwrap().projects.push(serde_json::from_value(serde_json::json!({
            "path": "/mine", "name": "Mine", "exists": true, "pinned": false, "hidden": false, "threadCount": 0
        })).unwrap());
        dispatch(&mut state, WorkAction::NewWorkflow);
        assert_eq!(state.work.workflow_form.project.as_deref(), Some("/mine"));
        answer(
            &mut state,
            WorkKind::WorkflowTemplates,
            serde_json::json!({ "templates": [template] }),
        );
        // The only one there is stands chosen.
        assert_eq!(state.work.workflow_form.template.as_deref(), Some("t"));
        dispatch(&mut state, WorkAction::StartWorkflow);
        answer(
            &mut state,
            WorkKind::Workflow,
            serde_json::json!({ "run": {
            "id": "r", "template": template, "cwd": "/mine", "task": null, "status": "running", "steps": [],
            "sendBacks": {}, "attention": [], "archived": false, "createdAt": 1, "updatedAt": 1
        } }),
        );
        assert_eq!(
            (state.screen, state.work.workflow.as_deref()),
            (Screen::Workflow, Some("r"))
        );
        assert!(state.go_back());
        assert_eq!(state.screen, Screen::Workflows);
        // An empty note sends nothing back.
        dispatch(
            &mut state,
            WorkAction::AskSendBack {
                run_id: "r".into(),
                step_id: "a".into(),
            },
        );
        dispatch(&mut state, WorkAction::PromptSave);
        assert!(has_overlay(&state) && state.session_mut().unwrap().take_outbox().is_empty());
    }

    /// A computer's tabs sit at its root, one in place of another; a screen opened from a tab
    /// is not one, and only a connected computer has tabs.
    #[test]
    fn tabs_replace_each_other_at_the_root_of_a_computer() {
        use crate::state::Tab;
        let mut state = connected();
        state.reset_to(Screen::Hosts);
        state.show(Tab::Sessions.screen());
        assert_eq!(state.tab(), Some(Tab::Sessions));
        assert_eq!(state.screen, Screen::Overview);
        assert!(state.go_back());
        assert_eq!(state.screen, Screen::Hosts);
        assert_eq!(state.tab(), None);
        state.show(Tab::Sessions.screen());
        assert_eq!(state.tab(), Some(Tab::Sessions));
        assert!(state.switch_tab(Tab::Projects));
        assert_eq!((state.screen, state.back.len()), (Screen::Projects, 1));
        assert!(state.switch_tab(Tab::Usage));
        assert_eq!(state.tab(), Some(Tab::Usage));
        // Usage opened from the settings is a page, not the tab.
        state.switch_tab(Tab::Sessions);
        state.show(Screen::Settings);
        state.show(Screen::Usage);
        assert_eq!(state.tab(), None);
        assert!(!state.switch_tab(Tab::Workflows));
        // Without a computer there are no tabs.
        state.active = None;
        state.reset_to(Screen::Hosts);
        state.show(Tab::Sessions.screen());
        assert_eq!(state.tab(), None);
    }

    /// The non-empty queries of the searches sent since the last look.
    fn searches(state: &mut AppState) -> Vec<String> {
        let outbox = state.session_mut().unwrap().take_outbox();
        outbox
            .into_iter()
            .map(|outgoing| serde_json::to_value(outgoing).unwrap())
            .filter(|frame| frame["method"] == "search.threads")
            .map(|frame| frame["params"]["query"].as_str().unwrap().to_owned())
            .filter(|query| !query.is_empty())
            .collect()
    }

    #[test]
    fn a_typing_pause_that_ends_after_leaving_the_search_sends_nothing() {
        let mut state = connected();
        dispatch(&mut state, WorkAction::OpenSearch(None));
        let opening = state.work.search_opened;
        assert!(search::is_open(&state, opening));
        // Back from the search before the pause ends: the screen drops what was typed.
        state.go_back();
        left(&mut state, Screen::Search);
        assert!(!search::is_open(&state, opening));
        // The clock runs on; a pause that still reaches the app searches nothing either.
        dispatch(&mut state, WorkAction::Search("parser".into()));
        assert!(searches(&mut state).is_empty());
        // Opened again, the old typing stays out and the new one searches.
        dispatch(&mut state, WorkAction::OpenSearch(None));
        assert!(!search::is_open(&state, opening));
        assert!(search::is_open(&state, state.work.search_opened));
        dispatch(&mut state, WorkAction::Search("parser".into()));
        assert_eq!(searches(&mut state), ["parser"]);
    }

    #[test]
    fn menus_and_renames_open_and_close_over_the_screen() {
        let mut state = AppState::default();
        assert!(!has_overlay(&state));
        dispatch(&mut state, WorkAction::ThreadMenu("t".into()));
        assert_eq!(state.work.menu, Some(Menu::Thread("t".into())));
        assert!(has_overlay(&state));
        dispatch(&mut state, WorkAction::RenameThread("t".into()));
        assert!(state.work.menu.is_none(), "renaming closes the menu");
        assert_eq!(
            state.work.prompt.as_ref().map(|prompt| &prompt.renaming),
            Some(&Renaming::Thread("t".into()))
        );
        dispatch(&mut state, WorkAction::CloseOverlay);
        assert!(!has_overlay(&state));
        dispatch(&mut state, WorkAction::AskDelete("t".into()));
        assert!(matches!(
            state.confirm,
            Some(Confirm::Work(WorkConfirm::DeleteThread { ref thread_id, .. })) if thread_id == "t"
        ));
    }
}
