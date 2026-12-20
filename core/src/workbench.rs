//! What the phone shows besides the conversation: search, the archived conversations, the
//! folders a new conversation can start in, a project's Git history and this phone's own
//! pairing on the host. [`Session`](crate::session::Session) sends the requests; this module
//! keeps their answers and decodes them on the connection thread.

use std::collections::{HashMap, HashSet};

use arco_proto::{
    Project, ThreadSummary,
    rpc::{
        FsEntry, FsListResult, GitBlameRange, GitBlameResult, GitBranchesResult,
        GitCommitDiffResult, GitCommitResult, GitCommitSummary, GitLogResult, ProjectArchiveResult,
        RemoteDevice, SearchHit, SearchResult, WorktreesResult,
    },
};
use serde::de::DeserializeOwned;
use serde_json::{Value, value::RawValue};

use crate::rpc::{Failure, Reply};

/// Hits a search of every project asks for.
pub const SEARCH_LIMIT: u32 = 50;
/// Hits a search inside one project asks for. The host cannot narrow a search to a project, so
/// the phone keeps that project's hits out of a longer list.
pub const SCOPED_SEARCH_LIMIT: u32 = 200;
/// Conversations one page of the archived list reads, archived or not: `threads.list` has no
/// filter for archived ones only.
pub const ARCHIVED_PAGE: u32 = 200;
/// Pages the archived list reads on its own while it has found fewer than [`ARCHIVED_SCREEN`].
pub const ARCHIVED_AUTO_PAGES: u32 = 5;
pub const ARCHIVED_SCREEN: usize = 30;
/// Commits one page of the history asks for.
pub const LOG_PAGE: u32 = 100;
/// Lines one blame request covers, the most the host returns.
pub const BLAME_LINES: u32 = 2_000;
/// Workflow runs in one explicitly requested page.
pub const WORKFLOW_PAGE: usize = 10;

/// The result type of a request this module answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkKind {
    Search,
    Project,
    ArchiveProject,
    Workflows,
    Folders,
    Worktrees,
    Branches,
    GitLog,
    Commit,
    CommitDiff,
    Blame,
}

#[derive(Debug, Clone)]
pub enum WorkReply {
    Search(Vec<SearchHit>),
    Project(Box<Project>),
    /// How many conversations `projects.archiveThreads` archived.
    ArchivedProject(u32),
    Workflows(WorkflowPage),
    Folders(FsListResult),
    Worktrees(WorktreesResult),
    Branches(GitBranchesResult),
    GitLog(GitLogResult),
    Commit(Box<GitCommitResult>),
    CommitDiff(Box<GitCommitDiffResult>),
    Blame(Box<GitBlameResult>),
}

/// Parses a successful result into the type `kind` names.
pub fn decode(kind: WorkKind, raw: Option<&RawValue>) -> Result<WorkReply, Failure> {
    fn parse<T: DeserializeOwned>(raw: Option<&RawValue>) -> Result<T, Failure> {
        let text = raw.map_or("{}", RawValue::get);
        serde_json::from_str(text).map_err(|error| Failure::Malformed(error.to_string()))
    }
    Ok(match kind {
        WorkKind::Search => WorkReply::Search(parse::<SearchResult>(raw)?.hits),
        WorkKind::Project => WorkReply::Project(Box::new(parse(raw)?)),
        WorkKind::ArchiveProject => {
            WorkReply::ArchivedProject(parse::<ProjectArchiveResult>(raw)?.archived_count)
        }
        WorkKind::Workflows => WorkReply::Workflows(WorkflowPage::read(&parse(raw)?)?),
        WorkKind::Folders => WorkReply::Folders(parse(raw)?),
        WorkKind::Worktrees => WorkReply::Worktrees(parse(raw)?),
        WorkKind::Branches => WorkReply::Branches(parse(raw)?),
        WorkKind::GitLog => WorkReply::GitLog(parse(raw)?),
        WorkKind::Commit => WorkReply::Commit(Box::new(parse(raw)?)),
        WorkKind::CommitDiff => WorkReply::CommitDiff(Box::new(parse(raw)?)),
        WorkKind::Blame => WorkReply::Blame(Box::new(parse(raw)?)),
    })
}

