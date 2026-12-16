//! The state of one paired host as the screens see it.
//!
//! [`Session`] changes in response to two inputs: user actions (its methods) and [`NetEvent`]s
//! from the connection thread. Both may queue requests in the outbox, which the app forwards to
//! the connection. Each reply is matched to its request and checked against the state it was
//! meant for (thread, generation, snapshot), so a late answer never lands on another screen.
//!
//! Sending follows `docs/API.md`: every new message gets a fresh `clientMessageId`; when the
//! answer is lost the session only asks again with `recoverOnly`, and it never resubmits on its
//! own. The draft stays in the composer until the host confirms delivery.

use std::collections::{BTreeMap, HashMap, HashSet};

use arco_proto::{
    AgentInfo, AuthState, ConfigOption, ContentBlock, ItemKind, Project, QueuedMessage,
    RequestBody, RequestResolution, SlashCommand, ThreadEvent, ThreadSummary, ThreadUsage,
    rpc::{
        AgentOptionsParams, AgentOptionsResult, AppInfo, Empty, ErrorCode, FsEntry, GitDiffParams,
        GitDiffResult, GitStatusResult, PresenceParams, RemoteRevokeParams, ServerEvent,
        ThreadIdParams, ThreadItemsParams, ThreadOpenParams, ThreadOpenResult, ThreadRespondParams,
        ThreadSendParams, ThreadSetOptionParams, ThreadStartParams, ThreadsListParams,
        WorkspaceFileParams, WorkspaceFileResult, WorkspacePathParams,
    },
};
use serde::{Deserialize, Serialize};

use crate::{
    net::NetEvent,
    random,
    rpc::{self, Failure, Reply, ReplyKind},
    timeline::{Applied, Timeline},
};

/// Newest items requested when a thread opens. Older pages load on demand.
pub const OPEN_PAGE: u32 = 100;
pub const OLDER_PAGE: u32 = 100;
pub const LIST_PAGE: u32 = 50;
/// Draft key of the new-conversation composer.
pub const NEW_THREAD: &str = "new";

/// One request ready for the connection thread.
#[derive(Debug, Clone)]
pub struct Outgoing {
    pub id: u64,
    pub kind: ReplyKind,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Link {
    Connecting {
        attempt: u32,
    },
    Ready,
    Offline {
        reason: String,
    },
    /// The host no longer knows this device. Pair again.
    Rejected,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Error,
}

/// A short message for the user, shown once.
#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub kind: NoticeKind,
    pub text: String,
}

/// Why an action was not taken. Nothing was sent.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Offline,
    Empty,
    /// The previous attempt is still unresolved.
    Busy,
    NoThread,
    /// The request was already answered or is not in this thread.
    NotPending,
    UnknownOption,
    Incomplete,
    /// The choice relaxes the agent's safeguards and needs explicit confirmation.
    NeedsConfirmation,
    NoAgent,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Offline => "Not connected to the host.",
            Self::Empty => "Type a message first.",
            Self::Busy => "Wait for the previous request to finish.",
            Self::NoThread => "Open a conversation first.",
            Self::NotPending => "This request was already answered.",
            Self::UnknownOption => "That choice is not offered.",
            Self::Incomplete => "Answer every question first.",
            Self::NeedsConfirmation => "Confirm that you want to relax the agent's safeguards.",
            Self::NoAgent => "Choose an agent and a project first.",
        })
    }
}

/// Threads of one project (or all projects), newest first.
#[derive(Debug, Clone, Default)]
pub struct ThreadList {
    pub project: Option<String>,
    pub threads: Vec<ThreadSummary>,
    pub next_cursor: Option<String>,
    pub loading: bool,
    pub loaded: bool,
    generation: u64,
}

/// The conversation on screen.
#[derive(Debug, Clone)]
pub struct OpenThread {
    pub id: String,
    pub summary: Option<ThreadSummary>,
    /// `None` until the first snapshot arrives.
    pub timeline: Option<Timeline>,
    pub options: Vec<ConfigOption>,
    pub commands: Vec<SlashCommand>,
    pub usage: ThreadUsage,
    pub queue: Vec<QueuedMessage>,
    /// An open or reopen is in flight.
    pub loading: bool,
    pub loading_older: bool,
    pub error: Option<String>,
    /// Requests with an answer in flight, so their buttons stay disabled.
    pub responding: HashSet<String>,
    pub option_change: Option<OptionChange>,
    pub interrupting: bool,
    /// Items the last older page added in front, for keeping the viewport anchored. The screen
    /// resets it after adjusting.
    pub prepended: usize,
    generation: u64,
}

impl OpenThread {
    fn new(id: String, generation: u64) -> Self {
        Self {
            id,
            summary: None,
            timeline: None,
            options: Vec::new(),
            commands: Vec::new(),
            usage: ThreadUsage::default(),
            queue: Vec::new(),
            loading: true,
            loading_older: false,
            error: None,
            responding: HashSet::new(),
            option_change: None,
            interrupting: false,
            prepended: 0,
            generation,
        }
    }

    /// The agent is working or waiting on the user, so Stop applies.
    pub fn is_active(&self) -> bool {
        self.summary.as_ref().is_some_and(|summary| {
            matches!(
                summary.status,
                arco_proto::ThreadStatus::Running | arco_proto::ThreadStatus::AwaitingInput
            )
        })
    }

