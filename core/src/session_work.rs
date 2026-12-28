//! The session's requests for search, conversation and project management, folder browsing,
//! Git history and this phone's pairing. A child of `session`, so these requests share its
//! outbox, its reply matching and its lists; the answers land in [`Workbench`].

use arco_proto::rpc::{
    FsListParams, GitBlameParams, GitCommitDiffParams, GitCommitParams, GitLogParams, GitLogScope,
    ProjectAddParams, ProjectUpdateParams, SearchParams, ThreadAcknowledgeFailureParams,
    ThreadSetDeletedParams, ThreadUpdateParams,
};

use super::*;
use crate::workbench::{
    ARCHIVED_PAGE, BLAME_LINES, Bulk, BulkChange, LOG_PAGE, SCOPED_SEARCH_LIMIT, SEARCH_LIMIT,
    WorkKind, WorkReply,
};

/// What a reply of this module answers.
#[derive(Debug, Clone)]
pub(super) enum WorkPending {
    Search {
        generation: u64,
    },
    Thread {
        thread_id: String,
        change: Change,
    },
    Archived {
        generation: u64,
    },
    Project {
        path: String,
        change: Change,
    },
    AddProject,
    Folders {
        generation: u64,
    },
    /// Belongs to one opening of the picker, whatever folder it shows since.
    Worktrees {
        opened: u64,
    },
    GitLog {
        generation: u64,
    },
    Branches {
        generation: u64,
    },
    Commit {
        generation: u64,
    },
    CommitDiff {
        generation: u64,
    },
    Blame {
        generation: u64,
    },
    Device,
}

/// A change to a conversation or a project, named in the notice when it fails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Change {
    Rename,
    Pin(bool),
    Archive(bool),
    Delete,
    Acknowledge,
    Hide(bool),
    ArchiveAll,
}

impl Change {
    fn failed(self, failure: &Failure) -> String {
        match self {
            Self::Rename => trf!("没能重命名：{failure}", "Could not rename: {failure}"),
            Self::Pin(true) => trf!("没能置顶：{failure}", "Could not pin: {failure}"),
            Self::Pin(false) => trf!("没能取消置顶：{failure}", "Could not unpin: {failure}"),
            Self::Archive(true) => trf!("没能归档：{failure}", "Could not archive: {failure}"),
            Self::Archive(false) => {
                trf!("没能取消归档：{failure}", "Could not restore: {failure}")
            }
            Self::Delete => trf!("没能删除：{failure}", "Could not delete: {failure}"),
            Self::Acknowledge => trf!(
                "没能标为已查看：{failure}",
                "Could not mark it as viewed: {failure}"
            ),
            Self::Hide(true) => trf!("没能隐藏项目：{failure}", "Could not hide: {failure}"),
            Self::Hide(false) => trf!(
                "没能取消隐藏项目：{failure}",
                "Could not show the project: {failure}"
            ),
            Self::ArchiveAll => trf!(
                "没能归档这个项目的闲置会话：{failure}",
                "Could not archive the project's idle conversations: {failure}"
            ),
        }
    }

    /// What the user is told once the host confirmed the change, if anything.
    fn done(self) -> Option<&'static str> {
        match self {
            Self::Archive(true) => Some(tr!(
                "已归档。可在“已归档会话”里恢复。",
                "Archived. Restore it from Archived conversations."
            )),
            Self::Archive(false) => Some(tr!("已恢复到会话列表。", "Restored to the list.")),
            Self::Delete => Some(tr!("已删除。", "Deleted.")),
            Self::Hide(true) => Some(tr!(
                "项目已隐藏，可在设置里重新显示。",
                "The project is hidden. Show it again in Settings."
            )),
            Self::Hide(false) => Some(tr!("项目已重新显示。", "The project is shown again.")),
            _ => None,
        }
    }
}

impl Session {
    fn work_request<P: Serialize>(
        &mut self,
        method: &str,
        params: &P,
        kind: ReplyKind,
        pending: WorkPending,
    ) {
        self.request(method, params, kind, Pending::Work(pending));
        self.touch();
    }

    fn work_reply(kind: WorkKind) -> ReplyKind {
        ReplyKind::Work(kind)
    }

    // --- search --------------------------------------------------------------------------

    /// Searches conversation titles and messages as the user types. Each request supersedes
    /// the previous one on the host (`interactive`); an empty query cancels it there.
    /// `project` keeps only that project's hits.
    pub fn search_threads(&mut self, query: &str, project: Option<String>) {
        let query = query.trim().to_owned();
        let search = &mut self.workbench.search;
        let unchanged = search.query == query && search.project == project;
        if unchanged && search.error.is_none() && (search.loading || !query.is_empty()) {
            return;
        }
        let was_searching = search.loading;
        search.generation += 1;
        search.query = query.clone();
        search.project = project;
        search.error = None;
        if query.is_empty() {
            search.hits.clear();
            search.loading = false;
            if was_searching && self.ready().is_ok() {
                self.cancel_search();
            }
            self.touch();
            return;
        }
        if self.ready().is_err() {
            self.workbench.search.loading = false;
            self.workbench.search.error = Some(Refusal::Offline.to_string());
            self.touch();
            return;
        }
        let limit = if self.workbench.search.project.is_some() {
            SCOPED_SEARCH_LIMIT
        } else {
            SEARCH_LIMIT
        };
        self.workbench.search.loading = true;
        let params = SearchParams {
            query,
            limit: Some(limit),
            include_hidden: None,
            include_internal: None,
            interactive: Some(true),
            titles_only: None,
        };
        let generation = self.workbench.search.generation;
        self.work_request(
            "search.threads",
            &params,
            Self::work_reply(WorkKind::Search),
            WorkPending::Search { generation },
        );
    }