/// Everything this module keeps for one connected host.
#[derive(Debug, Clone, Default)]
pub struct Workbench {
    pub search: Search,
    pub archived: Archived,
    pub workflows: Workflows,
    pub folders: Folders,
    pub git: Git,
    pub device: Device,
    /// Conversations with a rename, pin, archive or delete in flight. Another change to the same
    /// conversation waits for the answer.
    pub changing: HashSet<String>,
    /// Projects with a change in flight, by path.
    pub changing_projects: HashSet<String>,
    /// Removed conversations, each with the first request ID sent after its removal arrived.
    /// Answers to earlier requests may list it from before the removal.
    pub(crate) removals: HashMap<String, u64>,
    /// Deletions this phone asked for that a removal event settled before their answer came.
    pub(crate) settled_deletes: HashSet<String>,
}

impl Workbench {
    /// Forgets removal marks no request still waiting was sent before: `oldest` is the ID of
    /// the oldest request still waiting, or the next ID when none is.
    pub(crate) fn prune_removals(&mut self, oldest: u64) {
        self.removals.retain(|_, after| oldest < *after);
    }

    /// Takes the conversations removed after request `id` was sent out of its answer, so a list
    /// or summary the host made before a removal cannot bring one back. A summary of such a
    /// conversation answers as empty.
    pub(crate) fn strip_removed(&self, id: u64, reply: Reply) -> Reply {
        if self.removals.is_empty() {
            return reply;
        }
        let gone = |thread_id: &String| {
            self.removals
                .get(thread_id)
                .is_some_and(|after| id < *after)
        };
        match reply {
            Reply::ThreadsList(mut page) => {
                page.threads.retain(|thread| !gone(&thread.id));
                Reply::ThreadsList(page)
            }
            Reply::Thread(result) if gone(&result.thread.id) => Reply::Empty,
            Reply::Work(mut work) => {
                if let WorkReply::Search(hits) = work.as_mut() {
                    hits.retain(|hit| !gone(&hit.thread.id));
                }
                Reply::Work(work)
            }
            reply => reply,
        }
    }

    /// A conversation the host changed: search hits and the archived list show it as it is now.
    pub(crate) fn upserted(&mut self, summary: &ThreadSummary) {
        for hit in &mut self.search.hits {
            if hit.thread.id == summary.id {
                hit.thread = summary.clone();
            }
        }
        self.archived.upserted(summary);
    }

    /// Conversations the host deleted.
    pub(crate) fn removed(&mut self, ids: &[String]) {
        self.search.hits.retain(|hit| !ids.contains(&hit.thread.id));
        self.archived
            .threads
            .retain(|thread| !ids.contains(&thread.id));
    }

    /// The newest copy of a conversation this module lists.
    pub fn summary(&self, thread_id: &str) -> Option<&ThreadSummary> {
        self.search
            .hits
            .iter()
            .map(|hit| &hit.thread)
            .chain(&self.archived.threads)
            .find(|thread| thread.id == thread_id)
    }
}

// --- search ------------------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Search {
    /// The text the hits answer, trimmed. Empty: no search.
    pub query: String,
    /// Only conversations in this project, when the search started on its page.
    pub project: Option<String>,
    pub hits: Vec<SearchHit>,
    pub loading: bool,
    pub error: Option<String>,
    pub(crate) generation: u64,
}

impl Search {
    /// The hits to list: those of the project when the search is narrowed to one.
    pub fn shown(&self) -> impl Iterator<Item = &SearchHit> {
        self.hits.iter().filter(|hit| {
            self.project
                .as_deref()
                .is_none_or(|project| hit.thread.cwd.as_deref() == Some(project))
        })
    }
}

