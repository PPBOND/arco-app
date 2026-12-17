//! What the screens of search, conversation and project management, the archived list, the
//! folder picker, Git history and settings ask for, and how the app carries it out. The app
//! shell forwards [`AppAction::Work`](crate::state::AppAction::Work) here.

use std::path::Path;

use arco_mobile_core::{i18n, session::Refusal, tr, trf};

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
    MoreArchived,
    OpenSettings,
    SetLanguage(Language),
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
    pub language: Language,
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
            if let Some(session) = state.session_mut() {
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
            project(session.and_then(|s| s.workbench.folders.path.as_deref())),
        ),
        _ => (String::new(), String::new()),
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

// --- language ------------------------------------------------------------------------------

const PREFS_FILE: &str = "prefs.json";

/// The language saved in the data directory; `System` when none was chosen.
pub fn load_language(data_dir: &Path) -> Language {
    let text = std::fs::read_to_string(data_dir.join(PREFS_FILE)).unwrap_or_default();
    let value: serde_json::Value = serde_json::from_str(&text).unwrap_or_default();
    match value["language"].as_str() {
        Some("zh") => Language::Chinese,
        Some("en") => Language::English,
        _ => Language::System,
    }
}

/// Speaks `language` from now on. `System` follows the phone's preferred language.
pub fn apply_language(language: Language) {
    let english = match language {
        Language::Chinese => false,
        Language::English => true,
        Language::System => {
            platform::preferred_language().is_some_and(|tag| i18n::tag_is_english(&tag))
        }
    };
    i18n::set_english(english);
}

fn set_language(state: &mut AppState, language: Language, data_dir: Option<&Path>) {
    if state.work.language == language {
        return;
    }
    apply_language(language);
    state.work.language = language;
    let saved = data_dir.map_or(Ok(()), |dir| save_language(dir, language));
    if let Err(error) = saved {
        state.toast(
            trf!(
                "语言已切换，但没能保存：{error}",
                "The language changed but could not be saved: {error}"
            ),
            true,
        );
    }
}

fn save_language(data_dir: &Path, language: Language) -> std::io::Result<()> {
    let value = match language {
        Language::System => "system",
        Language::Chinese => "zh",
        Language::English => "en",
    };
    let text = serde_json::json!({ "language": value }).to_string();
    let path = data_dir.join(PREFS_FILE);
    let temporary = data_dir.join(format!("{PREFS_FILE}.tmp"));
    std::fs::write(&temporary, text)?;
    std::fs::rename(&temporary, &path)
}

#[cfg(test)]
mod tests {
    use super::*;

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