    /// Leaves the search: forgets the hits and stops a search still running on the host.
    pub fn end_search(&mut self) {
        let searching = self.workbench.search.loading;
        // A late answer of the old search must not match the next one.
        self.workbench.search = crate::workbench::Search {
            generation: self.workbench.search.generation + 1,
            ..Default::default()
        };
        if searching && self.ready().is_ok() {
            self.cancel_search();
        }
        self.touch();
    }

    fn cancel_search(&mut self) {
        let params = SearchParams {
            query: String::new(),
            limit: None,
            include_hidden: None,
            include_internal: None,
            interactive: Some(true),
            titles_only: None,
        };
        // Its answer belongs to no search on screen.
        let generation = self.workbench.search.generation.wrapping_sub(1);
        self.work_request(
            "search.threads",
            &params,
            Self::work_reply(WorkKind::Search),
            WorkPending::Search { generation },
        );
    }

    // --- conversations -------------------------------------------------------------------

    /// The newest copy of a conversation any list on screen shows.
    pub fn find_summary(&self, thread_id: &str) -> Option<&ThreadSummary> {
        self.thread
            .as_ref()
            .filter(|thread| thread.id == thread_id)
            .and_then(|thread| thread.summary.as_ref())
            .or_else(|| self.list.threads.iter().find(|t| t.id == thread_id))
            .or_else(|| self.recent.iter().find(|t| t.id == thread_id))
            .or_else(|| self.active.iter().find(|t| t.id == thread_id))
            .or_else(|| self.workbench.summary(thread_id))
    }

    /// Renames a conversation in Arco's lists. The agent's own records keep their title.
    pub fn rename_thread(&mut self, thread_id: &str, title: &str) -> Result<(), Refusal> {
        let title = title.trim();
        if title.is_empty() {
            return Err(Refusal::Empty);
        }
        let params = ThreadUpdateParams {
            thread_id: thread_id.to_owned(),
            title: Some(title.to_owned()),
            archived: None,
            pinned: None,
        };
        self.update_thread(params, Change::Rename)
    }

    pub fn pin_thread(&mut self, thread_id: &str, pinned: bool) -> Result<(), Refusal> {
        let params = ThreadUpdateParams {
            thread_id: thread_id.to_owned(),
            title: None,
            archived: None,
            pinned: Some(pinned),
        };
        self.update_thread(params, Change::Pin(pinned))
    }

    /// Archives a conversation, or restores it to the lists. New activity restores it on its
    /// own on the host.
    pub fn archive_thread(&mut self, thread_id: &str, archived: bool) -> Result<(), Refusal> {
        let params = ThreadUpdateParams {
            thread_id: thread_id.to_owned(),
            title: None,
            archived: Some(archived),
            pinned: None,
        };
        self.update_thread(params, Change::Archive(archived))
    }

    fn update_thread(&mut self, params: ThreadUpdateParams, change: Change) -> Result<(), Refusal> {
        self.ready()?;
        if !self.workbench.changing.insert(params.thread_id.clone()) {
            return Err(Refusal::Busy);
        }
        let pending = WorkPending::Thread {
            thread_id: params.thread_id.clone(),
            change,
        };
        self.work_request("threads.update", &params, ReplyKind::Thread, pending);
        Ok(())
    }

    /// Removes a conversation from Arco's lists and search. The host keeps its records and
    /// files, and refuses while a turn runs or waits.
    pub fn delete_thread(&mut self, thread_id: &str) -> Result<(), Refusal> {
        self.ready()?;
        if !self.workbench.changing.insert(thread_id.to_owned()) {
            return Err(Refusal::Busy);
        }
        let params = ThreadSetDeletedParams {
            thread_id: thread_id.to_owned(),
            deleted: true,
            purge: None,
            force: None,
        };
        let pending = WorkPending::Thread {
            thread_id: thread_id.to_owned(),
            change: Change::Delete,
        };
        self.work_request("threads.setDeleted", &params, ReplyKind::Empty, pending);
        Ok(())
    }