    fn apply_snapshot(&mut self, snapshot: ThreadOpenResult) {
        let timeline = Timeline::from_snapshot(snapshot.items, snapshot.seq, snapshot.has_more);
        self.responding.retain(|request_id| {
            timeline
                .pending_requests()
                .any(|request| &request.request_id == request_id)
        });
        self.summary = Some(snapshot.thread);
        self.timeline = Some(timeline);
        self.options = snapshot.options;
        self.commands = snapshot.commands;
        self.usage = snapshot.usage;
        self.queue = snapshot.queue;
        self.loading = false;
        self.loading_older = false;
        self.error = None;
        if let Some(change) = &self.option_change
            && let Some(option) = self
                .options
                .iter_mut()
                .find(|option| option.id == change.option_id)
        {
            option.current_value = change.value.clone();
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionChange {
    pub option_id: String,
    pub previous: String,
    pub value: String,
}

/// Text and attachments the user is writing, plus the delivery receipt of the last submit.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub text: String,
    /// Host paths inside the project, sent as `file` blocks next to `@path` mentions.
    #[serde(default)]
    pub files: Vec<String>,
    #[serde(default)]
    pub attempt: Option<Attempt>,
}

impl Draft {
    fn content(&self) -> Vec<ContentBlock> {
        let mut content = vec![ContentBlock::Text {
            text: self.text.clone(),
        }];
        content.extend(self.files.iter().map(|path| ContentBlock::File {
            path: path.clone(),
            name: path.rsplit('/').next().map(str::to_owned),
        }));
        content
    }

    fn is_blank(&self) -> bool {
        self.text.trim().is_empty() && self.files.is_empty()
    }

    /// Text and attachments are frozen while a submit is unresolved.
    pub fn is_locked(&self) -> bool {
        self.attempt.is_some()
    }
}

/// One submit, identified by its `clientMessageId`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    pub client_message_id: String,
    pub content: Vec<ContentBlock>,
    pub target: Target,
    pub delivery: Delivery,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Target {
    Send {
        thread_id: String,
    },
    Start {
        agent_id: String,
        cwd: String,
        options: BTreeMap<String, String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Delivery {
    /// Written, waiting for the answer.
    Sending,
    /// The answer was lost. A `recoverOnly` check runs when the host is reachable.
    Unconfirmed,
    /// A `recoverOnly` check is in flight.
    Checking,
    /// The host cannot confirm it. Check the conversation; only an explicit new send resubmits.
    Unknown,
}

/// The new-conversation form.
#[derive(Debug, Clone, Default)]
pub struct NewThread {
    pub cwd: Option<String>,
    pub agent_id: Option<String>,
    pub options: Option<AgentOptionsResult>,
    pub loading: bool,
    /// Options the user changed from the agent's defaults. Only these are sent.
    pub selected: BTreeMap<String, String>,
    generation: u64,
}

/// Read-only workspace browsing for one project.
#[derive(Debug, Clone, Default)]
pub struct Files {
    pub cwd: Option<String>,
    /// Directory relative to `cwd`; empty for the root.
    pub dir: String,
    pub entries: Vec<FsEntry>,
    pub loading: bool,
    pub status: Option<GitStatusResult>,
    pub preview: Option<Preview>,
    pub error: Option<String>,
    generation: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Preview {
    pub path: String,
    pub file: Option<WorkspaceFileResult>,
    pub diff: Option<GitDiffResult>,
    pub loading: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone)]
enum Pending {
    Agents,
    Projects,
    Threads {
        generation: u64,
        more: bool,
    },
    Open {
        thread_id: String,
        generation: u64,
    },
    Close,
    Older {
        thread_id: String,
        generation: u64,
        snapshot_seq: u64,
    },
    Submit {
        key: String,
        client_message_id: String,
        recover: bool,
    },
    Interrupt {
        thread_id: String,
    },
    Respond {
        thread_id: String,
        request_id: String,
    },
    SetOption {
        thread_id: String,
        option_id: String,
    },
    AgentOptions {
        generation: u64,
    },
    Files {
        generation: u64,
    },
    GitStatus {
        generation: u64,
    },
    Preview {
        generation: u64,
        path: String,
    },
    Presence,
    Revoke,
}

/// Everything the phone knows about one host while connected to it.
pub struct Session {
    device_id: String,
    next_id: u64,
    outbox: Vec<Outgoing>,
    pending: HashMap<u64, Pending>,
    link: Link,
    info: Option<AppInfo>,
    visible: bool,
    pub agents: Vec<AgentInfo>,
    pub projects: Vec<Project>,
    pub list: ThreadList,
    pub thread: Option<OpenThread>,
    pub new_thread: NewThread,
    pub files: Files,
    drafts: HashMap<String, Draft>,
    notices: Vec<Notice>,
    started: Option<String>,
    revoked: bool,
    generation: u64,
    revision: u64,
}

impl Session {
    /// `device_id` is this phone's ID on the host, used to revoke the pairing.
    pub fn new(device_id: &str) -> Self {
        Self {
            device_id: device_id.to_owned(),
            next_id: 1,
            outbox: Vec::new(),
            pending: HashMap::new(),
            link: Link::Connecting { attempt: 0 },
            info: None,
            visible: true,
            agents: Vec::new(),
            projects: Vec::new(),
            list: ThreadList::default(),
            thread: None,
            new_thread: NewThread::default(),
            files: Files::default(),
            drafts: HashMap::new(),
            notices: Vec::new(),
            started: None,
            revoked: false,
            generation: 0,
            revision: 0,
        }
    }

    pub fn link(&self) -> &Link {
        &self.link
    }

    pub fn info(&self) -> Option<&AppInfo> {
        self.info.as_ref()
    }

    /// Bumped on every visible change.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    pub fn take_outbox(&mut self) -> Vec<Outgoing> {
        std::mem::take(&mut self.outbox)
    }

    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    /// The thread a confirmed `threads.start` created, once, so the screen can show it.
    pub fn take_started(&mut self) -> Option<String> {
        self.started.take()
    }

    /// `true` once the host confirmed that this device's pairing was revoked.
    pub fn is_revoked(&self) -> bool {
        self.revoked
    }

    pub fn pending_requests(&self) -> usize {
        self.pending.len()
    }

    pub fn draft(&self, key: &str) -> Option<&Draft> {
        self.drafts.get(key)
    }

    /// Projects to list: hidden ones and missing folders are left out.
    pub fn visible_projects(&self) -> impl Iterator<Item = &Project> {
        self.projects
            .iter()
            .filter(|project| !project.hidden && project.exists)
    }

    fn touch(&mut self) {
        self.revision += 1;
    }

    fn notify(&mut self, kind: NoticeKind, text: impl Into<String>) {
        self.notices.push(Notice {
            kind,
            text: text.into(),
        });
        self.touch();
    }

    fn ready(&self) -> Result<(), Refusal> {
        if self.link == Link::Ready {
            Ok(())
        } else {
            Err(Refusal::Offline)
        }
    }

    fn next_generation(&mut self) -> u64 {
        self.generation += 1;
        self.generation
    }

    fn request<P: Serialize>(
        &mut self,
        method: &str,
        params: &P,
        kind: ReplyKind,
        pending: Pending,
    ) {
        let id = self.next_id;
        self.next_id += 1;
        self.outbox.push(Outgoing {
            id,
            kind,
            text: rpc::request_text(id, method, params),
        });
        self.pending.insert(id, pending);
    }

    // --- connection -----------------------------------------------------------------------

    /// Applies one event from the connection thread.
    pub fn on_net(&mut self, event: NetEvent) {
        match event {
            NetEvent::Connecting { attempt } => {
                self.link = Link::Connecting { attempt };
                self.touch();
            }
            NetEvent::Ready { info } => self.on_ready(info),
            NetEvent::Reply { id, result } => self.on_reply(id, result),
            NetEvent::Event(event) => self.on_event(*event),
            NetEvent::SkippedThreadEvent { thread_id, seq } => {
                self.on_thread_event(&thread_id, seq, None);
            }
            NetEvent::Offline { reason, .. } => {
                self.link = Link::Offline { reason };
                self.fail_pending();
                self.touch();
            }
            NetEvent::CredentialRejected => {
                self.link = Link::Rejected;
                self.fail_pending();
                self.notify(
                    NoticeKind::Error,
                    "The host no longer accepts this device. Pair it again.",
                );
            }
        }
    }

    fn fail_pending(&mut self) {
        let mut ids: Vec<u64> = self.pending.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            self.on_reply(id, Err(Failure::Disconnected));
        }
    }

    fn on_ready(&mut self, info: AppInfo) {
        self.link = Link::Ready;
        self.info = Some(info);
        self.touch();
        // The host counts a new connection as hidden until it hears otherwise.
        self.send_presence();
        self.refresh();
        if self.thread.is_some() {
            self.reopen_thread();
        }
        self.recover_attempts();
    }

    /// Tells the host whether this screen is visible. Background history refreshes that could
    /// launch an agent wait for a visible client.
    pub fn set_visible(&mut self, visible: bool) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if self.link == Link::Ready {
            self.send_presence();
        }
    }

    fn send_presence(&mut self) {
        let params = PresenceParams {
            visible: self.visible,
        };
        self.request("app.presence", &params, ReplyKind::Empty, Pending::Presence);
    }

    /// Reloads agents, projects and the current thread list.
    pub fn refresh(&mut self) {
        if self.ready().is_err() {
            return;
        }
        self.request("agents.list", &Empty {}, ReplyKind::Agents, Pending::Agents);
        self.request(
            "projects.list",
            &Empty {},
            ReplyKind::Projects,
            Pending::Projects,
        );
        let project = self.list.project.clone();
        self.show_threads(project);
    }

    // --- thread list ----------------------------------------------------------------------

    /// Lists the threads of `project`, or of all projects.
    pub fn show_threads(&mut self, project: Option<String>) {
        let generation = self.next_generation();
        let keep = self.list.project == project;
        self.list = ThreadList {
            threads: if keep {
                std::mem::take(&mut self.list.threads)
            } else {
                Vec::new()
            },
            project,
            next_cursor: None,
            loading: true,
            loaded: false,
            generation,
        };
        self.touch();
        if self.ready().is_err() {
            self.list.loading = false;
            return;
        }
        let params = self.list_params(None);
        self.request(
            "threads.list",
            &params,
            ReplyKind::ThreadsList,
            Pending::Threads {
                generation,
                more: false,
            },
        );
    }

    /// Loads the next page of the thread list.
    pub fn more_threads(&mut self) {
        if self.list.loading || self.ready().is_err() {
            return;
        }
        let Some(cursor) = self.list.next_cursor.clone() else {
            return;
        };
        self.list.loading = true;
        let params = self.list_params(Some(cursor));
        let generation = self.list.generation;
        self.request(
            "threads.list",
            &params,
            ReplyKind::ThreadsList,
            Pending::Threads {
                generation,
                more: true,
            },
        );
        self.touch();
    }

    fn list_params(&self, cursor: Option<String>) -> ThreadsListParams {
        ThreadsListParams {
            project_path: self.list.project.clone(),
            include_children: Some(false),
            limit: Some(LIST_PAGE),
            cursor,
            ..Default::default()
        }
    }

    fn listed(&self, summary: &ThreadSummary) -> bool {
        if summary.parent.is_some() || summary.internal || summary.archived {
            return false;
        }
        match &self.list.project {
            Some(project) => summary.cwd.as_deref() == Some(project.as_str()),
            None => !self.projects.iter().any(|project| {
                project.hidden && summary.cwd.as_deref() == Some(project.path.as_str())
            }),
        }
    }

    fn merge_summaries(&mut self, summaries: Vec<ThreadSummary>) {
        for summary in summaries {
            if let Some(thread) = self.thread.as_mut()
                && thread.id == summary.id
            {
                thread.summary = Some(summary.clone());
            }
            let listed = self.listed(&summary);
            let threads = &mut self.list.threads;
            match threads.iter().position(|known| known.id == summary.id) {
                Some(position) if listed => threads[position] = summary,
                Some(position) => {
                    threads.remove(position);
                }
                None if listed && self.list.loaded => threads.push(summary),
                None => {}
            }
        }
        self.list
            .threads
            .sort_by_key(|summary| std::cmp::Reverse(summary.updated_at));
        self.touch();
    }

    // --- open thread ----------------------------------------------------------------------

    /// Opens a thread and subscribes to its events. A previously open thread is closed.
    pub fn open_thread(&mut self, thread_id: &str) {
        if self
            .thread
            .as_ref()
            .is_some_and(|thread| thread.id == thread_id)
        {
            return;
        }
        self.close_thread();
        let generation = self.next_generation();
        let mut thread = OpenThread::new(thread_id.to_owned(), generation);
        thread.summary = self
            .list
            .threads
            .iter()
            .find(|summary| summary.id == thread_id)
            .cloned();
        self.thread = Some(thread);
        self.touch();
        self.send_open(thread_id.to_owned(), generation);
    }

    fn send_open(&mut self, thread_id: String, generation: u64) {
        if self.ready().is_err() {
            if let Some(thread) = self.thread.as_mut() {
                thread.loading = false;
            }
            return;
        }
        let params = ThreadOpenParams {
            thread_id: thread_id.clone(),
            limit: Some(OPEN_PAGE),
            defer_terminal_output: Some(true),
        };
        self.request(
            "threads.open",
            &params,
            ReplyKind::ThreadOpen,
            Pending::Open {
                thread_id,
                generation,
            },
        );
    }

    /// Loads a fresh snapshot while keeping the current one on screen. Used after a missed
    /// event, a reconnect, `app.resync` or `history_changed`.
    pub fn reopen_thread(&mut self) {
        let generation = self.next_generation();
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        thread.generation = generation;
        thread.loading = true;
        thread.loading_older = false;
        let thread_id = thread.id.clone();
        self.touch();
        self.send_open(thread_id, generation);
    }

    /// Leaves the thread and unsubscribes. The agent keeps running.
    pub fn close_thread(&mut self) {
        let Some(thread) = self.thread.take() else {
            return;
        };
        self.touch();
        if self.ready().is_ok() {
            let params = ThreadIdParams {
                thread_id: thread.id,
            };
            self.request("threads.close", &params, ReplyKind::Empty, Pending::Close);
        }
    }

    /// Loads the page before the oldest item on screen.
    pub fn load_older(&mut self) {
        if self.ready().is_err() {
            return;
        }
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        let Some(timeline) = thread.timeline.as_ref() else {
            return;
        };
        if thread.loading || thread.loading_older || !timeline.has_more() {
            return;
        }
        let Some(before) = timeline.oldest_ordinal() else {
            return;
        };
        let snapshot_seq = timeline.snapshot_seq();
        thread.loading_older = true;
        let params = ThreadItemsParams {
            thread_id: thread.id.clone(),
            before,
            limit: Some(OLDER_PAGE),
            defer_terminal_output: Some(true),
            snapshot_seq: Some(snapshot_seq),
        };
        let pending = Pending::Older {
            thread_id: thread.id.clone(),
            generation: thread.generation,
            snapshot_seq,
        };
        self.request("threads.items", &params, ReplyKind::ThreadItems, pending);
        self.touch();
    }

    fn current_thread(&mut self, thread_id: &str, generation: u64) -> Option<&mut OpenThread> {
        self.thread
            .as_mut()
            .filter(|thread| thread.id == thread_id && thread.generation == generation)
    }

    fn on_thread_event(&mut self, thread_id: &str, seq: u64, event: Option<ThreadEvent>) {
        let Some(thread) = self.thread.as_mut().filter(|thread| thread.id == thread_id) else {
            return;
        };
        let Some(timeline) = thread.timeline.as_mut() else {
            return;
        };
        let applied = match &event {
            Some(event) => timeline.apply(seq, event),
            None => timeline.skip(seq),
        };
        match applied {
            Applied::Stale => return,
            Applied::Gap => {
                if !thread.loading {
                    self.reopen_thread();
                }
                return;
            }
            Applied::Changed => {}
        }
        match event {
            Some(ThreadEvent::Summary { thread: summary }) => {
                self.merge_summaries(vec![summary]);
            }
            Some(ThreadEvent::Options { options }) => {
                thread.options = options;
                if let Some(change) = &thread.option_change
                    && let Some(option) = thread
                        .options
                        .iter_mut()
                        .find(|option| option.id == change.option_id)
                {
                    option.current_value = change.value.clone();
                }
            }
            Some(ThreadEvent::Commands { commands }) => thread.commands = commands,
            Some(ThreadEvent::Usage { usage }) => thread.usage = usage,
            Some(ThreadEvent::Queue { messages }) => thread.queue = messages,
            Some(ThreadEvent::ItemAdded { item } | ThreadEvent::ItemUpdated { item }) => {
                if let ItemKind::Request(request) = &item.kind
                    && request.resolution.is_some()
                {
                    thread.responding.remove(&request.request_id);
                }
            }
            Some(ThreadEvent::TextDelta { .. }) | None => {}
        }
        self.touch();
    }

    // --- events ---------------------------------------------------------------------------

    fn on_event(&mut self, event: ServerEvent) {
        match event {
            ServerEvent::AppResync {} => {
                self.refresh();
                self.reopen_thread();
            }
            ServerEvent::Thread {
                thread_id,
                seq,
                event,
            } => self.on_thread_event(&thread_id, seq, Some(event)),
            ServerEvent::ThreadCompleted { thread } => self.merge_summaries(vec![thread]),
            ServerEvent::ThreadsUpserted { threads } => self.merge_summaries(threads),
            ServerEvent::ThreadsRemoved { thread_ids } => {
                self.list
                    .threads
                    .retain(|summary| !thread_ids.contains(&summary.id));
                if self
                    .thread
                    .as_ref()
                    .is_some_and(|thread| thread_ids.contains(&thread.id))
                {
                    self.thread = None;
                    self.notify(
                        NoticeKind::Info,
                        "This conversation was removed on the host.",
                    );
                }
                self.touch();
            }
            ServerEvent::AgentsUpdated { agents } => {
                self.agents = agents;
                self.touch();
            }
            ServerEvent::AgentChanged { agent } => {
                if let Some(known) = self.agents.iter_mut().find(|known| known.id == agent.id) {
                    *known = agent;
                    self.touch();
                }
            }
            ServerEvent::ProjectsUpdated { projects } => {
                self.projects = projects;
                self.touch();
            }
            _ => {}
        }
    }

    // --- replies --------------------------------------------------------------------------

    fn on_reply(&mut self, id: u64, result: Result<Reply, Failure>) {
        let Some(pending) = self.pending.remove(&id) else {
            return;
        };
        match pending {
            Pending::Agents => {
                if let Ok(Reply::Agents(result)) = result {
                    self.agents = result.agents;
                    if self.new_thread.cwd.is_some() && self.new_thread.agent_id.is_none() {
                        self.pick_default_agent();
                    }
                }
            }
            Pending::Projects => {
                if let Ok(Reply::Projects(result)) = result {
                    self.projects = result.projects;
                }
            }
            Pending::Threads { generation, more } => {
                self.on_threads(generation, more, result);
            }
            Pending::Open {
                thread_id,
                generation,
            } => self.on_open(&thread_id, generation, result),
            Pending::Older {
                thread_id,
                generation,
                snapshot_seq,
            } => self.on_older(&thread_id, generation, snapshot_seq, result),
            Pending::Submit {
                key,
                client_message_id,
                recover,
            } => self.on_submit(&key, &client_message_id, recover, result),
            Pending::Interrupt { thread_id } => {
                if let Some(thread) = self.thread.as_mut().filter(|thread| thread.id == thread_id) {
                    thread.interrupting = false;
                }
                if let Err(failure) = result {
                    self.notify(NoticeKind::Error, format!("Could not stop: {failure}"));
                }
            }
            Pending::Respond {
                thread_id,
                request_id,
            } => {
                if let Err(failure) = result {
                    if let Some(thread) =
                        self.thread.as_mut().filter(|thread| thread.id == thread_id)
                    {
                        thread.responding.remove(&request_id);
                    }
                    self.notify(
                        NoticeKind::Error,
                        format!("The answer was not delivered: {failure}"),
                    );
                }
            }
            Pending::SetOption {
                thread_id,
                option_id,
            } => self.on_set_option(&thread_id, &option_id, result),
            Pending::AgentOptions { generation } => {
                if self.new_thread.generation != generation {
                    return;
                }
                self.new_thread.loading = false;
                match result {
                    Ok(Reply::AgentOptions(options)) => self.new_thread.options = Some(options),
                    Err(failure) => {
                        self.notify(
                            NoticeKind::Error,
                            format!("Could not load options: {failure}"),
                        );
                    }
                    Ok(_) => {}
                }
            }
            Pending::Files { generation } => {
                if self.files.generation != generation {
                    return;
                }
                self.files.loading = false;
                match result {
                    Ok(Reply::Files(entries)) => {
                        self.files.entries = entries;
                        self.files.error = None;
                    }
                    Err(failure) => self.files.error = Some(failure.to_string()),
                    Ok(_) => {}
                }
            }
            Pending::GitStatus { generation } => {
                if self.files.generation != generation {
                    return;
                }
                match result {
                    Ok(Reply::GitStatus(status)) => self.files.status = Some(status),
                    Err(failure) => self.files.error = Some(failure.to_string()),
                    Ok(_) => {}
                }
            }
            Pending::Preview { generation, path } => {
                let Some(preview) =
                    self.files.preview.as_mut().filter(|preview| {
                        preview.path == path && self.files.generation == generation
                    })
                else {
                    return;
                };
                preview.loading = false;
                match result {
                    Ok(Reply::File(file)) => preview.file = Some(*file),
                    Ok(Reply::GitDiff(diff)) => preview.diff = Some(*diff),
                    Err(failure) => preview.error = Some(failure.to_string()),
                    Ok(_) => {}
                }
            }
            Pending::Revoke => match result {
                Ok(_) => self.revoked = true,
                Err(failure) => {
                    self.notify(
                        NoticeKind::Error,
                        format!("The host did not revoke this device: {failure}"),
                    );
                }
            },
            Pending::Close | Pending::Presence => {}
        }
        self.touch();
    }

    fn on_threads(&mut self, generation: u64, more: bool, result: Result<Reply, Failure>) {
        if self.list.generation != generation {
            return;
        }
        self.list.loading = false;
        match result {
            Ok(Reply::ThreadsList(page)) => {
                let hidden: Vec<String> = self
                    .projects
                    .iter()
                    .filter(|project| project.hidden)
                    .map(|project| project.path.clone())
                    .collect();
                let fresh = page.threads.into_iter().filter(|summary| {
                    self.list.project.is_some()
                        || !summary.cwd.as_ref().is_some_and(|cwd| hidden.contains(cwd))
                });
                if more {
                    let known: HashSet<String> = self
                        .list
                        .threads
                        .iter()
                        .map(|summary| summary.id.clone())
                        .collect();
                    let fresh: Vec<_> = fresh
                        .filter(|summary| !known.contains(&summary.id))
                        .collect();
                    self.list.threads.extend(fresh);
                } else {
                    self.list.threads = fresh.collect();
                }
                self.list.next_cursor = page.next_cursor;
                self.list.loaded = true;
            }
            Err(Failure::Disconnected | Failure::NotSent) => {}
            Err(failure) => {
                self.notify(
                    NoticeKind::Error,
                    format!("Could not list conversations: {failure}"),
                );
            }
            Ok(_) => {}
        }
    }

    fn on_open(&mut self, thread_id: &str, generation: u64, result: Result<Reply, Failure>) {
        let viewing = self
            .thread
            .as_ref()
            .is_some_and(|thread| thread.id == thread_id);
        let Some(thread) = self.current_thread(thread_id, generation) else {
            // The user left before the snapshot arrived; the host subscribed us anyway.
            if !viewing && result.is_ok() && self.ready().is_ok() {
                let params = ThreadIdParams {
                    thread_id: thread_id.to_owned(),
                };
                self.request("threads.close", &params, ReplyKind::Empty, Pending::Close);
            }
            return;
        };
        match result {
            Ok(Reply::ThreadOpen(snapshot)) => thread.apply_snapshot(*snapshot),
            Err(Failure::Disconnected | Failure::NotSent) => thread.loading = false,
            Err(failure) => {
                thread.loading = false;
                thread.error = Some(failure.to_string());
            }
            Ok(_) => thread.loading = false,
        }
    }

    fn on_older(
        &mut self,
        thread_id: &str,
        generation: u64,
        snapshot_seq: u64,
        result: Result<Reply, Failure>,
    ) {
        let Some(thread) = self.current_thread(thread_id, generation) else {
            return;
        };
        thread.loading_older = false;
        let Some(timeline) = thread
            .timeline
            .as_mut()
            .filter(|timeline| timeline.snapshot_seq() == snapshot_seq)
        else {
            return;
        };
        match result {
            Ok(Reply::ThreadItems(page)) => {
                thread.prepended += timeline.prepend(page.items, page.has_more);
            }
            Err(failure) if failure.code() == Some(ErrorCode::HistoryChanged) => {
                self.reopen_thread();
            }
            Err(Failure::Disconnected | Failure::NotSent) => {}
            Err(failure) => {
                self.notify(
                    NoticeKind::Error,
                    format!("Could not load older messages: {failure}"),
                );
            }
            Ok(_) => {}
        }
    }

    // --- composer -------------------------------------------------------------------------

    /// Replaces the text of a draft. Ignored while a submit is unresolved.
    pub fn set_draft_text(&mut self, key: &str, text: &str) {
        let draft = self.drafts.entry(key.to_owned()).or_default();
        if draft.is_locked() || draft.text == text {
            return;
        }
        draft.text = text.to_owned();
        self.touch();
    }

    /// Attaches a host file by its path inside the project. The `@path` mention goes into the
    /// text, which reaches the agent as typed; the `file` block is only a hint next to it.
    pub fn attach_file(&mut self, key: &str, path: &str) {
        let draft = self.drafts.entry(key.to_owned()).or_default();
        if draft.is_locked() || draft.files.iter().any(|known| known == path) {
            return;
        }
        let mention = format!("@{path}");
        if !draft.text.split_whitespace().any(|word| word == mention) {
            if !draft.text.is_empty() && !draft.text.ends_with(char::is_whitespace) {
                draft.text.push(' ');
            }
            draft.text.push_str(&mention);
            draft.text.push(' ');
        }
        draft.files.push(path.to_owned());
        self.touch();
    }

    pub fn detach_file(&mut self, key: &str, path: &str) {
        if let Some(draft) = self.drafts.get_mut(key)
            && !draft.is_locked()
        {
            draft.files.retain(|known| known != path);
            self.touch();
        }
    }

    /// Sends the draft of the open thread.
    pub fn send(&mut self) -> Result<(), Refusal> {
        self.ready()?;
        let thread_id = self.thread.as_ref().ok_or(Refusal::NoThread)?.id.clone();
        let draft = self.drafts.entry(thread_id.clone()).or_default();
        if draft.is_locked() {
            return Err(Refusal::Busy);
        }
        if draft.is_blank() {
            return Err(Refusal::Empty);
        }
        let attempt = Attempt {
            client_message_id: random::client_message_id(),
            content: draft.content(),
            target: Target::Send { thread_id },
            delivery: Delivery::Sending,
        };
        draft.attempt = Some(attempt.clone());
        let key = attempt_key(&attempt.target);
        self.submit(&key, &attempt, false);
        Ok(())
    }

    fn submit(&mut self, key: &str, attempt: &Attempt, recover: bool) {
        let recover_only = recover.then_some(true);
        let pending = Pending::Submit {
            key: key.to_owned(),
            client_message_id: attempt.client_message_id.clone(),
            recover,
        };
        match &attempt.target {
            Target::Send { thread_id } => {
                let params = ThreadSendParams {
                    thread_id: thread_id.clone(),
                    content: attempt.content.clone(),
                    mode: None,
                    client_message_id: Some(attempt.client_message_id.clone()),
                    recover_only,
                };
                self.request("threads.send", &params, ReplyKind::Empty, pending);
            }
            Target::Start {
                agent_id,
                cwd,
                options,
            } => {
                let params = ThreadStartParams {
                    agent_id: agent_id.clone(),
                    cwd: cwd.clone(),
                    content: attempt.content.clone(),
                    options: options.clone(),
                    client_message_id: Some(attempt.client_message_id.clone()),
                    recover_only,
                };
                self.request("threads.start", &params, ReplyKind::Thread, pending);
            }
        }
        self.touch();
    }

    /// Asks the host about every submit whose answer was lost. Never resubmits.
    fn recover_attempts(&mut self) {
        let mut checks = Vec::new();
        for (key, draft) in &mut self.drafts {
            if let Some(attempt) = draft
                .attempt
                .as_mut()
                .filter(|attempt| attempt.delivery == Delivery::Unconfirmed)
            {
                attempt.delivery = Delivery::Checking;
                checks.push((key.clone(), attempt.clone()));
            }
        }
        checks.sort_by(|left, right| left.0.cmp(&right.0));
        for (key, attempt) in checks {
            self.submit(&key, &attempt, true);
        }
    }

    fn on_submit(
        &mut self,
        key: &str,
        client_message_id: &str,
        recover: bool,
        result: Result<Reply, Failure>,
    ) {
        let Some(draft) = self.drafts.get_mut(key) else {
            return;
        };
        let Some(attempt) = draft
            .attempt
            .as_mut()
            .filter(|attempt| attempt.client_message_id == client_message_id)
        else {
            return;
        };
        match result {
            Ok(reply) => {
                let started = matches!(attempt.target, Target::Start { .. });
                self.drafts.remove(key);
                if started && let Reply::Thread(result) = reply {
                    let thread_id = result.thread.id.clone();
                    self.merge_summaries(vec![result.thread.clone()]);
                    self.started = Some(thread_id.clone());
                    self.open_thread(&thread_id);
                    if let Some(thread) = self.thread.as_mut()
                        && thread.summary.is_none()
                    {
                        thread.summary = Some(result.thread);
                    }
                }
            }
            Err(Failure::Disconnected) => {
                attempt.delivery = Delivery::Unconfirmed;
                self.notify(
                    NoticeKind::Info,
                    "The connection dropped while sending. Arco will check whether the host got the message; it will not resend it.",
                );
            }
            Err(failure) if failure.code() == Some(ErrorCode::DeliveryUnknown) => {
                if recover {
                    attempt.delivery = Delivery::Unknown;
                    self.notify(
                        NoticeKind::Error,
                        "The host cannot confirm this message. Check the conversation before sending it again.",
                    );
                } else {
                    attempt.delivery = Delivery::Checking;
                    let attempt = attempt.clone();
                    self.submit(key, &attempt, true);
                }
            }
            Err(failure) if recover => {
                attempt.delivery = Delivery::Unknown;
                self.notify(
                    NoticeKind::Error,
                    format!("Could not confirm delivery: {failure}"),
                );
            }
            Err(failure) => {
                draft.attempt = None;
                self.notify(NoticeKind::Error, format!("Not sent: {failure}"));
            }
        }
    }

    /// After an unconfirmed send, keep the text but forget the old receipt. The next send uses a
    /// new `clientMessageId`, so the user takes the duplicate risk explicitly.
    pub fn release_unknown(&mut self, key: &str) {
        if let Some(draft) = self.drafts.get_mut(key)
            && draft
                .attempt
                .as_ref()
                .is_some_and(|attempt| attempt.delivery == Delivery::Unknown)
        {
            draft.attempt = None;
            self.touch();
        }
    }

    /// Drafts and unresolved receipts, for keeping across app restarts.
    pub fn export_drafts(&self) -> BTreeMap<String, Draft> {
        self.drafts
            .iter()
            .filter(|(_, draft)| !draft.is_blank() || draft.attempt.is_some())
            .map(|(key, draft)| {
                let mut draft = draft.clone();
                if let Some(attempt) = draft.attempt.as_mut()
                    && matches!(attempt.delivery, Delivery::Sending | Delivery::Checking)
                {
                    attempt.delivery = Delivery::Unconfirmed;
                }
                (key.clone(), draft)
            })
            .collect()
    }

    /// Restores drafts saved by [`Self::export_drafts`]. Unconfirmed receipts are checked once the
    /// host is reachable.
    pub fn import_drafts(&mut self, drafts: BTreeMap<String, Draft>) {
        self.drafts.extend(drafts);
        if self.link == Link::Ready {
            self.recover_attempts();
        }
        self.touch();
    }

    // --- controls -------------------------------------------------------------------------

    /// Stops the running turn.
    pub fn interrupt(&mut self) -> Result<(), Refusal> {
        self.ready()?;
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        if thread.interrupting {
            return Err(Refusal::Busy);
        }
        thread.interrupting = true;
        let thread_id = thread.id.clone();
        let params = ThreadIdParams {
            thread_id: thread_id.clone(),
        };
        self.request(
            "threads.interrupt",
            &params,
            ReplyKind::Empty,
            Pending::Interrupt { thread_id },
        );
        self.touch();
        Ok(())
    }

    /// Answers a permission request or questions of the open thread. Only a request that is
    /// still pending in this thread, with one of its own option or question IDs, is sent.
    pub fn respond(
        &mut self,
        request_id: &str,
        resolution: RequestResolution,
    ) -> Result<(), Refusal> {
        self.ready()?;
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        let request = thread
            .timeline
            .as_ref()
            .and_then(|timeline| {
                timeline
                    .pending_requests()
                    .find(|request| request.request_id == request_id)
            })
            .ok_or(Refusal::NotPending)?;
        if thread.responding.contains(request_id) {
            return Err(Refusal::Busy);
        }
        validate_resolution(&request.body, &resolution)?;
        thread.responding.insert(request_id.to_owned());
        let params = ThreadRespondParams {
            thread_id: thread.id.clone(),
            request_id: request_id.to_owned(),
            resolution,
        };
        let pending = Pending::Respond {
            thread_id: thread.id.clone(),
            request_id: request_id.to_owned(),
        };
        self.request("threads.respond", &params, ReplyKind::Empty, pending);
        self.touch();
        Ok(())
    }

    /// Changes a thread option such as the model. The screen shows the new value at once and
    /// restores the last confirmed one if the host refuses.
    pub fn set_option(
        &mut self,
        option_id: &str,
        value: &str,
        confirmed: bool,
    ) -> Result<(), Refusal> {
        self.ready()?;
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        if thread.option_change.is_some() {
            return Err(Refusal::Busy);
        }
        let option = thread
            .options
            .iter_mut()
            .find(|option| option.id == option_id)
            .ok_or(Refusal::UnknownOption)?;
        let choice = option
            .choices
            .iter()
            .find(|choice| choice.value == value)
            .ok_or(Refusal::UnknownOption)?;
        if choice.danger && !confirmed {
            return Err(Refusal::NeedsConfirmation);
        }
        if option.current_value == value {
            return Ok(());
        }
        let previous = std::mem::replace(&mut option.current_value, value.to_owned());
        thread.option_change = Some(OptionChange {
            option_id: option_id.to_owned(),
            previous,
            value: value.to_owned(),
        });
        let params = ThreadSetOptionParams {
            thread_id: thread.id.clone(),
            option_id: option_id.to_owned(),
            value: value.to_owned(),
        };
        let pending = Pending::SetOption {
            thread_id: thread.id.clone(),
            option_id: option_id.to_owned(),
        };
        self.request("threads.setOption", &params, ReplyKind::Options, pending);
        self.touch();
        Ok(())
    }

    fn on_set_option(&mut self, thread_id: &str, option_id: &str, result: Result<Reply, Failure>) {
        let Some(thread) = self.thread.as_mut().filter(|thread| thread.id == thread_id) else {
            return;
        };
        let Some(change) = thread
            .option_change
            .take()
            .filter(|change| change.option_id == option_id)
        else {
            return;
        };
        match result {
            Ok(Reply::Options(result)) => {
                thread.options = result.options;
                let kept = thread
                    .options
                    .iter()
                    .find(|option| option.id == option_id)
                    .map(|option| option.current_value.clone());
                if kept.as_deref() != Some(change.value.as_str()) {
                    self.notify(NoticeKind::Info, "The agent kept its previous setting.");
                }
            }
            result => {
                if let Some(option) = thread
                    .options
                    .iter_mut()
                    .find(|option| option.id == option_id && option.current_value == change.value)
                {
                    option.current_value = change.previous;
                }
                let reason = match result {
                    Err(failure) => failure.to_string(),
                    Ok(_) => "unexpected answer".to_owned(),
                };
                self.notify(
                    NoticeKind::Error,
                    format!("The setting was not changed: {reason}"),
                );
            }
        }
    }

    // --- new conversation -----------------------------------------------------------------

    /// Prepares the new-conversation form for a project folder.
    pub fn begin_new_thread(&mut self, cwd: &str) {
        if self.new_thread.cwd.as_deref() != Some(cwd) {
            self.new_thread = NewThread {
                cwd: Some(cwd.to_owned()),
                generation: self.new_thread.generation,
                ..Default::default()
            };
        }
        if self.new_thread.agent_id.is_none() {
            self.pick_default_agent();
        }
        self.touch();
    }

    fn pick_default_agent(&mut self) {
        let usable = |agent: &&AgentInfo| agent.installed && agent.error.is_none();
        let agent = self
            .agents
            .iter()
            .filter(usable)
            .find(|agent| agent.auth.state == AuthState::Ok)
            .or_else(|| self.agents.iter().find(usable))
            .map(|agent| agent.id.clone());
        if let Some(agent_id) = agent {
            self.choose_agent(&agent_id);
        }
    }

    /// Selects the agent for the new conversation and loads its options.
    pub fn choose_agent(&mut self, agent_id: &str) {
        let generation = self.next_generation();
        let form = &mut self.new_thread;
        form.agent_id = Some(agent_id.to_owned());
        form.options = None;
        form.selected.clear();
        form.generation = generation;
        self.load_new_options(false);
    }

    /// Asks the agent itself for its options. This may prepare the session the next start uses.
    pub fn prepare_new_options(&mut self) {
        self.load_new_options(true);
    }

    fn load_new_options(&mut self, prepare: bool) {
        let generation = self.next_generation();
        let form = &mut self.new_thread;
        let Some(agent_id) = form.agent_id.clone() else {
            return;
        };
        form.generation = generation;
        form.loading = true;
        let params = AgentOptionsParams {
            agent_id,
            cwd: form.cwd.clone(),
            selected: (!form.selected.is_empty()).then(|| form.selected.clone()),
            prepare: prepare.then_some(true),
        };
        self.touch();
        if self.ready().is_err() {
            self.new_thread.loading = false;
            return;
        }
        self.request(
            "agents.options",
            &params,
            ReplyKind::AgentOptions,
            Pending::AgentOptions { generation },
        );
    }

    /// Changes one option of the new conversation. Dependent options reload for the choice.
    pub fn set_new_option(
        &mut self,
        option_id: &str,
        value: &str,
        confirmed: bool,
    ) -> Result<(), Refusal> {
        let option = self
            .new_thread
            .options
            .as_ref()
            .and_then(|options| options.options.iter().find(|option| option.id == option_id))
            .ok_or(Refusal::UnknownOption)?;
        let choice = option
            .choices
            .iter()
            .find(|choice| choice.value == value)
            .ok_or(Refusal::UnknownOption)?;
        if choice.danger && !confirmed {
            return Err(Refusal::NeedsConfirmation);
        }
        self.new_thread
            .selected
            .insert(option_id.to_owned(), value.to_owned());
        self.load_new_options(false);
        Ok(())
    }

    /// Starts a conversation with the new-conversation draft as its first message.
    pub fn start_thread(&mut self) -> Result<(), Refusal> {
        self.ready()?;
        let form = &self.new_thread;
        let (Some(cwd), Some(agent_id)) = (form.cwd.clone(), form.agent_id.clone()) else {
            return Err(Refusal::NoAgent);
        };
        let options = form.selected.clone();
        let draft = self.drafts.entry(NEW_THREAD.to_owned()).or_default();
        if draft.is_locked() {
            return Err(Refusal::Busy);
        }
        if draft.is_blank() {
            return Err(Refusal::Empty);
        }
        let attempt = Attempt {
            client_message_id: random::client_message_id(),
            content: draft.content(),
            target: Target::Start {
                agent_id,
                cwd,
                options,
            },
            delivery: Delivery::Sending,
        };
        draft.attempt = Some(attempt.clone());
        self.submit(NEW_THREAD, &attempt, false);
        Ok(())
    }

    // --- workspace ------------------------------------------------------------------------

    /// Lists one directory of a project. Paths are relative to `cwd`.
    pub fn browse(&mut self, cwd: &str, dir: &str) {
        let generation = self.next_generation();
        let same_project = self.files.cwd.as_deref() == Some(cwd);
        self.files = Files {
            cwd: Some(cwd.to_owned()),
            dir: dir.to_owned(),
            loading: true,
            status: if same_project {
                self.files.status.take()
            } else {
                None
            },
            generation,
            ..Default::default()
        };
        self.touch();
        if self.ready().is_err() {
            self.files.loading = false;
            return;
        }
        let params = WorkspaceFileParams {
            cwd: cwd.to_owned(),
            path: dir.to_owned(),
        };
        self.request(
            "workspace.listFiles",
            &params,
            ReplyKind::Files,
            Pending::Files { generation },
        );
        if !same_project {
            let params = WorkspacePathParams {
                cwd: cwd.to_owned(),
            };
            self.request(
                "workspace.gitStatus",
                &params,
                ReplyKind::GitStatus,
                Pending::GitStatus { generation },
            );
        }
    }

    /// Reloads the Git summary of the browsed project.
    pub fn refresh_git_status(&mut self) {
        let Some(cwd) = self.files.cwd.clone() else {
            return;
        };
        if self.ready().is_err() {
            return;
        }
        let generation = self.files.generation;
        let params = WorkspacePathParams { cwd };
        self.request(
            "workspace.gitStatus",
            &params,
            ReplyKind::GitStatus,
            Pending::GitStatus { generation },
        );
    }

    /// Shows a read-only preview of a file in the browsed project.
    pub fn preview_file(&mut self, path: &str) {
        self.open_preview(path, false);
    }

    /// Shows the uncommitted Git changes of one file.
    pub fn preview_diff(&mut self, path: &str) {
        self.open_preview(path, true);
    }

    fn open_preview(&mut self, path: &str, diff: bool) {
        let Some(cwd) = self.files.cwd.clone() else {
            return;
        };
        let generation = self.files.generation;
        self.files.preview = Some(Preview {
            path: path.to_owned(),
            loading: true,
            ..Default::default()
        });
        self.touch();
        if self.ready().is_err() {
            if let Some(preview) = self.files.preview.as_mut() {
                preview.loading = false;
                preview.error = Some(Refusal::Offline.to_string());
            }
            return;
        }
        let pending = Pending::Preview {
            generation,
            path: path.to_owned(),
        };
        if diff {
            let params = GitDiffParams {
                cwd,
                path: path.to_owned(),
            };
            self.request("workspace.gitDiff", &params, ReplyKind::GitDiff, pending);
        } else {
            let params = WorkspaceFileParams {
                cwd,
                path: path.to_owned(),
            };
            self.request("workspace.readFile", &params, ReplyKind::File, pending);
        }
    }

    pub fn close_preview(&mut self) {
        if self.files.preview.take().is_some() {
            self.touch();
        }
    }

    // --- pairing --------------------------------------------------------------------------

    /// Asks the host to forget this device. Once it confirms, [`Self::is_revoked`] turns true.
    pub fn revoke(&mut self) -> Result<(), Refusal> {
        self.ready()?;
        let params = RemoteRevokeParams {
            device_id: self.device_id.clone(),
        };
        self.request(
            "remote.revokeDevice",
            &params,
            ReplyKind::Remote,
            Pending::Revoke,
        );
        Ok(())
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;

fn attempt_key(target: &Target) -> String {
    match target {
        Target::Send { thread_id } => thread_id.clone(),
        Target::Start { .. } => NEW_THREAD.to_owned(),
    }
}

/// Accepts only the request's own option IDs, or answers keyed by its own question IDs.
fn validate_resolution(body: &RequestBody, resolution: &RequestResolution) -> Result<(), Refusal> {
    match (body, resolution) {
        (_, RequestResolution::Cancelled) => Ok(()),
        (RequestBody::Permission { options }, RequestResolution::Selected { option_id }) => options
            .iter()
            .any(|option| &option.id == option_id)
            .then_some(())
            .ok_or(Refusal::UnknownOption),
        (RequestBody::Questions { questions }, RequestResolution::Answered { answers }) => {
            if answers
                .keys()
                .any(|id| !questions.iter().any(|question| &question.id == id))
            {
                return Err(Refusal::UnknownOption);
            }
            for question in questions {
                let values = answers.get(&question.id).ok_or(Refusal::Incomplete)?;
                let choices = values
                    .iter()
                    .filter(|value| {
                        question
                            .choices
                            .iter()
                            .any(|choice| &choice.label == *value)
                    })
                    .count();
                let free = values.len() - choices;
                if values.is_empty() || values.iter().any(|value| value.trim().is_empty()) {
                    return Err(Refusal::Incomplete);
                }
                if (free > 0 && !question.allow_free_text)
                    || free > 1
                    || (!question.multi_select && choices > 1)
                {
                    return Err(Refusal::UnknownOption);
                }
            }
            Ok(())
        }
        _ => Err(Refusal::UnknownOption),
    }
}