/// One run of a search snippet. `marked` runs matched the query.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub marked: bool,
}

/// The host's snippet as plain runs. The host wraps matches in `<mark>` and escapes only `&`,
/// `<` and `>`, so the three entities go back to their characters and nothing else is markup.
pub fn snippet_runs(snippet: &str) -> Vec<Run> {
    let mut runs: Vec<Run> = Vec::new();
    let mut marked = false;
    let mut rest = snippet;
    while !rest.is_empty() {
        let (tag, close) = if marked {
            ("</mark>", false)
        } else {
            ("<mark>", true)
        };
        let (text, next) = match rest.find(tag) {
            Some(at) => (&rest[..at], Some(&rest[at + tag.len()..])),
            None => (rest, None),
        };
        let text = unescape(text);
        if !text.is_empty() {
            match runs.last_mut() {
                Some(last) if last.marked == marked => last.text.push_str(&text),
                _ => runs.push(Run { text, marked }),
            }
        }
        match next {
            Some(next) => {
                rest = next;
                marked = close;
            }
            None => break,
        }
    }
    runs
}

fn unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

// --- archived conversations --------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Archived {
    /// Only this project's archived conversations, when the list opened from its page.
    pub project: Option<String>,
    /// Newest first.
    pub threads: Vec<ThreadSummary>,
    pub next_cursor: Option<String>,
    pub loading: bool,
    /// The first page arrived.
    pub loaded: bool,
    pub error: Option<String>,
    /// Pages read on their own since the user last asked for more.
    pub(crate) pages: u32,
    pub(crate) generation: u64,
}

impl Archived {
    /// More pages wait on the host.
    pub fn has_more(&self) -> bool {
        self.next_cursor.is_some()
    }

    /// A root conversation the user archived, in the project the list shows.
    pub(crate) fn belongs(&self, thread: &ThreadSummary) -> bool {
        thread.archived
            && thread.parent.is_none()
            && !thread.internal
            && self
                .project
                .as_deref()
                .is_none_or(|project| thread.cwd.as_deref() == Some(project))
    }

    /// Adds the archived conversations of a page the list does not show yet, newest first.
    pub(crate) fn add_page(&mut self, threads: Vec<ThreadSummary>) {
        let known: HashSet<String> = self.threads.iter().map(|t| t.id.clone()).collect();
        let fresh = threads
            .into_iter()
            .filter(|thread| self.belongs(thread) && !known.contains(&thread.id));
        self.threads.extend(fresh.collect::<Vec<_>>());
        self.threads
            .sort_by_key(|thread| std::cmp::Reverse(thread.updated_at));
    }

    /// A conversation archived or restored anywhere: listed while archived, gone otherwise.
    fn upserted(&mut self, summary: &ThreadSummary) {
        self.threads.retain(|thread| thread.id != summary.id);
        if self.loaded && self.belongs(summary) {
            self.add_page(vec![summary.clone()]);
        }
    }

    /// The list should read another page on its own: it found less than a screenful so far.
    pub(crate) fn wants_page(&self) -> bool {
        self.has_more() && self.threads.len() < ARCHIVED_SCREEN && self.pages < ARCHIVED_AUTO_PAGES
    }
}

// --- workflow progress -----------------------------------------------------------------------

/// One project's workflows while its progress sheet is open.
#[derive(Debug, Clone, Default)]
pub struct Workflows {
    pub project: Option<String>,
    pub runs: Vec<WorkflowRunView>,
    pub next_before: Option<String>,
    pub request: Option<u64>,
    pub error: Option<String>,
}

/// The fields the phone displays or uses to open a step's conversation. The optional host
/// reply is read from JSON until the shared protocol exports its workflow types.
#[derive(Debug, Clone)]
pub struct WorkflowRunView {
    pub id: String,
    project: String,
    pub title: String,
    pub status: String,
    pub steps: Vec<WorkflowStepView>,
}