    /// Clears the failure reminder of a conversation, if the failure shown is still its latest.
    pub fn acknowledge_failure(&mut self, thread_id: &str) -> Result<(), Refusal> {
        self.ready()?;
        let failure_id = self
            .find_summary(thread_id)
            .and_then(|summary| summary.unseen_failure_id.clone())
            .ok_or(Refusal::NotPending)?;
        if !self.workbench.changing.insert(thread_id.to_owned()) {
            return Err(Refusal::Busy);
        }
        let params = ThreadAcknowledgeFailureParams {
            thread_id: thread_id.to_owned(),
            failure_id,
        };
        let pending = WorkPending::Thread {
            thread_id: thread_id.to_owned(),
            change: Change::Acknowledge,
        };
        self.work_request(
            "threads.acknowledgeFailure",
            &params,
            ReplyKind::Thread,
            pending,
        );
        Ok(())
    }

    /// Makes the same change to several conversations, a few at a time, and says once at the end how
    /// it went.
    pub fn change_threads(
        &mut self,
        thread_ids: Vec<String>,
        change: BulkChange,
    ) -> Result<(), Refusal> {
        self.ready()?;
        if self.workbench.bulk.is_some() {
            return Err(Refusal::Busy);
        }
        self.workbench.bulk = Some(Bulk {
            change,
            waiting: thread_ids.into(),
            running: HashSet::new(),
            done: 0,
            failed: 0,
            reason: None,
        });
        self.advance_bulk();
        Ok(())
    }

    fn advance_bulk(&mut self) {
        const AT_ONCE: usize = 6;
        while let Some(bulk) = self.workbench.bulk.as_mut() {
            if bulk.running.len() >= AT_ONCE {
                return;
            }
            let Some(id) = bulk.waiting.pop_front() else {
                break;
            };
            bulk.running.insert(id.clone());
            let asked = match bulk.change {
                BulkChange::Archive => self.archive_thread(&id, true),
                BulkChange::Pin(pinned) => self.pin_thread(&id, pinned),
                BulkChange::Delete => self.delete_thread(&id),
            };
            if let Err(refusal) = asked {
                self.bulk_answered(&id, Some(refusal.to_string()));
            }
        }
        let over = |bulk: &mut Bulk| bulk.running.is_empty();
        let Some(bulk) = self.workbench.bulk.take_if(over) else {
            return;
        };
        let done = bulk.done;
        if done > 0 {
            let text = match bulk.change {
                BulkChange::Archive => trf!(
                    "已归档 {done} 个会话，可在“已归档会话”里恢复。",
                    "Archived {done}. Restore them from Archived conversations."
                ),
                BulkChange::Pin(true) => trf!("已置顶 {done} 个会话。", "Pinned {done}."),
                BulkChange::Pin(false) => trf!("已取消置顶 {done} 个会话。", "Unpinned {done}."),
                BulkChange::Delete => trf!("已删除 {done} 个会话。", "Deleted {done}."),
            };
            self.notify(NoticeKind::Info, text);
        }
        if let Some(reason) = bulk.reason {
            let text = trf!(
                "{} 个会话没有完成：{reason}",
                "{} did not work: {reason}",
                bulk.failed
            );
            self.notify(NoticeKind::Error, text);
        }
    }

    /// Notes the answer for a conversation of the bulk change, with why it failed if it did. False
    /// for a conversation changed by itself.
    fn bulk_answered(&mut self, thread_id: &str, failure: Option<String>) -> bool {
        let Some(bulk) = self.workbench.bulk.as_mut() else {
            return false;
        };
        if !bulk.running.remove(thread_id) {
            return false;
        }
        match failure {
            None => bulk.done += 1,
            Some(reason) => {
                bulk.failed += 1;
                bulk.reason.get_or_insert(reason);
            }
        }
        true
    }

    fn on_thread_change(
        &mut self,
        thread_id: &str,
        change: Change,
        result: Result<Reply, Failure>,
    ) {
        let failure = result.as_ref().err().map(ToString::to_string);
        let bulk = self.bulk_answered(thread_id, failure);
        self.settle_thread_change(thread_id, change, result, bulk);
        if bulk {
            self.advance_bulk();
        }
    }

    /// Takes over what the host answered to a change. `quiet` leaves saying so to the caller.
    fn settle_thread_change(
        &mut self,
        thread_id: &str,
        change: Change,
        result: Result<Reply, Failure>,
        quiet: bool,
    ) {
        self.workbench.changing.remove(thread_id);
        match result {
            // Every change but a deletion answers with the conversation. An empty answer is
            // one `strip_removed` emptied: the conversation was removed after the request left,
            // so the change has nothing left to report.
            Ok(Reply::Empty) if change != Change::Delete => {}
            Ok(reply) => {
                if let Reply::Thread(result) = reply {
                    self.merge_summaries(vec![result.thread]);
                }
                if change == Change::Delete {
                    // A removal event that came first took the conversation out already. If the
                    // computer restored it since, the late answer must not take it out again.
                    if !self.workbench.settled_deletes.remove(thread_id) {
                        self.forget_threads(&[thread_id.to_owned()]);
                    } else if self.find_summary(thread_id).is_some() {
                        return;
                    }
                }
                if let Some(text) = change.done().filter(|_| !quiet) {
                    self.notify(NoticeKind::Info, text);
                }
            }
            Err(failure) => {
                if change == Change::Delete {
                    self.workbench.settled_deletes.remove(thread_id);
                }
                if !quiet {
                    let text = change.failed(&failure);
                    self.notify(NoticeKind::Error, text);
                }
            }
        }
    }

