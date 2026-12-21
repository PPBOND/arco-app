//! What the screens of search, conversation and project management, the archived list, the
//! folder picker, Git history and settings ask for, and how the app carries it out. The app
//! shell forwards [`AppAction::Work`](crate::state::AppAction::Work) here.

use std::path::Path;

use arco_mobile_core::{
    i18n,
    session::{Refusal, Session},
    tr, trf,
};

use crate::{
    platform,
    state::{AppState, Confirm, Screen},
};

/// What one of these screens asked for.
#[derive(Debug, Clone)]
pub enum WorkAction {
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
    OpenWorkflows(String),
    RefreshWorkflows,
    MoreWorkflows,
    ShowWorkflow(Option<String>),
    OpenWorkflowThread(String),
    WorkflowsTimedOut(u64),
    MoreArchived,
    OpenSettings,
    SetLanguage(Language),
    SetAppearance(Appearance),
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
    /// Every agent's sign-in and rate limits.
    OpenUsage,
    /// The tokens, context, output speed and limits of the open conversation.
    OpenThreadUsage,
    /// Detects the agents again, which reads their limits anew (`agents.refresh`).
    RefreshUsage,
}

/// A question about one of these actions, asked before it runs.
#[derive(Debug, Clone, PartialEq)]
pub enum WorkConfirm {
    DeleteThread { thread_id: String, title: String },
    HideProject { path: String, name: String },
    ArchiveProject { path: String, name: String },
}

/// The interface language the user chose; `System` follows the phone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    System,
    Chinese,
    English,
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
    Thread(String),
    Project(String),
    Workflows {
        project: String,
        run: Option<String>,
    },
}

/// What the rename field renames.
#[derive(Debug, Clone, PartialEq)]
pub enum Renaming {
    Thread(String),
    Project(String),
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
    /// The language the interface speaks.
    pub language: Language,
    pub appearance: Appearance,
    /// The language this run last saved to `prefs.json`; `None` before the first save. After a
    /// failed save it differs from `language`, so choosing that language again saves it again.
    pub saved_language: Option<Language>,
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
        _ => (false, false, false),
    }
}

pub fn dispatch(state: &mut AppState, action: WorkAction, data_dir: Option<&Path>) {
    match action {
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
        WorkAction::CloseOverlay => {
            if matches!(state.work.menu, Some(Menu::Workflows { .. }))
                && let Some(session) = state.session_mut()
            {
                session.close_workflows();
            }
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
        WorkAction::OpenWorkflows(project) => {
            if let Some(session) = state.session_mut() {
                session.show_workflows(&project);
                state.work.menu = Some(Menu::Workflows { project, run: None });
            }
        }
        WorkAction::RefreshWorkflows => {
            if matches!(state.work.menu, Some(Menu::Workflows { run: None, .. }))
                && let Some(session) = state.session_mut()
            {
                session.refresh_workflows();
            }
        }
        WorkAction::MoreWorkflows => {
            if matches!(state.work.menu, Some(Menu::Workflows { run: None, .. }))
                && let Some(session) = state.session_mut()
            {
                session.more_workflows();
            }
        }
        WorkAction::ShowWorkflow(run) => {
            let listed = run.as_ref().is_none_or(|run| {
                state.session().is_some_and(|session| {
                    let view = &session.workbench.workflows;
                    view.request.is_none() && view.runs.iter().any(|entry| entry.id == *run)
                })
            });
            if listed && let Some(Menu::Workflows { run: visible, .. }) = &mut state.work.menu {
                *visible = run;
            }
        }
        WorkAction::OpenWorkflowThread(thread_id) => open_workflow_thread(state, &thread_id),
        WorkAction::WorkflowsTimedOut(id) => {
            if matches!(state.work.menu, Some(Menu::Workflows { .. }))
                && let Some(session) = state.session_mut()
            {
                session.workflows_timed_out(id);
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
        WorkAction::SetAppearance(mode) => {
            state.work.appearance = mode;
            if let Some(dir) = data_dir
                && let Err(error) = save_preference(dir, "appearance", mode.key())
            {
                state.toast(trf!(
                    "外观已切换，但没能保存：{error}",
                    "Appearance changed but could not be saved: {error}"
                ), true);
            }
        }
        WorkAction::SetLanguage(language) => set_language(state, language, data_dir),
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
        WorkAction::OpenUsage => state.show(Screen::Usage),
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
        }
    }
}

/// Runs a confirmed question.
pub fn confirmed(state: &mut AppState, confirm: WorkConfirm) {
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
        WorkConfirm::HideProject { path, .. } => session.hide_project(&path, true),
        WorkConfirm::ArchiveProject { path, .. } => session.archive_project_threads(&path),
    });
    if leave && matches!(result, Some(Ok(()))) {
        state.go_back();
    }
    report(state, result);
}