#[derive(Debug, Clone)]
pub struct WorkflowStepView {
    pub title: String,
    pub status: String,
    pub thread_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct WorkflowPage {
    runs: Vec<WorkflowRunView>,
    next_before: Option<String>,
}

impl WorkflowPage {
    fn read(data: &Value) -> Result<Self, Failure> {
        let runs = data["runs"]
            .as_array()
            .ok_or_else(|| Failure::Malformed("workflows.list".into()))?;
        Ok(Self {
            runs: runs.iter().take(WORKFLOW_PAGE).filter_map(WorkflowRunView::read).collect(),
            next_before: nonempty(&data["nextBefore"]).map(str::to_owned),
        })
    }
}

impl WorkflowRunView {
    fn read(run: &Value) -> Option<Self> {
        const MAX_STEPS: usize = 50;
        let template = &run["template"];
        let states: HashMap<&str, &Value> = run["steps"]
            .as_array()?
            .iter()
            .take(MAX_STEPS)
            .filter_map(|state| Some((nonempty(&state["stepId"])?, state)))
            .collect();
        let steps = template["steps"]
            .as_array()?
            .iter()
            .take(MAX_STEPS)
            .filter_map(|step| {
                let step_id = nonempty(&step["id"])?;
                let state = states.get(step_id);
                Some(WorkflowStepView {
                    title: nonempty(&step["title"]).unwrap_or(step_id).to_owned(),
                    status: state.and_then(|state| nonempty(&state["status"])).unwrap_or_default().into(),
                    thread_id: state.and_then(|state| nonempty(&state["threadId"])).map(str::to_owned),
                })
            })
            .collect();
        Some(Self {
            id: nonempty(&run["id"])?.to_owned(),
            project: nonempty(&run["cwd"])?.to_owned(),
            title: nonempty(&template["name"])?.to_owned(),
            status: nonempty(&run["status"]).unwrap_or_default().into(),
            steps,
        })
    }
}

fn nonempty(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.trim().is_empty())
}

impl Workflows {
    pub(crate) fn add_page(&mut self, page: WorkflowPage, before: Option<&str>) {
        if before.is_none() {
            self.runs.clear();
        }
        let mut known: HashSet<String> = self.runs.iter().map(|run| run.id.clone()).collect();
        self.runs.extend(page.runs.into_iter().filter(|run| {
            self.project.as_deref() == Some(run.project.as_str()) && known.insert(run.id.clone())
        }));
        self.next_before = page.next_before.filter(|next| Some(next.as_str()) != before);
    }
}

// --- folders for a new conversation ------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Folders {
    /// The folder on screen, with its subfolders. A paired device only sees folders inside
    /// projects the host knows; `parent` is missing at a project's root.
    pub listing: Option<FsListResult>,
    /// The folder asked for, until its listing arrives.
    pub path: Option<String>,
    pub loading: bool,
    pub error: Option<String>,
    /// The Git worktrees of the repository the picker opened in.
    pub worktrees: Option<WorktreesResult>,
    pub(crate) generation: u64,
    /// Counts the openings of the picker; the worktrees answer belongs to one.
    pub(crate) opened: u64,
}

impl Folders {
    /// The folder on screen: the last listing, or the folder asked for until one arrives. A
    /// folder the host refused leaves the last listing on screen.
    pub fn shown_path(&self) -> Option<&str> {
        self.listing
            .as_ref()
            .map(|listing| listing.path.as_str())
            .or(self.path.as_deref())
    }

    /// The subfolders of the folder on screen, without Git's own `.git`.
    pub fn folders(&self) -> impl Iterator<Item = &FsEntry> {
        self.listing
            .iter()
            .flat_map(|listing| &listing.entries)
            .filter(|entry| entry.is_dir && entry.name != ".git")
    }
}

// --- Git history -------------------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Git {
    /// The checkout the views read.
    pub cwd: Option<String>,
    pub log: GitLog,
    pub branches: Branches,
    pub commit: CommitView,
    pub diff: CommitDiff,
    pub blame: Blame,
}