    /// A deletion of this conversation that this phone asked for still waits for its answer.
    pub(super) fn is_deleting(&self, thread_id: &str) -> bool {
        self.pending.values().any(|pending| {
            matches!(pending, Pending::Work(WorkPending::Thread { thread_id: id, change })
                if id == thread_id && *change == Change::Delete)
        })
    }

    /// Takes deleted conversations out of every list, for `threads.removed` and for this phone's
    /// own deletion. Answers to requests sent before now cannot bring them back.
    pub(super) fn forget_threads(&mut self, ids: &[String]) {
        // A mark only matters while an older request waits for its answer.
        let oldest = self.pending.keys().min().copied().unwrap_or(self.next_id);
        self.workbench.prune_removals(oldest);
        for id in ids {
            // A later removal of the same conversation moves its mark: answers to requests sent
            // between the two removals are stale too.
            self.workbench.removals.insert(id.clone(), self.next_id);
        }
        // A change reported before the removal must not bring the conversation back.
        self.upserts.retain(|(_, summary)| !ids.contains(&summary.id));
        self.list
            .threads
            .retain(|summary| !ids.contains(&summary.id));
        self.active.retain(|summary| !ids.contains(&summary.id));
        self.recent.retain(|summary| !ids.contains(&summary.id));
        self.workbench.removed(ids);
        // The open conversation closes without `threads.close`: the host drops the subscription
        // when it announces the removal.
        self.thread.take_if(|thread| ids.contains(&thread.id));
        // Sub-conversations of the open one already listed go too; the next page still follows.
        if let Some(children) = self
            .thread
            .as_mut()
            .and_then(|thread| thread.ops.children.as_mut())
        {
            children.threads.retain(|child| !ids.contains(&child.id));
        }
        self.touch();
    }

    // --- archived conversations ----------------------------------------------------------

    /// Lists archived conversations, of one project or of all.
    pub fn show_archived(&mut self, project: Option<String>) {
        let generation = self.workbench.archived.generation + 1;
        self.workbench.archived = crate::workbench::Archived {
            project,
            generation,
            ..Default::default()
        };
        self.archived_page(None);
    }

    /// Reads the next page of the archived list.
    pub fn more_archived(&mut self) {
        let archived = &mut self.workbench.archived;
        if archived.loading {
            return;
        }
        let Some(cursor) = archived.next_cursor.clone() else {
            return;
        };
        archived.pages = 0;
        self.archived_page(Some(cursor));
    }

    fn archived_page(&mut self, cursor: Option<String>) {
        if self.ready().is_err() {
            self.workbench.archived.loading = false;
            self.workbench.archived.error = Some(Refusal::Offline.to_string());
            self.touch();
            return;
        }
        let archived = &mut self.workbench.archived;
        archived.loading = true;
        archived.error = None;
        archived.pages += 1;
        let params = ThreadsListParams {
            project_path: archived.project.clone(),
            include_children: Some(false),
            include_archived: Some(true),
            limit: Some(ARCHIVED_PAGE),
            cursor,
            ..Default::default()
        };
        let generation = archived.generation;
        self.work_request(
            "threads.list",
            &params,
            ReplyKind::ThreadsList,
            WorkPending::Archived { generation },
        );
    }

    fn on_archived(&mut self, result: Result<Reply, Failure>) {
        let archived = &mut self.workbench.archived;
        archived.loading = false;
        match result {
            Ok(Reply::ThreadsList(page)) => {
                archived.loaded = true;
                archived.next_cursor = page.next_cursor;
                archived.add_page(page.threads);
                if archived.wants_page() {
                    let cursor = archived.next_cursor.clone();
                    self.archived_page(cursor);
                }
            }
            Err(failure) => archived.error = Some(failure.to_string()),
            Ok(_) => {}
        }
    }

    // --- projects ------------------------------------------------------------------------

    /// Names a project in Arco's lists. An empty name goes back to the folder's name.
    pub fn rename_project(&mut self, path: &str, name: &str) -> Result<(), Refusal> {
        let params = ProjectUpdateParams {
            path: path.to_owned(),
            name: Some(name.trim().to_owned()),
            pinned: None,
            hidden: None,
        };
        self.update_project(params, Change::Rename)
    }

    pub fn pin_project(&mut self, path: &str, pinned: bool) -> Result<(), Refusal> {
        let params = ProjectUpdateParams {
            path: path.to_owned(),
            name: None,
            pinned: Some(pinned),
            hidden: None,
        };
        self.update_project(params, Change::Pin(pinned))
    }