/// The question and the button that confirms it.
pub fn confirm_text(confirm: &WorkConfirm) -> (String, &'static str) {
    match confirm {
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
    }
}

/// Leaving one of these screens: a search still running on the host stops, and the blame of a
/// preview goes with the preview.
pub fn left(state: &mut AppState, screen: Screen) {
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
        Screen::Folders => (
            tr!("选择工作文件夹", "Choose the folder").to_owned(),
            project(session.and_then(|s| s.workbench.folders.shown_path())),
        ),
        Screen::Usage => (tr!("用量", "Usage").to_owned(), host),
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

fn open_workflow_thread(state: &mut AppState, thread_id: &str) {
    let Some(Menu::Workflows { project, run: Some(run) }) = state.work.menu.as_ref() else {
        return;
    };
    let allowed = state.session().is_some_and(|session| {
        let view = &session.workbench.workflows;
        view.project.as_ref() == Some(project)
            && view.runs.iter().any(|entry| {
                entry.id == *run
                    && entry.steps.iter().any(|step| step.thread_id.as_deref() == Some(thread_id))
            })
    });
    if allowed && let Some(session) = state.session_mut() {
        session.close_workflows();
        session.open_thread(thread_id);
        state.work.menu = None;
        state.picker = None;
        state.expanded = Default::default();
        state.show(Screen::Chat);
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
    });
    match result {
        Some(Err(Refusal::Empty)) => state.toast(tr!("请先输入名称。", "Type a name first."), true),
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

// --- preferences ------------------------------------------------------------------------------

const PREFS_FILE: &str = "prefs.json";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Appearance {
    #[default]
    System,
    Light,
    Dark,
}

impl Appearance {
    fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
        }
    }

    pub fn resolve(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

pub fn load_appearance(dir: &Path) -> Appearance {
    match preferences(dir)["appearance"].as_str() {
        Some("light") => Appearance::Light,
        Some("dark") => Appearance::Dark,
        _ => Appearance::System,
    }
}

fn preferences(dir: &Path) -> serde_json::Value {
    std::fs::read(dir.join(PREFS_FILE))
        .ok()
        .and_then(|data| serde_json::from_slice(&data).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}))
}

/// The language saved in the data directory; `System` when none was chosen.
pub fn load_language(data_dir: &Path) -> Language {
    match preferences(data_dir)["language"].as_str() {
        Some("zh") => Language::Chinese,
        Some("en") => Language::English,
        _ => Language::System,
    }
}

/// Speaks `language` from now on. `System` follows the phone's preferred language.
pub fn apply_language(language: Language) {
    i18n::set_english(is_english_for(language, platform::preferred_language));
}

/// Whether `language` speaks English. Only `System` asks the phone for its preferred language:
/// Chinese, or English when the phone prefers another one, like the Kotlin and Swift apps.
fn is_english_for(language: Language, preferred: impl FnOnce() -> Option<String>) -> bool {
    match language {
        Language::Chinese => false,
        Language::English => true,
        Language::System => preferred().is_some_and(|tag| i18n::tag_is_english(&tag)),
    }
}

fn set_language(state: &mut AppState, language: Language, data_dir: Option<&Path>) {
    if state.work.language != language {
        apply_language(language);
        state.work.language = language;
    }
    // Choosing again retries a save that failed; the file still holds the last saved choice.
    if state.work.saved_language == Some(language) {
        return;
    }
    let saved = data_dir.map_or(Ok(()), |dir| save_language(dir, language));
    match saved {
        Ok(()) => state.work.saved_language = Some(language),
        Err(error) => state.toast(
            trf!(
                "语言已切换，但没能保存：{error}",
                "The language changed but could not be saved: {error}"
            ),
            true,
        ),
    }
}

fn save_language(data_dir: &Path, language: Language) -> std::io::Result<()> {
    let value = match language {
        Language::System => "system",
        Language::Chinese => "zh",
        Language::English => "en",
    };
    save_preference(data_dir, "language", value)
}