#[derive(Debug, Clone, Default)]
pub struct GitLog {
    /// Commits of every branch and tag, not only those reachable from HEAD.
    pub all: bool,
    /// The host's snapshot the rows belong to. A new one means HEAD or a ref moved.
    pub snapshot: Option<String>,
    pub commits: Vec<GitCommitSummary>,
    /// Rows the host has walked so far.
    pub loaded: u32,
    /// The walk reached the end of history.
    pub complete: bool,
    /// The walk stopped at the host's row limit.
    pub truncated: bool,
    pub loading: bool,
    pub error: Option<String>,
    pub(crate) generation: u64,
}

impl GitLog {
    /// More rows can be asked for.
    pub fn has_more(&self) -> bool {
        self.error.is_none()
            && (!self.complete || (self.commits.len() as u64) < u64::from(self.loaded))
    }

    /// Adds a page that starts at `start`. A page from another snapshot replaces the rows when it
    /// starts at the top, and is otherwise dropped: the caller then reads from the top again.
    pub(crate) fn add_page(&mut self, page: GitLogResult) -> bool {
        let moved = self
            .snapshot
            .as_ref()
            .is_some_and(|known| *known != page.snapshot);
        if moved && page.start != 0 {
            self.commits.clear();
            self.snapshot = None;
            return false;
        }
        if moved || page.start == 0 {
            self.commits.clear();
        }
        if page.start as usize != self.commits.len() {
            return true;
        }
        self.snapshot = Some(page.snapshot);
        self.commits.extend(page.commits);
        self.loaded = page.loaded;
        self.complete = page.complete;
        self.truncated = page.truncated;
        true
    }
}

#[derive(Debug, Clone, Default)]
pub struct Branches {
    pub result: Option<GitBranchesResult>,
    pub loading: bool,
    pub error: Option<String>,
    pub(crate) generation: u64,
}

#[derive(Debug, Clone, Default)]
pub struct CommitView {
    /// The commit asked for: a full or short ID or a ref name.
    pub id: String,
    pub commit: Option<GitCommitResult>,
    pub loading: bool,
    pub error: Option<String>,
    pub(crate) generation: u64,
}

#[derive(Debug, Clone, Default)]
pub struct CommitDiff {
    /// The file of the open commit.
    pub path: String,
    pub diff: Option<GitCommitDiffResult>,
    pub loading: bool,
    pub error: Option<String>,
    pub(crate) generation: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Blame {
    /// The work tree file, relative to the checkout.
    pub path: String,
    pub blame: Option<GitBlameResult>,
    pub loading: bool,
    pub error: Option<String>,
    pub(crate) generation: u64,
}

impl Blame {
    /// The commit that last changed `line` (1-based), and whether the line starts its range.
    /// `None` for lines the answer does not cover; a range without a commit is not committed.
    pub fn line(&self, line: u32) -> Option<(Option<&GitCommitSummary>, bool)> {
        let blame = self.blame.as_ref()?;
        let index = blame
            .ranges
            .partition_point(|range| range.start_line + range.line_count <= line);
        let range: &GitBlameRange = blame.ranges.get(index)?;
        if line < range.start_line {
            return None;
        }
        let commit = range
            .commit
            .as_deref()
            .and_then(|id| blame.commits.iter().find(|commit| commit.id == id));
        Some((commit, line == range.start_line))
    }
}

/// The first seven characters of a commit ID, as Git prints it.
pub fn short_id(id: &str) -> &str {
    id.get(..7).unwrap_or(id)
}

// --- this phone on the host --------------------------------------------------------------------

#[derive(Debug, Clone, Default)]
pub struct Device {
    /// This phone as the host lists it. A paired device sees only itself in `remote.status`
    /// and can revoke only itself.
    pub device: Option<RemoteDevice>,
    pub loading: bool,
    pub error: Option<String>,
}

#[cfg(test)]
#[path = "workbench_tests.rs"]
mod tests;