    /// Hides a project and its conversations from the lists, or shows it again. Its folder and
    /// conversations stay on the host.
    pub fn hide_project(&mut self, path: &str, hidden: bool) -> Result<(), Refusal> {
        let params = ProjectUpdateParams {
            path: path.to_owned(),
            name: None,
            pinned: None,
            hidden: Some(hidden),
        };
        self.update_project(params, Change::Hide(hidden))
    }

    fn update_project(
        &mut self,
        params: ProjectUpdateParams,
        change: Change,
    ) -> Result<(), Refusal> {
        self.ready()?;
        if !self.workbench.changing_projects.insert(params.path.clone()) {
            return Err(Refusal::Busy);
        }
        let pending = WorkPending::Project {
            path: params.path.clone(),
            change,
        };
        self.work_request(
            "projects.update",
            &params,
            Self::work_reply(WorkKind::Project),
            pending,
        );
        Ok(())
    }

    /// Archives the project's idle conversations: those not pinned and without an agent
    /// attached on the host.
    pub fn archive_project_threads(&mut self, path: &str) -> Result<(), Refusal> {
        self.ready()?;
        if !self.workbench.changing_projects.insert(path.to_owned()) {
            return Err(Refusal::Busy);
        }
        let params = ProjectAddParams {
            path: path.to_owned(),
            create: None,
        };
        let pending = WorkPending::Project {
            path: path.to_owned(),
            change: Change::ArchiveAll,
        };
        self.work_request(
            "projects.archiveThreads",
            &params,
            Self::work_reply(WorkKind::ArchiveProject),
            pending,
        );
        Ok(())
    }

    /// Makes a folder of the computer a project, or a new folder of the name `create` in it.
    pub fn add_project(&mut self, path: &str, create: Option<&str>) -> Result<(), Refusal> {
        self.ready()?;
        let create = create.map(str::trim);
        if create.is_some_and(str::is_empty) {
            return Err(Refusal::Empty);
        }
        if std::mem::replace(&mut self.workbench.adding_project, true) {
            return Err(Refusal::Busy);
        }
        let params = ProjectAddParams {
            path: path.to_owned(),
            create: create.map(str::to_owned),
        };
        self.work_request(
            "projects.add",
            &params,
            Self::work_reply(WorkKind::Project),
            WorkPending::AddProject,
        );
        Ok(())
    }

    fn on_project_added(&mut self, result: Result<Reply, Failure>) {
        self.workbench.adding_project = false;
        let project = match result {
            Ok(Reply::Work(reply)) => match *reply {
                WorkReply::Project(project) => *project,
                _ => return,
            },
            Ok(_) => return,
            Err(failure) => {
                let text = trf!(
                    "没能添加项目：{failure}",
                    "Could not add the project: {failure}"
                );
                self.notify(NoticeKind::Error, text);
                return;
            }
        };
        let name = project.name.clone();
        self.workbench.added_project = Some(project.path.clone());
        match self
            .projects
            .iter_mut()
            .find(|known| known.path == project.path)
        {
            Some(known) => *known = project,
            None => self.projects.push(project),
        }
        // Conversations that an agent already had there show up with the lists.
        self.refresh();
        let text = trf!("已添加项目“{name}”", "Added the project \"{name}\"");
        self.notify(NoticeKind::Info, text);
    }

    /// The path of the project that [`Self::add_project`] added, once.
    pub fn take_added_project(&mut self) -> Option<String> {
        self.workbench.added_project.take()
    }

    fn on_project_change(&mut self, path: &str, change: Change, result: Result<Reply, Failure>) {
        self.workbench.changing_projects.remove(path);
        let reply = match result {
            Ok(Reply::Work(reply)) => *reply,
            Ok(_) => return,
            Err(failure) => {
                let text = change.failed(&failure);
                self.notify(NoticeKind::Error, text);
                return;
            }
        };
        match reply {
            WorkReply::Project(project) => {
                match self.projects.iter_mut().find(|known| known.path == project.path) {
                    Some(known) => *known = *project,
                    None => self.projects.push(*project),
                }
                self.refilter_lists();
                self.ask_unread_changes();
                if change == Change::Hide(false) {
                    // Its conversations left the home's lists while hidden: read them again.
                    self.refresh();
                }
                if let Some(text) = change.done() {
                    self.notify(NoticeKind::Info, text);
                }
            }
            WorkReply::ArchivedProject(0) => self.notify(
                NoticeKind::Info,
                tr!(
                    "没有可以归档的闲置会话：置顶的和仍连着智能体的会话会保留。",
                    "No idle conversations to archive: pinned ones and those with an agent attached stay."
                ),
            ),
            WorkReply::ArchivedProject(count) => self.notify(
                NoticeKind::Info,
                if count == 1 {
                    tr!("已归档 1 个会话。", "Archived 1 conversation.").to_owned()
                } else {
                    trf!("已归档 {count} 个会话。", "Archived {count} conversations.")
                },
            ),
            _ => {}
        }
    }