fn save_preference(data_dir: &Path, key: &str, value: &str) -> std::io::Result<()> {
    let mut prefs = preferences(data_dir);
    prefs[key] = serde_json::Value::from(value);
    let text = prefs.to_string();
    let path = data_dir.join(PREFS_FILE);
    let temporary = data_dir.join(format!("{PREFS_FILE}.tmp"));
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, &path)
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
    fn workflow_progress_opens_only_a_thread_linked_to_the_selected_run() {
        use arco_mobile_core::{
            rpc::{ReplyKind, decode},
            workbench::WorkKind,
        };
        let mut state = connected();
        state.reset_to(Screen::Projects);
        let session = state.session_mut().unwrap();
        session.projects.push(serde_json::from_value(serde_json::json!({
            "path": "/mine", "name": "Mine", "exists": true, "pinned": false,
            "hidden": false, "threadCount": 0
        })).unwrap());
        dispatch(&mut state, WorkAction::ProjectMenu("/mine".into()), None);
        assert!(state.session_mut().unwrap().take_outbox().is_empty());

        dispatch(&mut state, WorkAction::OpenWorkflows("/mine".into()), None);
        let session = state.session_mut().unwrap();
        let request = session.take_outbox().pop().unwrap();
        let raw = serde_json::value::to_raw_value(&serde_json::json!({
            "runs": [{
                "id": "run", "cwd": "/mine", "status": "running",
                "template": {"name": "Test", "steps": [{"id": "step", "title": "Run checks"}]},
                "steps": [{"stepId": "step", "status": "running", "threadId": "linked"}]
            }]
        })).unwrap();
        session.on_net(NetEvent::Reply {
            id: request.id,
            result: decode(ReplyKind::Work(WorkKind::Workflows), Some(&raw)),
        });
        dispatch(&mut state, WorkAction::RefreshWorkflows, None);
        let session = state.session_mut().unwrap();
        let refresh = session.take_outbox().pop().unwrap();
        dispatch(&mut state, WorkAction::ShowWorkflow(Some("run".into())), None);
        assert!(matches!(state.work.menu, Some(Menu::Workflows { run: None, .. })));
        let empty = serde_json::value::to_raw_value(&serde_json::json!({"runs": []})).unwrap();
        let session = state.session_mut().unwrap();
        session.on_net(NetEvent::Reply {
            id: refresh.id,
            result: decode(ReplyKind::Work(WorkKind::Workflows), Some(&empty)),
        });
        dispatch(&mut state, WorkAction::RefreshWorkflows, None);
        let session = state.session_mut().unwrap();
        let refresh = session.take_outbox().pop().unwrap();
        session.on_net(NetEvent::Reply {
            id: refresh.id,
            result: decode(ReplyKind::Work(WorkKind::Workflows), Some(&raw)),
        });
        dispatch(&mut state, WorkAction::ShowWorkflow(Some("run".into())), None);
        dispatch(&mut state, WorkAction::OpenWorkflowThread("other".into()), None);
        assert_eq!(state.screen, Screen::Projects);
        assert!(state.session_mut().unwrap().take_outbox().is_empty());

        dispatch(&mut state, WorkAction::OpenWorkflowThread("linked".into()), None);
        assert_eq!(state.screen, Screen::Chat);
        assert!(state.work.menu.is_none());
        let session = state.session_mut().unwrap();
        assert!(session.workbench.workflows.project.is_none());
        let requests: Vec<Value> = session
            .take_outbox()
            .iter()
            .map(|request| serde_json::to_value(request).unwrap())
            .collect();
        assert!(requests.iter().any(|request| {
            request["method"] == "threads.open" && request["params"]["threadId"] == "linked"
        }));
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
        assert!(!state.switch_tab(Tab::Archived));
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
        dispatch(&mut state, WorkAction::OpenSearch(None), None);
        let opening = state.work.search_opened;
        assert!(search::is_open(&state, opening));
        // Back from the search before the pause ends: the screen drops what was typed.
        state.go_back();
        left(&mut state, Screen::Search);
        assert!(!search::is_open(&state, opening));
        // The clock runs on; a pause that still reaches the app searches nothing either.
        dispatch(&mut state, WorkAction::Search("parser".into()), None);
        assert!(searches(&mut state).is_empty());
        // Opened again, the old typing stays out and the new one searches.
        dispatch(&mut state, WorkAction::OpenSearch(None), None);
        assert!(!search::is_open(&state, opening));
        assert!(search::is_open(&state, state.work.search_opened));
        dispatch(&mut state, WorkAction::Search("parser".into()), None);
        assert_eq!(searches(&mut state), ["parser"]);
    }

    #[test]
    fn appearance_and_language_survive_independent_changes() {
        let dir = std::env::temp_dir().join(format!("arco-appearance-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut state = AppState::default();
        for text in ["[]", "broken", r#"{"appearance":"unknown"}"#] {
            std::fs::write(dir.join(PREFS_FILE), text).unwrap();
            assert_eq!(load_appearance(&dir), Appearance::System);
        }
        for mode in [Appearance::Dark, Appearance::Light, Appearance::System] {
            save_language(&dir, Language::English).unwrap();
            dispatch(&mut state, WorkAction::SetAppearance(mode), Some(&dir));
            assert_eq!(load_language(&dir), Language::English);
            save_language(&dir, Language::Chinese).unwrap();
            assert_eq!(load_appearance(&dir), mode);
            assert_eq!(state.work.appearance, mode);
            for dark in [true, false] {
                assert_eq!(mode.resolve(dark), mode == Appearance::Dark || (mode == Appearance::System && dark));
            }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn the_language_choice_survives_a_restart() {
        let dir = std::env::temp_dir().join(format!("arco-prefs-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        assert_eq!(load_language(&dir), Language::System);
        save_language(&dir, Language::English).unwrap();
        assert_eq!(load_language(&dir), Language::English);
        save_language(&dir, Language::Chinese).unwrap();
        assert_eq!(load_language(&dir), Language::Chinese);
        save_language(&dir, Language::System).unwrap();
        assert_eq!(load_language(&dir), Language::System);
        std::fs::write(dir.join(PREFS_FILE), "not json").unwrap();
        assert_eq!(load_language(&dir), Language::System);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn an_unknown_saved_language_follows_the_system() {
        let dir = std::env::temp_dir().join(format!("arco-prefs-unknown-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for text in [r#"{"language":"fr"}"#, r#"{"language":7}"#, "{}", "[]", ""] {
            std::fs::write(dir.join(PREFS_FILE), text).unwrap();
            assert_eq!(load_language(&dir), Language::System, "{text}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_language_that_could_not_be_saved_is_saved_when_chosen_again() {
        let dir = std::env::temp_dir().join(format!("arco-prefs-retry-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let old = r#"{"language":"system"}"#;
        std::fs::write(dir.join(PREFS_FILE), old).unwrap();
        // A folder where the temporary file goes makes the save fail.
        let blocker = dir.join(format!("{PREFS_FILE}.tmp"));
        std::fs::create_dir_all(&blocker).unwrap();
        // Chinese only: tests share the interface language and expect Chinese text.
        let mut state = AppState::default();
        dispatch(
            &mut state,
            WorkAction::SetLanguage(Language::Chinese),
            Some(&dir),
        );
        assert_eq!(state.work.language, Language::Chinese, "it applies at once");
        assert!(state.toast.as_ref().is_some_and(|toast| toast.error));
        assert_eq!(
            std::fs::read_to_string(dir.join(PREFS_FILE)).unwrap(),
            old,
            "the old file stays"
        );
        assert_eq!(load_language(&dir), Language::System);

        // Once saving works again, the same choice saves it.
        std::fs::remove_dir(&blocker).unwrap();
        state.toast = None;
        dispatch(
            &mut state,
            WorkAction::SetLanguage(Language::Chinese),
            Some(&dir),
        );
        assert!(state.toast.is_none());
        assert_eq!(load_language(&dir), Language::Chinese);
        // Saved, the same choice writes nothing more.
        std::fs::remove_file(dir.join(PREFS_FILE)).unwrap();
        dispatch(
            &mut state,
            WorkAction::SetLanguage(Language::Chinese),
            Some(&dir),
        );
        assert!(!dir.join(PREFS_FILE).exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn each_language_mode_speaks_its_language() {
        fn unasked() -> Option<String> {
            panic!("asked the phone")
        }
        // A chosen language never asks the phone.
        assert!(!is_english_for(Language::Chinese, unasked));
        assert!(is_english_for(Language::English, unasked));
        // The system mode follows the phone: Chinese, or English for any other language.
        let system = |tag: Option<&str>| is_english_for(Language::System, || tag.map(Into::into));
        assert!(system(Some("en-US")));
        assert!(system(Some("de_DE.UTF-8")));
        assert!(!system(Some("zh-Hans-CN")));
        assert!(!system(None));
    }

    #[test]
    fn menus_and_renames_open_and_close_over_the_screen() {
        let mut state = AppState::default();
        assert!(!has_overlay(&state));
        dispatch(&mut state, WorkAction::ThreadMenu("t".into()), None);
        assert_eq!(state.work.menu, Some(Menu::Thread("t".into())));
        assert!(has_overlay(&state));
        dispatch(&mut state, WorkAction::RenameThread("t".into()), None);
        assert!(state.work.menu.is_none(), "renaming closes the menu");
        assert_eq!(
            state.work.prompt.as_ref().map(|prompt| &prompt.renaming),
            Some(&Renaming::Thread("t".into()))
        );
        dispatch(&mut state, WorkAction::CloseOverlay, None);
        assert!(!has_overlay(&state));
        dispatch(&mut state, WorkAction::AskDelete("t".into()), None);
        assert!(matches!(
            state.confirm,
            Some(Confirm::Work(WorkConfirm::DeleteThread { ref thread_id, .. })) if thread_id == "t"
        ));
    }
}