    /// Applies the project list to the home's lists, as a fresh `projects.list` does: the
    /// conversations of a project that is hidden now leave them.
    fn refilter_lists(&mut self) {
        let active = std::mem::take(&mut self.active);
        self.active = active
            .into_iter()
            .filter(|summary| self.is_active_root(summary))
            .collect();
        let recent = std::mem::take(&mut self.recent);
        self.recent = recent
            .into_iter()
            .filter(|summary| self.is_visible_root(summary))
            .collect();
        if self.list.project.is_none() {
            let threads = std::mem::take(&mut self.list.threads);
            self.list.threads = threads
                .into_iter()
                .filter(|summary| self.is_visible_root(summary))
                .collect();
        }
        self.touch();
    }

    // --- folders -------------------------------------------------------------------------

    /// Lists a folder for the new conversation's working folder. A paired device may only
    /// list folders inside projects the host knows.
    pub fn browse_folders(&mut self, path: &str) {
        self.list_folders(Some(path.to_owned()));
    }

    /// Lists a folder, or the user's own one on the computer when none is given.
    fn list_folders(&mut self, path: Option<String>) {
        let online = self.ready().is_ok();
        let folders = &mut self.workbench.folders;
        folders.generation += 1;
        folders.path.clone_from(&path);
        folders.error = None;
        if !online {
            folders.loading = false;
            folders.error = Some(Refusal::Offline.to_string());
            self.touch();
            return;
        }
        folders.loading = true;
        let generation = folders.generation;
        let params = FsListParams {
            path,
            folders: folders.adding.then_some(true),
        };
        self.work_request(
            "fs.list",
            &params,
            Self::work_reply(WorkKind::Folders),
            WorkPending::Folders { generation },
        );
    }

    /// Opens the folder picker on `path` with the worktrees of its repository.
    pub fn open_folders(&mut self, path: &str) {
        let folders = &self.workbench.folders;
        self.workbench.folders = crate::workbench::Folders {
            generation: folders.generation,
            opened: folders.opened + 1,
            ..Default::default()
        };
        self.browse_folders(path);
        if self.ready().is_ok() {
            let params = WorkspacePathParams {
                cwd: path.to_owned(),
            };
            let opened = self.workbench.folders.opened;
            self.work_request(
                "workspace.worktrees",
                &params,
                Self::work_reply(WorkKind::Worktrees),
                WorkPending::Worktrees { opened },
            );
        }
    }

    /// Opens the folder picker to choose a folder that becomes a project. It starts beside the
    /// project worked in last.
    pub fn open_folders_to_add(&mut self) {
        let beside = self
            .visible_projects()
            .max_by_key(|project| project.last_activity_at)
            .and_then(|project| {
                let path = project.path.trim_end_matches(['/', '\\']);
                let end = path.rfind(['/', '\\'])?;
                // The parent of "C:/work" is the drive "C:/", and that of "/work" is "/".
                let root = end == 0 || path[..end].ends_with(':');
                Some(path[..end + usize::from(root)].to_owned())
            });
        let folders = &self.workbench.folders;
        self.workbench.folders = crate::workbench::Folders {
            generation: folders.generation,
            opened: folders.opened + 1,
            adding: true,
            ..Default::default()
        };
        self.list_folders(beside);
    }

    // --- Git history ---------------------------------------------------------------------

    /// Opens the history views on a checkout: its commits and branches.
    pub fn open_git(&mut self, cwd: &str) {
        let git = &mut self.workbench.git;
        if git.cwd.as_deref() != Some(cwd) {
            let mut fresh = crate::workbench::Git {
                cwd: Some(cwd.to_owned()),
                ..Default::default()
            };
            fresh.log.generation = git.log.generation;
            fresh.branches.generation = git.branches.generation;
            fresh.commit.generation = git.commit.generation;
            fresh.diff.generation = git.diff.generation;
            fresh.blame.generation = git.blame.generation;
            *git = fresh;
        }
        self.reload_log();
        self.load_branches();
    }

    /// Shows the history of every branch and tag, or of HEAD only.
    pub fn set_log_scope(&mut self, all: bool) {
        if self.workbench.git.log.all != all {
            self.workbench.git.log.all = all;
            self.reload_log();
        }
    }

    /// Reads the history again from the newest commit.
    pub fn reload_log(&mut self) {
        let log = &mut self.workbench.git.log;
        log.generation += 1;
        log.commits.clear();
        log.snapshot = None;
        log.loaded = 0;
        log.complete = false;
        log.truncated = false;
        log.error = None;
        log.loading = false;
        self.more_log();
    }

    /// Reads the next rows of the history.
    pub fn more_log(&mut self) {
        let Some(cwd) = self.workbench.git.cwd.clone() else {
            return;
        };
        let online = self.ready().is_ok();
        let log = &mut self.workbench.git.log;
        if log.loading {
            return;
        }
        if !online {
            log.error = Some(Refusal::Offline.to_string());
            self.touch();
            return;
        }
        log.loading = true;
        let params = GitLogParams {
            cwd,
            path: None,
            scope: Some(if log.all {
                GitLogScope::All
            } else {
                GitLogScope::Head
            }),
            start: log.commits.len() as u32,
            count: LOG_PAGE,
            lane_start: None,
            // The phone draws no graph: one lane keeps the rows small.
            lane_count: Some(1),
        };
        let generation = log.generation;
        self.work_request(
            "workspace.gitLog",
            &params,
            Self::work_reply(WorkKind::GitLog),
            WorkPending::GitLog { generation },
        );
    }

    fn load_branches(&mut self) {
        let Some(cwd) = self.workbench.git.cwd.clone() else {
            return;
        };
        let online = self.ready().is_ok();
        let branches = &mut self.workbench.git.branches;
        branches.generation += 1;
        branches.error = None;
        if !online {
            branches.loading = false;
            branches.error = Some(Refusal::Offline.to_string());
            self.touch();
            return;
        }
        branches.loading = true;
        let generation = branches.generation;
        let params = WorkspacePathParams { cwd };
        self.work_request(
            "workspace.gitBranches",
            &params,
            Self::work_reply(WorkKind::Branches),
            WorkPending::Branches { generation },
        );
    }

    /// After a reconnect: reads the history and the branches of the checkout the views show
    /// again where the last attempt failed, for example offline.
    pub(super) fn retry_git(&mut self) {
        let git = &self.workbench.git;
        if git.cwd.is_none() {
            return;
        }
        let branches = git.branches.error.is_some() || git.branches.result.is_none();
        if git.log.error.is_some() {
            self.reload_log();
        }
        if branches {
            self.load_branches();
        }
    }

    /// Shows one commit: its message, author and changed files.
    pub fn open_commit(&mut self, id: &str) {
        let Some(cwd) = self.workbench.git.cwd.clone() else {
            return;
        };
        let online = self.ready().is_ok();
        let commit = &mut self.workbench.git.commit;
        commit.generation += 1;
        commit.id = id.to_owned();
        commit.commit = None;
        commit.error = None;
        if !online {
            commit.loading = false;
            commit.error = Some(Refusal::Offline.to_string());
            self.touch();
            return;
        }
        commit.loading = true;
        let generation = commit.generation;
        let params = GitCommitParams {
            cwd,
            id: id.to_owned(),
        };
        self.work_request(
            "workspace.gitCommit",
            &params,
            Self::work_reply(WorkKind::Commit),
            WorkPending::Commit { generation },
        );
    }

    /// Shows the line changes of one file of the open commit.
    pub fn open_commit_diff(&mut self, path: &str, old_path: Option<String>) {
        let Some(cwd) = self.workbench.git.cwd.clone() else {
            return;
        };
        let Some(id) = self
            .workbench
            .git
            .commit
            .commit
            .as_ref()
            .map(|commit| commit.id.clone())
        else {
            return;
        };
        let online = self.ready().is_ok();
        let diff = &mut self.workbench.git.diff;
        diff.generation += 1;
        diff.path = path.to_owned();
        diff.diff = None;
        diff.error = None;
        if !online {
            diff.loading = false;
            diff.error = Some(Refusal::Offline.to_string());
            self.touch();
            return;
        }
        diff.loading = true;
        let generation = diff.generation;
        let params = GitCommitDiffParams {
            cwd,
            id,
            path: path.to_owned(),
            old_path,
        };
        self.work_request(
            "workspace.gitCommitDiff",
            &params,
            Self::work_reply(WorkKind::CommitDiff),
            WorkPending::CommitDiff { generation },
        );
    }

    /// Asks which commit last changed each of the first `lines` lines of a work tree file of
    /// the browsed project, up to [`BLAME_LINES`].
    pub fn load_blame(&mut self, path: &str, lines: u32) {
        let Some(cwd) = self.files.cwd.clone() else {
            return;
        };
        let online = self.ready().is_ok();
        let blame = &mut self.workbench.git.blame;
        blame.generation += 1;
        blame.path = path.to_owned();
        blame.blame = None;
        blame.error = None;
        if !online {
            blame.loading = false;
            blame.error = Some(Refusal::Offline.to_string());
            self.touch();
            return;
        }
        blame.loading = true;
        let generation = blame.generation;
        let params = GitBlameParams {
            cwd,
            path: path.to_owned(),
            start_line: 1,
            end_line: lines.clamp(1, BLAME_LINES),
            prefetch: None,
        };
        self.work_request(
            "workspace.gitBlame",
            &params,
            Self::work_reply(WorkKind::Blame),
            WorkPending::Blame { generation },
        );
    }

    pub fn close_blame(&mut self) {
        let blame = &mut self.workbench.git.blame;
        blame.generation += 1;
        blame.blame = None;
        blame.loading = false;
        blame.error = None;
        blame.path.clear();
        self.touch();
    }

    // --- this phone ----------------------------------------------------------------------

    /// Asks the host how it lists this phone.
    pub fn load_device(&mut self) {
        if self.ready().is_err() {
            self.workbench.device.error = Some(Refusal::Offline.to_string());
            self.touch();
            return;
        }
        self.workbench.device.loading = true;
        self.workbench.device.error = None;
        self.work_request(
            "remote.status",
            &Empty {},
            ReplyKind::Remote,
            WorkPending::Device,
        );
    }

    // --- replies -------------------------------------------------------------------------

    pub(super) fn on_work(&mut self, pending: WorkPending, result: Result<Reply, Failure>) {
        match pending {
            WorkPending::Thread { thread_id, change } => {
                self.on_thread_change(&thread_id, change, result)
            }
            WorkPending::Project { path, change } => self.on_project_change(&path, change, result),
            WorkPending::AddProject => self.on_project_added(result),
            WorkPending::Archived { generation } => {
                if self.workbench.archived.generation == generation {
                    self.on_archived(result);
                }
            }
            WorkPending::Device => {
                let device = &mut self.workbench.device;
                device.loading = false;
                match result {
                    Ok(Reply::Remote(status)) => {
                        device.device = status.devices.into_iter().find(|device| device.current);
                    }
                    Err(failure) => device.error = Some(failure.to_string()),
                    Ok(_) => {}
                }
            }
            pending => self.on_work_view(pending, result),
        }
        self.touch();
    }

    /// Answers for the read-only views. Each applies only to the request on screen.
    fn on_work_view(&mut self, pending: WorkPending, result: Result<Reply, Failure>) {
        let work = &mut self.workbench;
        let reply = match result {
            Ok(Reply::Work(reply)) => Ok(*reply),
            Ok(_) => Err(Failure::Malformed(String::new())),
            Err(failure) => Err(failure),
        };
        match pending {
            WorkPending::Search { generation } if generation == work.search.generation => {
                work.search.loading = false;
                match reply {
                    Ok(WorkReply::Search(hits)) => work.search.hits = hits,
                    Err(failure) => work.search.error = Some(failure.to_string()),
                    Ok(_) => {}
                }
            }
            WorkPending::Folders { generation } if generation == work.folders.generation => {
                work.folders.loading = false;
                match reply {
                    Ok(WorkReply::Folders(listing)) => {
                        work.folders.path = Some(listing.path.clone());
                        work.folders.listing = Some(listing);
                    }
                    Err(failure) => {
                        let adding = work.folders.adding;
                        work.folders.error = Some(folder_failure(&failure, adding));
                    }
                    Ok(_) => {}
                }
            }
            WorkPending::Worktrees { opened } if opened == work.folders.opened => {
                if let Ok(WorkReply::Worktrees(worktrees)) = reply {
                    work.folders.worktrees = Some(worktrees);
                }
            }
            WorkPending::GitLog { generation } if generation == work.git.log.generation => {
                work.git.log.loading = false;
                match reply {
                    Ok(WorkReply::GitLog(page)) => {
                        if !work.git.log.add_page(page) {
                            self.more_log();
                        }
                    }
                    Err(failure) => work.git.log.error = Some(failure.to_string()),
                    Ok(_) => {}
                }
            }
            WorkPending::Branches { generation } if generation == work.git.branches.generation => {
                work.git.branches.loading = false;
                match reply {
                    Ok(WorkReply::Branches(branches)) => work.git.branches.result = Some(branches),
                    Err(failure) => work.git.branches.error = Some(failure.to_string()),
                    Ok(_) => {}
                }
            }
            WorkPending::Commit { generation } if generation == work.git.commit.generation => {
                work.git.commit.loading = false;
                match reply {
                    Ok(WorkReply::Commit(commit)) => work.git.commit.commit = Some(*commit),
                    Err(failure) => work.git.commit.error = Some(failure.to_string()),
                    Ok(_) => {}
                }
            }
            WorkPending::CommitDiff { generation } if generation == work.git.diff.generation => {
                work.git.diff.loading = false;
                match reply {
                    Ok(WorkReply::CommitDiff(diff)) => work.git.diff.diff = Some(*diff),
                    Err(failure) => work.git.diff.error = Some(failure.to_string()),
                    Ok(_) => {}
                }
            }
            WorkPending::Blame { generation } if generation == work.git.blame.generation => {
                work.git.blame.loading = false;
                match reply {
                    Ok(WorkReply::Blame(blame)) => work.git.blame.blame = Some(*blame),
                    Err(failure) => work.git.blame.error = Some(failure.to_string()),
                    Ok(_) => {}
                }
            }
            _ => {}
        }
    }
}

/// Why the picker cannot open a folder. The host lists for a paired device, and starts its
/// conversations in, only folders inside the computer's projects; a worktree beside the
/// repository is one that needs adding as a project first.
fn folder_failure(failure: &Failure, adding: bool) -> String {
    match failure.code() {
        Some(ErrorCode::Unauthorized) if !adding => tr!(
            "这个文件夹不在电脑上的项目里，不能在这里开始会话。请先在电脑上把它添加为项目。",
            "This folder is outside the computer's projects, so no conversation can start here. Add it as a project on the computer first."
        )
        .to_owned(),
        _ => failure.to_string(),
    }
}

#[cfg(test)]
#[path = "session_work_tests.rs"]
mod tests;
