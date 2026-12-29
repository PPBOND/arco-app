//! The state of one paired host as the screens see it.
//!
//! [`Session`] changes in response to two inputs: user actions (its methods) and [`NetEvent`]s
//! from the connection thread. Both may queue requests in the outbox, which the app forwards to
//! the connection. Each reply is matched to its request and checked against the state it was
//! meant for (thread, generation, snapshot), so a late answer never lands on another screen.
//!
//! Sending follows `docs/API.md`: every new message gets a fresh `clientMessageId`; when the
//! answer is lost the session only asks again with `recoverOnly`, and it never resubmits on its
//! own. The submitted message leaves the composer while the host confirms delivery.
//!
//! Through a relay the host also guards answers and stops (`relayActionsV1`): an answer names
//! the attached session's incarnation and the action ID of that request occurrence, a stop names
//! the running turn. The session keeps these [`RelayGuards`] from the snapshot and refreshes them
//! with `threads.relayActions` after events that can change them.

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    sync::Arc,
    time::Duration,
};

use arco_proto::{
    AgentInfo, AgentKind, AuthState, ConfigCategory, ConfigOption, ContentBlock, ItemKind, Project,
    QueuedMessage, RequestBody, RequestResolution, SlashCommand, ThreadEvent, ThreadSummary,
    ThreadUsage,
    rpc::{
        AgentOptionsParams, AgentOptionsResult, AppInfo, Empty, ErrorCode, FsEntry, GitDiffParams,
        GitDiffResult, GitStatusResult, PresenceParams, RelayActions, RelayInterruptParams,
        RelayRespondParams, RemoteRevokeParams, ServerEvent, ThreadIdParams, ThreadItemsParams,
        ThreadOpenParams, ThreadOpenResult, ThreadQueueCancelParams, ThreadRespondParams,
        ThreadSendMode, ThreadSendParams, ThreadSetOptionParams, ThreadStartParams,
        ThreadsListParams, WorkspaceFileParams, WorkspaceFileResult, WorkspacePathParams,
    },
};
use base64::{Engine, engine::general_purpose::STANDARD as BASE64_STANDARD};
use serde::{Deserialize, Serialize};

use crate::{
    net::{NetEvent, TextDeltas},
    options, random,
    rpc::{Failure, Reply, ReplyKind},
    timeline::{Applied, Timeline},
    tr, trf,
};

/// Newest items requested when a thread opens. Older pages load on demand.
pub const OPEN_PAGE: u32 = 100;
pub const OLDER_PAGE: u32 = 100;
pub const LIST_PAGE: u32 = 50;
/// Newest conversations of all projects the home tree groups under their projects.
pub const RECENT_PAGE: u32 = 100;
/// Phone images one message may carry, and the largest encoded image. The apps scale photos down
/// to at most 1568 px on the long side first, which keeps a JPEG well below the limit.
pub const MAX_IMAGES: usize = 4;
pub const MAX_IMAGE_BYTES: usize = 4 * 1024 * 1024;
/// Image types sent inline as `image` blocks.
pub const IMAGE_TYPES: [&str; 4] = ["image/jpeg", "image/png", "image/gif", "image/webp"];

/// Queued thread events the UI applies in a batch. A larger backlog, for example after the app
/// sat in the background during a long reply, is dropped and the open thread reloads instead.
pub const BACKLOG_LIMIT: usize = 2048;

/// Draft key of the new-conversation composer of one project. Thread IDs are
/// `<agentId>:<nativeId>` with a non-empty agent ID, so the leading colon never collides.
pub fn new_thread_key(cwd: &str) -> String {
    format!(":new:{cwd}")
}

/// One request ready for the connection thread.
#[derive(Debug, Clone, Serialize)]
pub struct Outgoing {
    pub id: u64,
    #[serde(skip)]
    pub kind: ReplyKind,
    pub method: String,
    pub params: serde_json::Value,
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

/// How a message sent while a turn runs reaches the agent (`threads.send` `mode`). Outside a
/// turn every mode simply starts the next one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SendMode {
    /// The host decides: into the running turn when the agent takes input mid-turn and nothing
    /// waits in the queue, otherwise after the turn.
    #[default]
    Default,
    /// Into the running turn now, ahead of waiting messages. A turn that cannot take input
    /// gets it queued instead.
    Steer,
    /// After the running turn, behind the messages already waiting.
    Queue,
}

impl SendMode {
    fn wire(self) -> Option<ThreadSendMode> {
        match self {
            Self::Default => None,
            Self::Steer => Some(ThreadSendMode::Steer),
            Self::Queue => Some(ThreadSendMode::Queue),
        }
    }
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
    /// The message before this one was not confirmed or not sent, and waits for the user.
    Unsettled,
    NoThread,
    /// The request was already answered or is not in this thread.
    NotPending,
    UnknownOption,
    Incomplete,
    /// The choice relaxes the agent's safeguards and needs explicit confirmation.
    NeedsConfirmation,
    NoAgent,
    /// The conversation is reloading after a reconnect or a missed event; what is on screen may
    /// be out of date until it arrives.
    Syncing,
    /// The queued message already left the queue.
    NotQueued,
    /// The agent of this conversation does not accept images.
    NoImageInput,
    TooManyImages,
    /// The image is too large or not a supported type.
    BadImage,
    /// Through the relay, an earlier answer to this request may already have been applied. The
    /// host decides; the request settles or becomes answerable again.
    Uncertain,
    /// Through the relay, the host lists no action for this request, so it can only be handled
    /// on the computer.
    OnHost,
    /// The conversation's agent does not offer this operation.
    Unsupported,
    /// The operation needs the running turn to end first.
    Running,
    /// The message left the conversation.
    Gone,
    /// An image of the queued message could not come back into the composer.
    ImageLost,
    /// The draft has no room for the pictures of the message an edit would put back.
    NoImageRoom,
    /// The saved drafts of this host cannot be read yet: nothing is typed, attached, sent or
    /// taken back until they can, so nothing has to be fitted together with them afterwards.
    DraftsUnread,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Offline => tr!("没有连接到电脑。", "Not connected to the host."),
            Self::Empty => tr!("请先输入内容。", "Type a message first."),
            Self::Busy => tr!(
                "请等上一个操作完成。",
                "Wait for the previous request to finish."
            ),
            Self::Unsettled => tr!(
                "请先处理上一条没有确认送达的消息。",
                "The last message is not confirmed. Decide what to do with it first."
            ),
            Self::NoThread => tr!("请先打开一个会话。", "Open a conversation first."),
            Self::NotPending => tr!(
                "这个请求已经处理过了。",
                "This request was already answered."
            ),
            Self::UnknownOption => tr!("没有这个选项。", "That choice is not offered."),
            Self::Incomplete => tr!("请先回答所有问题。", "Answer every question first."),
            Self::NeedsConfirmation => tr!(
                "请确认要放宽智能体的安全限制。",
                "Confirm that you want to relax the agent's safeguards."
            ),
            Self::NoAgent => tr!(
                "请先选择智能体和项目。",
                "Choose an agent and a project first."
            ),
            Self::Syncing => tr!(
                "会话正在同步，请稍后再试。",
                "The conversation is updating. Try again in a moment."
            ),
            Self::NotQueued => tr!(
                "这条消息已不在队列中。",
                "This message is no longer queued."
            ),
            Self::NoImageInput => tr!(
                "这个智能体不接受图片。",
                "This agent does not accept images."
            ),
            Self::TooManyImages => tr!(
                "一条消息最多附带 4 张图片。",
                "A message can carry at most 4 images."
            ),
            Self::BadImage => tr!(
                "请选择 4 MB 以内的 JPEG、PNG、GIF 或 WebP 图片。",
                "Choose a JPEG, PNG, GIF or WebP image under 4 MB."
            ),
            Self::Uncertain => tr!(
                "上一次的回答可能已生效，正在等电脑确认。",
                "An earlier answer may already have been applied. Waiting for the computer."
            ),
            Self::OnHost => tr!(
                "这个请求只能在电脑上处理。",
                "This request can only be handled on the computer."
            ),
            Self::Unsupported => tr!(
                "这个智能体不支持这项操作。",
                "The agent does not support this."
            ),
            Self::Running => tr!(
                "请等当前回合结束后再试。",
                "Wait for the current turn to end."
            ),
            Self::Gone => tr!(
                "这条消息已不在会话里。",
                "This message is no longer in the conversation."
            ),
            Self::ImageLost => tr!(
                "这条消息的图片无法放回输入框，它仍留在队列中。",
                "An image of this message cannot go back to the composer, so it stays queued."
            ),
            Self::NoImageRoom => tr!(
                "输入框放不下这条消息的图片。先移除几张输入框里的图片，再试一次。",
                "The composer has no room for this message's pictures. Remove some from the composer, then try again."
            ),
            Self::DraftsUnread => tr!(
                "保存的草稿暂时读不到，读到之前不能输入、发送或取回消息。",
                "The saved drafts cannot be read yet. Typing, sending and taking messages back wait until they can."
            ),
        })
    }
}

/// Whether this phone can answer one request right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Answerable {
    Yes,
    /// The guards or the timeline are being refreshed.
    Syncing,
    Uncertain,
    OnHost,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ActionContext {
    form: u64,
    generation: u64,
    action: u64,
    options: u64,
    relay: Option<RelayGuards>,
    queue: Vec<String>,
}

/// What a relay host requires to answer requests and stop the turn of one open thread.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct RelayGuards {
    /// The attached agent session. A reattached session invalidates earlier answers and stops.
    pub incarnation: Option<String>,
    /// The running turn, the only one a stop may name.
    pub turn_id: Option<String>,
    /// Action ID of each pending request occurrence, and whether an answer to it may already
    /// have been applied.
    actions: HashMap<String, (String, bool, Arc<arco_proto::InteractionRequest>)>,
    /// A `threads.relayActions` is in flight; `again` asks for one more after it.
    refreshing: bool,
    again: bool,
}

impl RelayGuards {
    fn new(actions: RelayActions) -> Self {
        let mut guards = Self::default();
        guards.replace(actions);
        guards
    }

    fn replace(&mut self, actions: RelayActions) {
        self.incarnation = actions.incarnation.filter(|value| !value.is_empty());
        self.turn_id = actions.turn_id.filter(|value| !value.is_empty());
        self.actions = actions
            .pending_actions
            .into_iter()
            .filter(|action| {
                !action.action_id.is_empty()
                    && action.request_id == action.request.request_id
                    && action.request.resolution.is_none()
            })
            .map(|action| {
                (
                    action.request_id,
                    (action.action_id, action.uncertain, Arc::new(action.request)),
                )
            })
            .collect();
    }

    fn state(&self, request: &arco_proto::InteractionRequest) -> Answerable {
        let request_id = &request.request_id;
        match self.actions.get(request_id) {
            _ if self.incarnation.is_none() => {
                if self.refreshing {
                    Answerable::Syncing
                } else {
                    Answerable::OnHost
                }
            }
            Some((_, _, guarded)) if **guarded != *request => Answerable::OnHost,
            Some((_, true, _)) => Answerable::Uncertain,
            Some((_, false, _)) => Answerable::Yes,
            None if self.refreshing => Answerable::Syncing,
            None => Answerable::OnHost,
        }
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
    /// The agent is being asked which models it offers.
    pub options_loading: bool,
    /// `options` say what the agent offers. The conversation has confirmed none of the values.
    options_offered: bool,
    pub commands: Vec<SlashCommand>,
    pub usage: ThreadUsage,
    pub queue: Vec<QueuedMessage>,
    /// An open or reopen is in flight.
    pub loading: bool,
    pub loading_older: bool,
    pub error: Option<String>,
    /// Requests with an answer in flight, so their buttons stay disabled.
    pub responding: HashSet<String>,
    /// Queued messages with a cancel in flight.
    pub cancelling: HashSet<String>,
    /// Queued messages being delivered into the running turn.
    pub steering: HashSet<String>,
    pub option_change: Option<OptionChange>,
    interrupt_request: Option<u64>,
    // An active-turn send can become queued before the phone receives its queue event.
    sent_during_turn: bool,
    action_revision: u64,
    options_revision: u64,
    /// Items the last older page added in front, for keeping the viewport anchored. The screen
    /// resets it after adjusting.
    pub prepended: usize,
    /// Set on a relay connection once a snapshot arrived.
    pub relay: Option<RelayGuards>,
    generation: u64,
    /// Forks, history edits, side questions, find and the other operations of [`thread_ops`].
    pub ops: ThreadOps,
    /// The pictures read on request, separate from the file browser.
    pictures: Pictures,
}

impl OpenThread {
    fn new(id: String, generation: u64) -> Self {
        Self {
            id,
            summary: None,
            timeline: None,
            options: Vec::new(),
            options_loading: false,
            options_offered: false,
            commands: Vec::new(),
            usage: ThreadUsage::default(),
            queue: Vec::new(),
            loading: true,
            loading_older: false,
            error: None,
            responding: HashSet::new(),
            cancelling: HashSet::new(),
            steering: HashSet::new(),
            option_change: None,
            interrupt_request: None,
            sent_during_turn: false,
            action_revision: 0,
            options_revision: 0,
            prepended: 0,
            relay: None,
            generation,
            ops: ThreadOps::new(generation),
            pictures: Pictures::default(),
        }
    }

    fn cwd(&self) -> Option<&str> {
        self.summary.as_ref()?.cwd.as_deref()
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

    pub fn interrupting(&self) -> bool {
        self.interrupt_request.is_some()
    }

    /// A fresh snapshot is on its way while an older one is on screen. Answers wait for it.
    pub fn is_syncing(&self) -> bool {
        self.loading && self.timeline.is_some()
    }

    pub fn writable(&self) -> bool {
        !self.loading && self.error.is_none() && self.summary.as_ref().is_some_and(|s| s.resumable)
    }
    fn check_write(&self) -> Result<(), Refusal> {
        if self.loading {
            Err(Refusal::Syncing)
        } else if !self.writable() {
            Err(Refusal::OnHost)
        } else {
            Ok(())
        }
    }
    pub fn confirm_stop(&self) -> bool {
        self.sent_during_turn || !self.queue.is_empty()
    }
    fn set_queue(&mut self, queue: Vec<QueuedMessage>) {
        let queued = |queue_id: &String| queue.iter().any(|message| &message.id == queue_id);
        self.cancelling.retain(queued);
        self.steering.retain(queued);
        self.ops.returned.retain(queued);
        self.queue = queue;
    }

    fn apply_snapshot(&mut self, snapshot: ThreadOpenResult) {
        let mut timeline = Timeline::from_snapshot(snapshot.items, snapshot.seq, snapshot.has_more);
        timeline.await_requests(snapshot.pending_requests);
        if self.cwd() != snapshot.thread.cwd.as_deref() {
            self.pictures.forget_files();
        }
        self.pictures.on_snapshot(self.timeline.as_ref(), &timeline);
        self.responding.retain(|request_id| {
            timeline
                .pending_requests()
                .any(|request| &request.request_id == request_id)
        });
        self.summary = Some(snapshot.thread);
        self.timeline = Some(timeline);
        self.options = snapshot.options;
        self.options_offered = false;
        self.commands = snapshot.commands;
        self.usage = snapshot.usage;
        self.set_queue(snapshot.queue);
        self.loading = false;
        self.loading_older = false;
        self.error = None;
        self.option_change = None;
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionChange {
    pub option_id: String,
    revision: u64,
    pub value: String,
}

/// Text and attachments the user is writing, plus the last message sent from here until it is
/// settled. A message leaves the composer when it is sent, so the next one can be written however
/// long the host takes to confirm it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Draft {
    pub text: String,
    /// Host paths inside the project, sent as `file` blocks next to `@path` mentions.
    #[serde(default)]
    pub files: Vec<String>,
    /// Attached paths whose `@path` mention attaching added to the text, so detaching can take it
    /// out again. Mentions the user typed are left alone.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inserted: Vec<String>,
    /// Images from the phone, sent inline as `image` blocks after the text and files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<DraftImage>,
    /// The message sent last, until the host confirmed it. The next one leaves after it.
    #[serde(default, rename = "sent", skip_serializing_if = "Option::is_none")]
    pub attempt: Option<Attempt>,
    /// Messages on their way back into this draft, saved before the request that takes them
    /// out of the conversation leaves.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub returning: Vec<Returning>,
}

/// A message on its way back into a draft: one the conversation is edited from
/// (`threads.rollback`) or a queued one taken back (`threads.editQueued`). The app saves it
/// before the request leaves and sends nothing it could not save, so what the host takes out
/// of the conversation is on the phone even when the answer and the app are both lost; the
/// drafts imported after a restart put it back. It comes back once: with its answer, or after
/// a restart.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Returning {
    /// Tells it apart from other messages on their way back into the same draft.
    pub token: String,
    #[serde(default)]
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    /// Its pictures, kept in files beside the drafts file like the draft's own.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<DraftImage>,
    /// Pictures the host only links to, which cannot come back.
    #[serde(default)]
    pub lost: usize,
}

impl Draft {
    pub fn is_blank(&self) -> bool {
        self.text.trim().is_empty() && self.files.is_empty() && self.images.is_empty()
    }

    /// Whether the next message can leave: the last one is confirmed.
    pub(crate) fn settled(&self) -> Result<(), Refusal> {
        match &self.attempt {
            None => Ok(()),
            Some(attempt) if attempt.is_under_way() => Err(Refusal::Busy),
            Some(_) => Err(Refusal::Unsettled),
        }
    }

    /// Moves what the composer holds into a message to `target`. The composer is empty then.
    pub(crate) fn hand_over(&mut self, target: Target) -> &mut Attempt {
        self.attempt.insert(Attempt {
            client_message_id: random::client_message_id(),
            text: std::mem::take(&mut self.text),
            files: std::mem::take(&mut self.files),
            inserted: std::mem::take(&mut self.inserted),
            images: std::mem::take(&mut self.images),
            target,
            delivery: Delivery::Sending,
        })
    }
}

/// One image attached from the phone.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DraftImage {
    pub mime_type: String,
    /// Names the file that keeps the image between restarts, beside the drafts file.
    pub id: String,
    /// The encoded image in base64, as the `image` block carries it. Shared, so saving drafts
    /// copies no image, and never written into the drafts file itself (see `drafts`).
    #[serde(skip)]
    pub data: Arc<str>,
}

/// One message sent, identified by its `clientMessageId`. It keeps what the composer held, so it
/// can go out once more unchanged or back into the composer.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Attempt {
    pub client_message_id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub files: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub inserted: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub images: Vec<DraftImage>,
    pub target: Target,
    pub delivery: Delivery,
}

impl Attempt {
    fn content(&self) -> Vec<ContentBlock> {
        let mut content = vec![ContentBlock::Text {
            text: self.text.clone(),
        }];
        content.extend(self.files.iter().map(|path| ContentBlock::File {
            path: path.clone(),
            name: path.rsplit('/').next().map(str::to_owned),
        }));
        content.extend(self.images.iter().map(|image| ContentBlock::Image {
            mime_type: image.mime_type.clone(),
            data: Some(image.data.to_string()),
            uri: None,
        }));
        content
    }

    /// The phone still waits for the host's word. Otherwise the message waits for the user.
    pub fn is_under_way(&self) -> bool {
        !matches!(self.delivery, Delivery::Unknown | Delivery::NotSent)
    }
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
    /// The host refused it, or it never left the phone whole, while the user was already writing
    /// the next one. It waits beside the composer instead of coming back into it.
    NotSent,
}

/// A conversation a `threads.start` of this phone created. The screen decides whether to open
/// it: only the form that started it may navigate there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Started {
    pub thread_id: String,
    /// The draft key of the form, see [`new_thread_key`].
    pub key: String,
    /// What the host answered, shown until the first snapshot arrives.
    pub summary: ThreadSummary,
}

/// Each project's branch and uncommitted changes, for the changes tab.
#[derive(Debug, Clone, Default)]
pub struct Changes {
    generation: u64,
    /// By project path. What was read before stays until the new answer.
    pub by_project: HashMap<String, ProjectChanges>,
}

/// One project's Git state as the changes tab shows it.
#[derive(Debug, Clone)]
pub enum ProjectChanges {
    Loading,
    Ready(GitStatusResult),
    Failed(String),
}

/// Projects the changes tab asks about at most, the newest first.
const CHANGES_LIMIT: usize = 40;

/// The new-conversation form.
#[derive(Debug, Clone, Default)]
pub struct NewThread {
    pub cwd: Option<String>,
    /// The Git state of `cwd`: its branch and uncommitted changes, when it is a repository.
    pub git: Option<GitStatusResult>,
    /// The request of the newest Git state asked for: an older answer, even for the same folder
    /// left and opened again, is stale.
    git_asked: Option<u64>,
    pub agent_id: Option<String>,
    pub options: Option<AgentOptionsResult>,
    pub loading: bool,
    /// Options the user changed from the agent's defaults. Only these are sent.
    pub selected: BTreeMap<String, String>,
    /// The model the agent is loading: its option and the new value. It joins `selected` once
    /// the host answers with that model in use.
    pub model_change: Option<(String, String)>,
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
    /// `agents.list` of a home generation, with the agent events seen when it was asked.
    Agents(u64, u64),
    /// `agents.refresh`: the host detects its agents again and reads their limits anew. With
    /// the agent events seen when it was asked.
    AgentsRefresh(u64),
    Projects(u64),
    Active(u64),
    Recent(u64),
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
        generation: u64,
        thread_id: String,
    },
    CancelQueued {
        generation: u64,
        thread_id: String,
        queue_id: String,
    },
    SteerQueued {
        generation: u64,
        thread_id: String,
        queue_id: String,
    },
    Respond {
        generation: u64,
        thread_id: String,
        request_id: String,
    },
    RelayActions {
        thread_id: String,
        generation: u64,
    },
    SetOption {
        generation: u64,
        thread_id: String,
        option_id: String,
    },
    AgentOptions {
        generation: u64,
        /// The agent itself was asked, not what the host has stored.
        prepared: bool,
    },
    /// The same for the open conversation. Reopening it does not outdate the answer.
    ThreadOptions {
        thread_id: String,
        prepared: bool,
    },
    Files {
        generation: u64,
    },
    GitStatus {
        generation: u64,
    },
    /// The Git state of the new-conversation form's folder.
    NewThreadGit {
        cwd: String,
    },
    /// A project's Git state for the changes tab.
    ProjectChanges {
        cwd: String,
        generation: u64,
    },
    /// A picture of the conversation: its small copy, or the `whole` one for the viewer.
    Picture {
        thread_id: String,
        key: PictureKey,
        whole: bool,
    },
    Preview {
        generation: u64,
        path: String,
    },
    Presence,
    Revoke,
    /// Search, conversation and project changes, folders, Git history, see `session_work.rs`.
    Work(work::WorkPending),
    /// The workflow runs and templates, see `session_workflows.rs`.
    Flow(flows::FlowPending),
    /// The tokens used on the computer, see `session_usage.rs`.
    Usage(tokens::UsagePending),
    /// A piece of a file, see `session_download.rs`.
    Download(download::DownloadPending),
    /// An operation of [`thread_ops`].
    Ops(thread_ops::OpsPending),
}

/// Everything the phone knows about one host while connected to it.
pub struct Session {
    device_id: String,
    next_id: u64,
    /// The last ID given to a side chat, see [`thread_ops::Side`].
    side_chats: u64,
    outbox: Vec<Outgoing>,
    home_generation: u64,
    projects_failed: bool,
    pending: HashMap<u64, Pending>,
    link: Link,
    /// See [`Self::latency_ms`].
    latency_ms: Option<u64>,
    info: Option<AppInfo>,
    visible: bool,
    pub agents: Vec<AgentInfo>,
    /// Agent events seen on this connection: an answer to `agents.list` or `agents.refresh`
    /// made before one of them may hold older readings than the event did.
    agent_events: u64,
    /// The count of [`Self::agent_events`] at the last full list of agents the host sent.
    agents_listed_at: u64,
    /// The count of [`Self::agent_events`] at the last change the host reported, by agent.
    agent_changed_at: HashMap<String, u64>,
    /// Conversations the host reported changed while list pages were on their way, each with
    /// the first request ID sent after the report: a page asked for before it is brought up to
    /// date with it, since each page replaces a whole list (see [`Self::reapply_upserts`]).
    upserts: Vec<(u64, ThreadSummary)>,
    pub projects: Vec<Project>,
    pub list: ThreadList,
    /// Conversations running or waiting for the user in every project (`threads.active`), the
    /// waiting ones first, newest first within each. Kept current by list events.
    pub active: Vec<ThreadSummary>,
    /// The newest root conversations of every project, for the home's project tree. Kept
    /// current by list events, apart from the project page's [`Self::list`].
    pub recent: Vec<ThreadSummary>,
    pub thread: Option<OpenThread>,
    pub new_thread: NewThread,
    pub changes: Changes,
    pub files: Files,
    /// Search, archived conversations, folders, Git history and this phone's pairing.
    pub workbench: crate::workbench::Workbench,
    pub workflows: crate::workflows::Workflows,
    /// The tokens used on the computer, see `session_usage.rs`.
    pub usage: crate::usage::Usage,
    /// The file on its way to the phone, see `session_download.rs`.
    pub download: Option<Download>,
    download_generation: u64,
    downloaded: Option<Result<std::path::PathBuf, String>>,
    drafts: HashMap<String, Draft>,
    /// The saved drafts could not be read when the host connected: until the app imports
    /// them, nothing goes into a draft or leaves from one (see [`Refusal::DraftsUnread`]).
    drafts_held: bool,
    /// Bumped whenever a draft or receipt changes, so the app writes the drafts file only then.
    drafts_revision: u64,
    notices: Vec<Notice>,
    started: Option<Started>,
    revoked: bool,
    generation: u64,
    revision: u64,
    controls_revision: u64,
}

impl Session {
    /// `device_id` is this phone's ID on the host, used to revoke the pairing.
    pub fn new(device_id: &str) -> Self {
        Self {
            device_id: device_id.to_owned(),
            next_id: 1,
            side_chats: 0,
            outbox: Vec::new(),
            home_generation: 0,
            projects_failed: false,
            pending: HashMap::new(),
            link: Link::Connecting { attempt: 0 },
            latency_ms: None,
            info: None,
            visible: true,
            agents: Vec::new(),
            agent_events: 0,
            agents_listed_at: 0,
            agent_changed_at: HashMap::new(),
            upserts: Vec::new(),
            projects: Vec::new(),
            list: ThreadList::default(),
            active: Vec::new(),
            recent: Vec::new(),
            thread: None,
            new_thread: NewThread::default(),
            changes: Changes::default(),
            files: Files::default(),
            workbench: Default::default(),
            workflows: Default::default(),
            usage: Default::default(),
            download: None,
            download_generation: 0,
            downloaded: None,
            drafts: HashMap::new(),
            drafts_held: false,
            drafts_revision: 0,
            notices: Vec::new(),
            started: None,
            revoked: false,
            generation: 0,
            revision: 0,
            controls_revision: 0,
        }
    }

    pub fn link(&self) -> &Link {
        &self.link
    }

    /// How long the host took to answer the last `app.hello` or heartbeat on this connection,
    /// in milliseconds rounded to the nearest, through the relay on a relay route. `None` until
    /// the connection is ready and once it drops.
    pub fn latency_ms(&self) -> Option<u64> {
        self.latency_ms
    }

    /// This phone's device ID on the host. A relay pairing that awaited the host's answer
    /// learns it from the first accepted connection.
    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    /// The connection goes through a relay, whose host guards answers and stops.
    pub fn on_relay(&self) -> bool {
        self.info.as_ref().is_some_and(|info| info.relay_actions_v1)
    }

    pub fn info(&self) -> Option<&AppInfo> {
        self.info.as_ref()
    }

    /// Bumped on every visible change.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// Changes that can affect controls, excluding appended timeline text.
    pub fn controls_revision(&self) -> u64 {
        self.controls_revision
    }

    pub fn take_outbox(&mut self) -> Vec<Outgoing> {
        std::mem::take(&mut self.outbox)
    }

    /// A first submit waits in the outbox. Its receipt must reach storage before it is sent.
    pub fn has_new_submits(&self) -> bool {
        self.outbox.iter().any(|outgoing| {
            matches!(
                self.pending.get(&outgoing.id),
                Some(Pending::Submit { recover: false, .. })
            )
        })
    }

    pub fn take_notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.notices)
    }

    /// The thread a confirmed `threads.start` created, once. Nothing navigates on its own: the
    /// screen opens it only if the user is still on the form that started it.
    pub fn take_started(&mut self) -> Option<Started> {
        self.started.take()
    }

    /// Changes whenever a draft or a receipt changed.
    pub fn drafts_revision(&self) -> u64 {
        self.drafts_revision
    }

    fn drafts_changed(&mut self) {
        self.drafts_revision += 1;
        self.touch();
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

    pub fn loading_projects(&self) -> bool {
        self.pending.values().any(|p| matches!(p, Pending::Projects(generation) if *generation==self.home_generation))
    }

    pub fn projects_failed(&self) -> bool {
        self.projects_failed
    }

    /// Projects to list: hidden ones and missing folders are left out.
    pub fn visible_projects(&self) -> impl Iterator<Item = &Project> {
        self.indexed_projects().map(|(_, project)| project)
    }

    /// Indexes belong to the current session revision only.
    pub fn indexed_projects(&self) -> impl Iterator<Item = (usize, &Project)> {
        self.projects
            .iter()
            .enumerate()
            .filter(|(_, project)| !project.hidden && project.exists)
    }

    fn touch(&mut self) {
        self.revision += 1;
        self.controls_revision = self.revision;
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
            method: method.into(),
            params: serde_json::to_value(params).expect("request parameters always serialize"),
        });
        self.pending.insert(id, pending);
    }

    // --- connection -----------------------------------------------------------------------

    /// Applies one event from the connection thread.
    pub fn on_net(&mut self, event: NetEvent) {
        match event {
            NetEvent::Connecting { attempt } => {
                self.link = Link::Connecting { attempt };
                self.latency_ms = None;
                self.touch();
            }
            NetEvent::Ready { info, device_id } => {
                if let Some(device_id) = device_id {
                    self.device_id = device_id;
                }
                self.on_ready(info);
            }
            NetEvent::Latency { round_trip } => {
                // Screens show whole milliseconds: a smaller change redraws nothing.
                let latency_ms = Some(whole_millis(round_trip));
                if self.latency_ms != latency_ms {
                    self.latency_ms = latency_ms;
                    self.touch();
                }
            }
            NetEvent::Reply { id, result } => self.on_reply(id, result),
            NetEvent::Event(event) => self.on_event(*event),
            NetEvent::TextDeltas(run) => self.on_text_deltas(&run),
            NetEvent::SkippedThreadEvent { thread_id, seq } => {
                self.on_thread_event(&thread_id, seq, None);
            }
            NetEvent::Offline { reason, .. } => {
                self.link = Link::Offline { reason };
                self.latency_ms = None;
                self.fail_pending();
                self.touch();
            }
            NetEvent::CredentialRejected => {
                self.link = Link::Rejected;
                self.latency_ms = None;
                self.fail_pending();
                self.notify(
                    NoticeKind::Error,
                    tr!(
                        "电脑不再接受这台设备，请重新配对。",
                        "The host no longer accepts this device. Pair it again."
                    ),
                );
            }
        }
        self.after_net();
    }

    /// Applies everything the connection queued since the UI last ran, in order. When more than
    /// [`BACKLOG_LIMIT`] thread events piled up, they are skipped and the open thread reloads
    /// from one snapshot instead; replies and other events are still applied in order.
    pub fn on_net_batch(&mut self, events: Vec<NetEvent>) {
        let mut backlog = 0;
        if events.iter().any(|event| {
            backlog += event.thread_event_count();
            backlog > BACKLOG_LIMIT
        }) {
            for event in events
                .into_iter()
                .filter(|event| event.thread_event_count() == 0)
            {
                self.on_net(event);
            }
            if self.thread.as_ref().is_some_and(|thread| !thread.loading) {
                self.reopen_thread();
            }
            return;
        }
        let mut events = events.into_iter().peekable();
        while let Some(mut event) = events.next() {
            if event.is_text_delta() {
                while events
                    .peek()
                    .is_some_and(|next| event.merge_text_delta(next))
                {
                    let _ = events.next();
                }
            }
            self.on_net(event);
        }
    }

    fn fail_pending(&mut self) {
        let mut ids: Vec<u64> = self.pending.keys().copied().collect();
        ids.sort_unstable();
        for id in ids {
            self.on_reply(id, Err(Failure::Disconnected));
        }
        self.end_side_chat();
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
        self.retry_git();
        self.retry_workflows();
        self.retry_usage();
        self.ask_new_thread_git();
        if self.changes.generation > 0 {
            self.ask_changes();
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

    /// Identity of the operations currently offered by the open screen. Text deltas do not
    /// invalidate a tap. Turn boundaries, replacements and relay guard changes do.
    pub fn action_context(&self) -> ActionContext {
        let form = self.new_thread.generation;
        let Some(t) = self.thread.as_ref() else {
            return ActionContext {
                form,
                ..Default::default()
            };
        };
        ActionContext {
            form,
            generation: t.generation,
            action: t.action_revision,
            options: t.options_revision,
            relay: t.relay.clone(),
            queue: t.queue.iter().map(|m| m.id.clone()).collect(),
        }
    }
    /// Reloads agents, projects and the current thread list.
    pub fn refresh(&mut self) {
        if self.ready().is_err() {
            return;
        }
        self.home_generation += 1;
        self.request(
            "agents.list",
            &Empty {},
            ReplyKind::Agents,
            Pending::Agents(self.home_generation, self.agent_events),
        );
        self.request(
            "projects.list",
            &Empty {},
            ReplyKind::Projects,
            Pending::Projects(self.home_generation),
        );
        self.request(
            "threads.active",
            &Empty {},
            ReplyKind::ThreadsList,
            Pending::Active(self.home_generation),
        );
        let project = self.list.project.clone();
        self.show_threads(project);
        let recent = ThreadsListParams {
            include_children: Some(false),
            limit: Some(RECENT_PAGE),
            ..Default::default()
        };
        self.request(
            "threads.list",
            &recent,
            ReplyKind::ThreadsList,
            Pending::Recent(self.home_generation),
        );
    }

    /// Asks the host to detect its agents again (`agents.refresh`, the desktop's "Detect
    /// again"), which also reads their sign-in and rate limits anew. One refresh runs at a time.
    /// Its answer replaces [`Self::agents`], as the host's `agentsUpdated` event does.
    pub fn refresh_agents(&mut self) -> Result<(), Refusal> {
        self.ready()?;
        if self.refreshing_agents() {
            return Ok(());
        }
        self.request(
            "agents.refresh",
            &Empty {},
            ReplyKind::Agents,
            Pending::AgentsRefresh(self.agent_events),
        );
        self.touch();
        Ok(())
    }

    /// Takes the agents an answer lists, asked for when [`Self::agent_events`] was `asked`.
    /// When the host reported agents in events while the answer was on its way, those reports
    /// are as new as the answer or newer: a full list since decides which agents there are, an
    /// agent an event reported since keeps what the event said except limits the answer read
    /// later, and every other agent is as the answer says.
    fn take_agents(&mut self, agents: Vec<AgentInfo>, asked: u64) {
        if asked == self.agent_events {
            self.agents = agents;
            return;
        }
        let listed = self.agents_listed_at > asked;
        let reported = |id: &str| {
            listed
                || self
                    .agent_changed_at
                    .get(id)
                    .is_some_and(|changed| *changed > asked)
        };
        let mut next: Vec<AgentInfo> = Vec::with_capacity(agents.len());
        for agent in agents {
            match self.agents.iter().find(|known| known.id == agent.id) {
                Some(known) if reported(&agent.id) => {
                    let mut kept = known.clone();
                    if limits_read_later(&agent, known) {
                        kept.rate_limits = agent.rate_limits;
                        kept.rate_limits_updated_at = agent.rate_limits_updated_at;
                        kept.rate_limits_source = agent.rate_limits_source;
                        kept.rate_limits_external = agent.rate_limits_external;
                    }
                    next.push(kept);
                }
                // A full list since no longer has it.
                None if listed => {}
                _ => next.push(agent),
            }
        }
        for known in &self.agents {
            if reported(&known.id) && !next.iter().any(|agent| agent.id == known.id) {
                next.push(known.clone());
            }
        }
        self.agents = next;
    }

    /// An `agents.refresh` waits for its answer.
    pub fn refreshing_agents(&self) -> bool {
        self.pending
            .values()
            .any(|pending| matches!(pending, Pending::AgentsRefresh(_)))
    }

    /// The agents of this connection have not arrived yet.
    pub fn loading_agents(&self) -> bool {
        self.pending
            .values()
            .any(|pending| matches!(pending, Pending::Agents(..)))
    }

    /// A removal or a restore overtook the lists on their way: each page replaces a whole list,
    /// so one the host made before would drop or bring back the conversation again. Asks for
    /// them anew; the pages on their way then count as stale.
    fn reload_overtaken_lists(&mut self) {
        if self.lists_waiting() {
            self.refresh();
        }
    }

    /// A page of the conversation lists waits for its answer.
    fn lists_waiting(&self) -> bool {
        self.pending.values().any(|pending| {
            matches!(
                pending,
                Pending::Active(_) | Pending::Recent(_) | Pending::Threads { .. }
            )
        })
    }

    /// A root conversation the lists show: not a linked child, not automated, not archived and
    /// not in a hidden project.
    fn is_visible_root(&self, summary: &ThreadSummary) -> bool {
        summary.parent.is_none()
            && !summary.internal
            && !summary.archived
            && !self.projects.iter().any(|project| {
                project.hidden && summary.cwd.as_deref() == Some(project.path.as_str())
            })
    }

    /// A root conversation that runs or waits for the user, outside hidden projects.
    fn is_active_root(&self, summary: &ThreadSummary) -> bool {
        matches!(
            summary.status,
            arco_proto::ThreadStatus::Running | arco_proto::ThreadStatus::AwaitingInput
        ) && self.is_visible_root(summary)
    }

    fn sort_recent(&mut self) {
        self.recent
            .sort_by_key(|summary| std::cmp::Reverse(summary.updated_at));
        self.recent.truncate(RECENT_PAGE as usize);
    }

    fn sort_active(&mut self) {
        let waiting =
            |summary: &ThreadSummary| summary.status != arco_proto::ThreadStatus::AwaitingInput;
        self.active.sort_by(|left, right| {
            waiting(left)
                .cmp(&waiting(right))
                .then(right.updated_at.cmp(&left.updated_at))
        });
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
        // A list page on its way may be older than these: it gets them again when it comes.
        if self.lists_waiting() {
            let after = self.next_id;
            self.upserts
                .extend(summaries.iter().map(|summary| (after, summary.clone())));
        }
        self.apply_summaries(summaries);
    }

    /// Brings a list page asked for with request `id` up to date: what the host reported
    /// changed after it was asked goes over it again, so a page made before a restore or a
    /// rename cannot undo them.
    fn reapply_upserts(&mut self, id: u64) {
        let later: Vec<ThreadSummary> = self
            .upserts
            .iter()
            .filter(|(after, _)| id < *after)
            .map(|(_, summary)| summary.clone())
            .collect();
        if !later.is_empty() {
            self.apply_summaries(later);
        }
    }

    fn apply_summaries(&mut self, summaries: Vec<ThreadSummary>) {
        let mut restored = false;
        for summary in summaries {
            // A conversation restored after a removal comes back here. Its removal mark stays
            // until every request sent before the removal is answered: `on_reply` strips those
            // answers, which could otherwise put an older state over the restored one, and the
            // lists on their way are asked for anew. List pages made before the restore get it
            // again when they come (`reapply_upserts`).
            restored |= self.workbench.removals.contains_key(&summary.id);
            self.workbench.upserted(&summary);
            if let Some(thread) = self.thread.as_mut()
                && thread.id == summary.id
            {
                if thread
                    .summary
                    .as_ref()
                    .is_none_or(|old| old.status != summary.status)
                {
                    thread.action_revision += 1;
                }
                if thread.cwd() != summary.cwd.as_deref() {
                    thread.pictures.forget_files();
                }
                thread.summary = Some(summary.clone());
                if !thread.is_active() {
                    thread.sent_during_turn = false;
                }
            }
            self.active.retain(|known| known.id != summary.id);
            if self.is_active_root(&summary) {
                self.active.push(summary.clone());
            }
            self.recent.retain(|known| known.id != summary.id);
            if self.is_visible_root(&summary) {
                self.recent.push(summary.clone());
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
        self.sort_active();
        self.sort_recent();
        if restored {
            self.reload_overtaken_lists();
        }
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
        self.adopt_ops();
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
            defer_images: Some(true),
        };
        let kind = if self.on_relay() {
            ReplyKind::RelayOpen
        } else {
            ReplyKind::ThreadOpen
        };
        self.request(
            "threads.open",
            &params,
            kind,
            Pending::Open {
                thread_id,
                generation,
            },
        );
    }

    /// Loads a fresh snapshot while keeping the current one on screen. Used after a missed
    /// event, a reconnect, `app.resync` or `history_changed`.
    pub fn reopen_thread(&mut self) {
        self.clear_interrupt();
        let generation = self.next_generation();
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        thread.generation = generation;
        // Replies from the old generation cannot release these locks. The fresh
        // snapshot and its relay guards decide which actions remain available.
        thread.steering.clear();
        thread.cancelling.clear();
        thread.responding.clear();
        thread.option_change = None;
        thread.loading = true;
        thread.loading_older = false;
        let thread_id = thread.id.clone();
        self.touch();
        self.send_open(thread_id, generation);
    }

    /// Opens a conversation this phone just started, showing the host's summary until the
    /// snapshot arrives.
    pub fn open_started(&mut self, started: &Started) {
        // A late receipt may arrive after the user already opened the conversation and wrote there.
        if !self.drafts.contains_key(&started.thread_id)
            && let Some(draft) = self.drafts.remove(&started.key)
        {
            self.drafts.insert(started.thread_id.clone(), draft);
            self.drafts_changed();
        }
        self.open_thread(&started.thread_id);
        if let Some(thread) = self
            .thread
            .as_mut()
            .filter(|thread| thread.id == started.thread_id && thread.summary.is_none())
        {
            thread.summary = Some(started.summary.clone());
        }
    }

    /// Unsubscribes from a conversation this phone started but does not show. `threads.start`
    /// subscribed it, and its events would otherwise keep arriving.
    pub fn release_started(&mut self, started: &Started) {
        let open = self
            .thread
            .as_ref()
            .is_some_and(|thread| thread.id == started.thread_id);
        if !open && self.ready().is_ok() {
            let params = ThreadIdParams {
                thread_id: started.thread_id.clone(),
            };
            self.request("threads.close", &params, ReplyKind::Empty, Pending::Close);
        }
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
        let Some(before) = timeline.older_cursor() else {
            return;
        };
        let snapshot_seq = timeline.snapshot_seq();
        thread.loading_older = true;
        let params = ThreadItemsParams {
            thread_id: thread.id.clone(),
            before,
            limit: Some(OLDER_PAGE),
            defer_terminal_output: Some(true),
            defer_images: Some(true),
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

    fn on_text_deltas(&mut self, run: &TextDeltas) {
        let Some(thread) = self
            .thread
            .as_mut()
            .filter(|thread| thread.id == run.thread_id)
        else {
            return;
        };
        let Some(timeline) = thread.timeline.as_mut() else {
            return;
        };
        match timeline.apply_text_deltas(&run.item_id, run.first_seq, &run.text, &run.ends) {
            Applied::Changed => self.revision += 1,
            Applied::Gap if !thread.loading => self.reopen_thread(),
            Applied::Stale | Applied::Gap => {}
        }
    }

    fn on_thread_event(&mut self, thread_id: &str, seq: u64, event: Option<ThreadEvent>) {
        let Some(thread) = self.thread.as_mut().filter(|thread| thread.id == thread_id) else {
            return;
        };
        let Some(timeline) = thread.timeline.as_mut() else {
            return;
        };
        let repainted = match &event {
            Some(ThreadEvent::ItemAdded { item } | ThreadEvent::ItemUpdated { item })
                if thread.pictures.has_item(&item.id) && timeline.item(&item.id) != Some(item) =>
            {
                Some(item.id.clone())
            }
            _ => None,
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
        if let Some(item_id) = repainted {
            thread.pictures.forget_item(&item_id);
        }
        if matches!(event, Some(ThreadEvent::TextDelta { .. })) {
            self.revision += 1;
            return;
        }
        // A new or settled request, a new turn or a status change can change which answers and
        // stops the relay host accepts.
        let guards_changed = match &event {
            Some(ThreadEvent::ItemAdded { item } | ThreadEvent::ItemUpdated { item }) => matches!(
                item.kind,
                ItemKind::Request(_) | ItemKind::TurnEnd { .. } | ItemKind::UserMessage { .. }
            ),
            Some(ThreadEvent::Summary { .. }) => true,
            _ => false,
        };
        let summary_event = matches!(&event, Some(ThreadEvent::Summary { .. }));
        match event {
            Some(ThreadEvent::Summary { thread: summary }) => {
                if !self.on_relay()
                    && !matches!(
                        summary.status,
                        arco_proto::ThreadStatus::Running | arco_proto::ThreadStatus::AwaitingInput
                    )
                {
                    self.clear_interrupt();
                }
                self.merge_summaries(vec![summary]);
            }
            Some(ThreadEvent::Options { options }) => {
                thread.options_offered = false;
                if thread.options == options {
                    return;
                }
                thread.options = options;
                thread.options_revision += 1;
            }
            Some(ThreadEvent::Commands { commands }) => thread.commands = commands,
            Some(ThreadEvent::Usage { usage }) => thread.usage = usage,
            Some(ThreadEvent::Queue { messages }) => thread.set_queue(messages),
            Some(ThreadEvent::ItemAdded { item } | ThreadEvent::ItemUpdated { item }) => {
                if let ItemKind::Request(request) = &item.kind
                    && request.resolution.is_some()
                {
                    thread.responding.remove(&request.request_id);
                }
            }
            Some(ThreadEvent::TextDelta { .. }) | None => {}
        }
        if guards_changed
            && !summary_event
            && let Some(t) = self.thread.as_mut()
        {
            t.action_revision += 1;
        }
        if guards_changed {
            self.refresh_guards();
        }
        self.touch();
    }

    /// Asks the relay host for the current answer and stop guards of the open thread. One
    /// request at a time; events meanwhile ask for one more afterwards.
    fn refresh_guards(&mut self) {
        if !self.on_relay() || self.ready().is_err() {
            return;
        }
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        // Before the first snapshot there is nothing to refresh: the snapshot brings them.
        let Some(guards) = thread.relay.as_mut() else {
            return;
        };
        if guards.refreshing {
            guards.again = true;
            return;
        }
        guards.refreshing = true;
        let params = ThreadIdParams {
            thread_id: thread.id.clone(),
        };
        let pending = Pending::RelayActions {
            thread_id: thread.id.clone(),
            generation: thread.generation,
        };
        self.request(
            "threads.relayActions",
            &params,
            ReplyKind::RelayActions,
            pending,
        );
    }

    /// Whether the request with this ID can be answered from this phone now.
    pub fn answerable(&self, request_id: &str) -> Answerable {
        let Some(thread) = self.thread.as_ref() else {
            return Answerable::Syncing;
        };
        if thread.is_syncing() || thread.timeline.is_none() {
            return Answerable::Syncing;
        }
        let Some(request) = thread
            .timeline
            .as_ref()
            .and_then(|t| t.pending_request(request_id))
        else {
            return Answerable::OnHost;
        };
        if !self.on_relay() {
            return Answerable::Yes;
        }
        thread
            .relay
            .as_ref()
            .map_or(Answerable::Syncing, |guards| guards.state(request))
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
                // A deletion this phone asked for is reported when the host answers it.
                let announce = self.thread.as_ref().is_some_and(|thread| {
                    thread_ids.contains(&thread.id) && !self.is_deleting(&thread.id)
                });
                // This phone's own deletions are settled now; their answers only end the wait.
                for id in &thread_ids {
                    if self.is_deleting(id) {
                        self.workbench.settled_deletes.insert(id.clone());
                    }
                }
                // Closes the open conversation too; the app then returns to the list.
                self.forget_threads(&thread_ids);
                self.reload_overtaken_lists();
                if announce {
                    self.notify(
                        NoticeKind::Info,
                        tr!(
                            "这个会话已在电脑上删除。",
                            "This conversation was removed on the host."
                        ),
                    );
                }
            }
            ServerEvent::AgentsUpdated { agents } => {
                self.agents = agents;
                self.agent_events += 1;
                self.agents_listed_at = self.agent_events;
                self.touch();
            }
            ServerEvent::AgentChanged { agent } => {
                self.agent_events += 1;
                self.agent_changed_at
                    .insert(agent.id.clone(), self.agent_events);
                if let Some(known) = self.agents.iter_mut().find(|known| known.id == agent.id) {
                    *known = agent;
                    self.touch();
                }
            }
            ServerEvent::ProjectsUpdated { projects } => {
                self.projects = projects;
                self.ask_unread_changes();
                self.touch();
            }
            ServerEvent::WorkflowUpdated { run } => {
                self.workflows.upsert(run);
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
        let result = result.map(|reply| self.workbench.strip_removed(id, reply));
        // A removal mark matters only while a request sent before it waits for its answer, and
        // a reported change only while a list page asked for before it does: this one included.
        let oldest = self.pending.keys().min().copied().unwrap_or(self.next_id);
        self.workbench.prune_removals(oldest);
        let list_page = matches!(
            pending,
            Pending::Active(_) | Pending::Recent(_) | Pending::Threads { .. }
        );
        let oldest_page = self
            .pending
            .iter()
            .filter(|(_, pending)| {
                matches!(
                    pending,
                    Pending::Active(_) | Pending::Recent(_) | Pending::Threads { .. }
                )
            })
            .map(|(id, _)| *id)
            .chain(list_page.then_some(id))
            .min();
        match oldest_page {
            Some(oldest) => self.upserts.retain(|(after, _)| oldest < *after),
            None => self.upserts.clear(),
        }
        match pending {
            Pending::Agents(generation, events) => {
                if generation != self.home_generation {
                    return;
                }
                if let Ok(Reply::Agents(result)) = result {
                    self.take_agents(result.agents, events);
                    if self.new_thread.cwd.is_some() && self.new_thread.agent_id.is_none() {
                        self.pick_default_agent();
                    }
                }
            }
            Pending::AgentsRefresh(events) => match result {
                Ok(Reply::Agents(result)) => {
                    self.take_agents(result.agents, events);
                    self.notify(
                        NoticeKind::Info,
                        tr!(
                            "已重新检测智能体并读取额度。",
                            "The agents were detected again and their limits read."
                        ),
                    );
                }
                Err(failure) => self.notify(
                    NoticeKind::Error,
                    trf!(
                        "没能刷新智能体和额度：{failure}",
                        "Could not refresh the agents and their limits: {failure}"
                    ),
                ),
                Ok(_) => {}
            },
            Pending::Projects(generation) => {
                if generation != self.home_generation {
                    return;
                }
                self.projects_failed = !matches!(result,Ok(Reply::Projects(_)));
                if let Ok(Reply::Projects(result)) = result {
                    self.projects = result.projects;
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
                    self.ask_unread_changes();
                }
            }
            Pending::Active(generation) => {
                if generation != self.home_generation {
                    return;
                }
                if let Ok(Reply::ThreadsList(result)) = result {
                    self.active = result
                        .threads
                        .into_iter()
                        .filter(|summary| self.is_active_root(summary))
                        .collect();
                    self.sort_active();
                    self.reapply_upserts(id);
                }
            }
            Pending::Recent(generation) => {
                if generation != self.home_generation {
                    return;
                }
                if let Ok(Reply::ThreadsList(result)) = result {
                    self.recent = result
                        .threads
                        .into_iter()
                        .filter(|summary| self.is_visible_root(summary))
                        .collect();
                    self.sort_recent();
                    self.reapply_upserts(id);
                }
            }
            Pending::Threads { generation, more } => {
                self.on_threads(id, generation, more, result);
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
            Pending::Interrupt {
                generation,
                thread_id,
            } => {
                let Some(thread) = self.current_thread(&thread_id, generation) else {
                    return;
                };
                if thread.interrupt_request != Some(id) {
                    return;
                }
                thread.interrupt_request = None;
                if let Err(failure) = result {
                    self.notify(
                        NoticeKind::Error,
                        trf!("没能停止：{failure}", "Could not stop: {failure}"),
                    );
                }
                self.refresh_guards();
            }
            Pending::CancelQueued {
                generation,
                thread_id,
                queue_id,
            } => {
                if self.current_thread(&thread_id, generation).is_none() {
                    return;
                }
                if result.is_err()
                    && let Some(thread) = self.thread.as_mut()
                {
                    thread.cancelling.remove(&queue_id);
                }
                if let Err(failure) = result {
                    let text = match failure.code() {
                        Some(ErrorCode::Unauthorized) => tr!(
                            "这条排队消息属于另一台设备，请在那台设备或电脑上取消。",
                            "This queued message belongs to another device. Cancel it there or on the host."
                        )
                        .to_owned(),
                        Some(ErrorCode::Busy) => tr!(
                            "这条消息正在发送，已无法取消。",
                            "This message is being delivered and can no longer be cancelled."
                        )
                        .to_owned(),
                        _ if failure.is_uncertain() => tr!(
                            "取消时连接断开了，请检查队列。",
                            "The connection dropped while cancelling. Check the queue."
                        )
                        .to_owned(),
                        _ => trf!(
                            "没能取消排队消息：{failure}",
                            "Could not cancel the queued message: {failure}"
                        ),
                    };
                    self.notify(NoticeKind::Error, text);
                }
            }
            Pending::SteerQueued {
                generation,
                thread_id,
                queue_id,
            } => {
                if self.current_thread(&thread_id, generation).is_none() {
                    return;
                }
                if result.is_err()
                    && let Some(thread) = self.thread.as_mut()
                {
                    thread.steering.remove(&queue_id);
                }
                if let Err(failure) = result {
                    let text = steer_failure_text(&failure);
                    self.notify(NoticeKind::Error, text);
                }
            }
            Pending::Respond {
                generation,
                thread_id,
                request_id,
            } => {
                if self.current_thread(&thread_id, generation).is_none() {
                    return;
                }
                if let Err(failure) = result {
                    if let Some(thread) =
                        self.thread.as_mut().filter(|thread| thread.id == thread_id)
                    {
                        thread.responding.remove(&request_id);
                    }
                    self.notify(
                        NoticeKind::Error,
                        trf!(
                            "回答没有送达：{failure}",
                            "The answer was not delivered: {failure}"
                        ),
                    );
                }
                // The host marks an answered action as uncertain until the request settles.
                self.refresh_guards();
            }
            Pending::RelayActions {
                thread_id,
                generation,
            } => {
                let Some(guards) = self
                    .current_thread(&thread_id, generation)
                    .and_then(|thread| thread.relay.as_mut())
                else {
                    return;
                };
                guards.refreshing = false;
                let mut turn_changed = false;
                if let Ok(Reply::RelayActions(actions)) = result {
                    turn_changed = guards.incarnation != actions.incarnation
                        || guards.turn_id != actions.turn_id;
                    guards.replace(*actions);
                }
                let again = std::mem::take(&mut guards.again);
                if turn_changed {
                    self.clear_interrupt();
                }
                if again {
                    self.refresh_guards();
                }
            }
            Pending::SetOption {
                generation,
                thread_id,
                option_id,
            } => {
                if self.current_thread(&thread_id, generation).is_some() {
                    self.on_set_option(&thread_id, &option_id, result)
                }
            }
            Pending::AgentOptions {
                generation,
                prepared,
            } => {
                if self.new_thread.generation == generation {
                    self.on_agent_options(prepared, result);
                }
            }
            Pending::ThreadOptions {
                thread_id,
                prepared,
            } => self.on_thread_options(&thread_id, prepared, result),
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
            Pending::ProjectChanges { cwd, generation } => {
                if generation != self.changes.generation {
                    return;
                }
                let changes = match result {
                    Ok(Reply::GitStatus(status)) => ProjectChanges::Ready(status),
                    Ok(_) => return,
                    Err(failure) => ProjectChanges::Failed(failure.to_string()),
                };
                self.changes.by_project.insert(cwd, changes);
                self.touch();
            }
            Pending::NewThreadGit { cwd } => {
                if self.new_thread.git_asked != Some(id)
                    || self.new_thread.cwd.as_deref() != Some(cwd.as_str())
                {
                    return;
                }
                self.new_thread.git_asked = None;
                // A failed check shows nothing rather than an older state.
                self.new_thread.git = match result {
                    Ok(Reply::GitStatus(status)) => Some(status),
                    _ => None,
                };
                self.touch();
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
            Pending::Picture {
                thread_id,
                key,
                whole,
            } => self.on_picture(id, &thread_id, &key, whole, result),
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
                        trf!(
                            "电脑没有撤销这台设备：{failure}",
                            "The host did not revoke this device: {failure}"
                        ),
                    );
                }
            },
            Pending::Close | Pending::Presence => {}
            Pending::Work(pending) => self.on_work(pending, result),
            Pending::Flow(pending) => self.on_workflow_reply(pending, result),
            Pending::Usage(pending) => self.on_usage_reply(pending, result),
            Pending::Download(pending) => self.on_piece(pending, result),
            Pending::Ops(pending) => self.on_ops_reply(pending, result),
        }
        self.touch();
    }

    fn on_threads(&mut self, id: u64, generation: u64, more: bool, result: Result<Reply, Failure>) {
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
                self.reapply_upserts(id);
            }
            Err(Failure::Disconnected | Failure::NotSent) => {}
            Err(failure) => {
                self.notify(
                    NoticeKind::Error,
                    trf!(
                        "没能列出会话：{failure}",
                        "Could not list conversations: {failure}"
                    ),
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
            Ok(Reply::RelayOpen(snapshot, actions)) => {
                thread.apply_snapshot(*snapshot);
                thread.relay = Some(RelayGuards::new(*actions));
            }
            Err(Failure::Disconnected | Failure::NotSent) => thread.loading = false,
            Err(failure) => {
                thread.loading = false;
                thread.error = Some(failure.to_string());
            }
            Ok(_) => thread.loading = false,
        }
        self.load_older_request();
        self.read_viewed();
    }

    /// Goes back to a request that the agent waits on, so that its card can be answered.
    fn load_older_request(&mut self) {
        let timeline = self.thread.as_ref().and_then(|t| t.timeline.as_ref());
        if timeline.is_some_and(Timeline::has_older_request) {
            self.load_older();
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
                self.load_older_request();
            }
            Err(failure) if failure.code() == Some(ErrorCode::HistoryChanged) => {
                self.reopen_thread();
            }
            Err(Failure::Disconnected | Failure::NotSent) => {}
            Err(failure) => {
                self.notify(
                    NoticeKind::Error,
                    trf!(
                        "没能加载更早的消息：{failure}",
                        "Could not load older messages: {failure}"
                    ),
                );
            }
            Ok(_) => {}
        }
    }

    // --- composer -------------------------------------------------------------------------

    /// Replaces the text of a draft.
    pub fn set_draft_text(&mut self, key: &str, text: &str) {
        if self.drafts_held {
            return;
        }
        let draft = self.drafts.entry(key.to_owned()).or_default();
        if draft.text == text {
            return;
        }
        // Never delete a user-authored copy of a mention after an edit.
        draft.inserted.retain(|path| {
            let token = format!("@{path}");
            let Some(pos) = draft.text.find(&token) else {
                return false;
            };
            text.starts_with(&draft.text[..pos + token.len()]) && text.matches(&token).count() == 1
        });
        draft.text = text.to_owned();
        self.drafts_changed();
    }

    /// The user changed the composer of the draft `key` from `shown` to `text`. The draft may
    /// have changed since the composer last showed it, for example when a message came back
    /// into it or a command went in front; the edit then applies to the part of the draft it was
    /// made in, never over the whole draft. An edit that has no place in the draft any more is
    /// dropped: `false`, and the composer must show the draft again before it reports more.
    pub fn edit_draft_text(&mut self, key: &str, shown: &str, text: &str) -> bool {
        if self.drafts_held {
            return false;
        }
        let current = self.drafts.get(key).map_or("", |draft| draft.text.as_str());
        if current == shown {
            self.set_draft_text(key, text);
            return true;
        }
        match rebase_edit(current, shown, text) {
            Some(rebased) => {
                self.set_draft_text(key, &rebased);
                true
            }
            None => false,
        }
    }

    /// The saved drafts could not be read yet: see [`Refusal::DraftsUnread`].
    pub fn drafts_held(&self) -> bool {
        self.drafts_held
    }

    fn drafts_ready(&self) -> Result<(), Refusal> {
        if self.drafts_held {
            Err(Refusal::DraftsUnread)
        } else {
            Ok(())
        }
    }

    /// Holds the drafts until the app has read the saved ones and imported them with
    /// [`Self::import_drafts`].
    pub fn hold_drafts(&mut self) {
        self.drafts_held = true;
        self.touch();
    }

    /// Attaches a host file by its path inside the project. The `@path` mention goes into the
    /// text, which reaches the agent as typed; the `file` block is only a hint next to it.
    pub fn attach_file(&mut self, key: &str, path: &str) {
        if self.drafts_held {
            return;
        }
        let draft = self.drafts.entry(key.to_owned()).or_default();
        if draft.files.iter().any(|known| known == path) {
            return;
        }
        let mention = format!("@{path}");
        if without_mention(&draft.text, &mention) == draft.text {
            if !draft.text.is_empty() && !draft.text.ends_with(char::is_whitespace) {
                draft.text.push(' ');
            }
            draft.text.push_str(&mention);
            draft.text.push(' ');
            draft.inserted.push(path.to_owned());
        }
        draft.files.push(path.to_owned());
        self.drafts_changed();
    }

    /// Attaches an image from the phone. The screens offer the picker only for agents with
    /// `imageInput`, and sending checks the agent again.
    pub fn attach_image(
        &mut self,
        key: &str,
        mime_type: &str,
        bytes: &[u8],
    ) -> Result<(), Refusal> {
        if self.drafts_held {
            return Err(Refusal::DraftsUnread);
        }
        if !IMAGE_TYPES.contains(&mime_type) || bytes.is_empty() || bytes.len() > MAX_IMAGE_BYTES {
            return Err(Refusal::BadImage);
        }
        // Messages on their way back into this draft keep the room for their images.
        let returning = self.returning_images(key);
        let draft = self.drafts.entry(key.to_owned()).or_default();
        if draft.images.len() + returning >= MAX_IMAGES {
            return Err(Refusal::TooManyImages);
        }
        draft.images.push(DraftImage {
            mime_type: mime_type.to_owned(),
            id: random::hex(16),
            data: BASE64_STANDARD.encode(bytes).into(),
        });
        self.drafts_changed();
        Ok(())
    }

    /// Removes every attached file and image, with the mentions attaching added.
    pub fn clear_attachments(&mut self, key: &str) {
        let Some(draft) = self.drafts.get_mut(key) else {
            return;
        };
        for path in std::mem::take(&mut draft.inserted) {
            draft.text = without_mention(&draft.text, &format!("@{path}"));
        }
        draft.files.clear();
        draft.images.clear();
        self.drafts_changed();
    }

    /// The agent is listed and accepts images, so the screen may offer the image picker.
    pub fn accepts_images(&self, agent_id: &str) -> bool {
        self.agents
            .iter()
            .any(|agent| agent.id == agent_id && agent.capabilities.image_input)
    }

    /// Images go only to agents that take them. An agent missing from the list is left to the
    /// host, which refuses images itself.
    fn check_images(&self, draft: &Draft, agent_id: &str) -> Result<(), Refusal> {
        let refused = !draft.images.is_empty()
            && self
                .agents
                .iter()
                .any(|agent| agent.id == agent_id && !agent.capabilities.image_input);
        if refused {
            Err(Refusal::NoImageInput)
        } else {
            Ok(())
        }
    }

    /// Detaches a file. A mention that attaching added goes too; one the user typed stays.
    pub fn detach_file(&mut self, key: &str, path: &str) {
        let Some(draft) = self.drafts.get_mut(key) else {
            return;
        };
        draft.files.retain(|known| known != path);
        if let Some(position) = draft.inserted.iter().position(|known| known == path) {
            draft.inserted.remove(position);
            draft.text = without_mention(&draft.text, &format!("@{path}"));
        }
        self.drafts_changed();
    }

    /// Removes one attached phone image.
    pub fn detach_image(&mut self, key: &str, image_id: &str) {
        let Some(draft) = self.drafts.get_mut(key) else {
            return;
        };
        let before = draft.images.len();
        draft.images.retain(|image| image.id != image_id);
        if draft.images.len() != before {
            self.drafts_changed();
        }
    }

    /// Sends the draft of the open thread and lets the host decide how it meets a running turn.
    pub fn send(&mut self) -> Result<(), Refusal> {
        self.send_as(SendMode::Default)
    }

    /// Sends the draft of the open thread. `mode` only matters while a turn runs: it steers that
    /// turn or waits for it to end. Only this first submit carries the mode; a recovery check
    /// asks about the same `clientMessageId` and delivers nothing.
    pub fn send_as(&mut self, mode: SendMode) -> Result<(), Refusal> {
        self.ready()?;
        self.drafts_ready()?;
        let thread = self.thread.as_ref().ok_or(Refusal::NoThread)?;
        thread.check_write()?;
        if thread.option_change.is_some() || thread.ops.restoring() {
            return Err(Refusal::Busy);
        }
        let thread_id = thread.id.clone();
        let agent_id = thread
            .summary
            .as_ref()
            .map(|summary| summary.agent_id.clone())
            .unwrap_or_default();
        if let Some(draft) = self.drafts.get(&thread_id) {
            self.check_images(draft, &agent_id)?;
        }
        let draft = self.drafts.entry(thread_id.clone()).or_default();
        draft.settled()?;
        if draft.is_blank() {
            return Err(Refusal::Empty);
        }
        let key = thread_id.clone();
        let attempt = draft.hand_over(Target::Send { thread_id }).clone();
        self.drafts_changed();
        self.submit(&key, &attempt, false, mode);
        Ok(())
    }

    /// Sends a message, or with `recover` asks whether the host took it. The host tells by the ID,
    /// so a check carries no content: a picture would take as long as it did the first time.
    fn submit(&mut self, key: &str, attempt: &Attempt, recover: bool, mode: SendMode) {
        let recover_only = recover.then_some(true);
        let content = if recover { Vec::new() } else { attempt.content() };
        let pending = Pending::Submit {
            key: key.to_owned(),
            client_message_id: attempt.client_message_id.clone(),
            recover,
        };
        match &attempt.target {
            Target::Send { thread_id } => {
                // An explicit send-as-new can also queue before the queue event arrives.
                if !recover && let Some(t) = self.thread.as_mut()
                    && t.id == *thread_id && t.is_active()
                {
                    t.sent_during_turn = true;
                }
                let params = ThreadSendParams {
                    thread_id: thread_id.clone(),
                    content,
                    mode: mode.wire(),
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
                    parent_id: None,
                    agent_id: agent_id.clone(),
                    cwd: cwd.clone(),
                    content,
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
        if !checks.is_empty() {
            self.drafts_changed();
        }
        for (key, attempt) in checks {
            self.submit(&key, &attempt, true, SendMode::Default);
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
                self.settle(key);
                if let Reply::Thread(result) = reply {
                    // Settling the receipt never navigates: the user may have moved on.
                    self.started = Some(Started {
                        thread_id: result.thread.id.clone(),
                        key: key.to_owned(),
                        summary: result.thread.clone(),
                    });
                    self.merge_summaries(vec![result.thread]);
                }
            }
            Err(Failure::Malformed(_)) => {
                // Only a success carries a result to decode, so the host took the message.
                self.settle(key);
                self.notify(
                    NoticeKind::Info,
                    tr!(
                        "电脑已收到消息，但本应用没能读懂它的回复。请查看会话列表。",
                        "The host accepted the message, but this app could not read its answer. Check the conversation list."
                    ),
                );
                let project = self.list.project.clone();
                self.show_threads(project);
            }
            Err(Failure::Disconnected) => {
                attempt.delivery = Delivery::Unconfirmed;
                self.drafts_changed();
                self.notify(
                    NoticeKind::Info,
                    tr!(
                        "发送时连接断开了。Arco 会确认电脑是否收到，但不会重新发送。",
                        "The connection dropped while sending. Arco will check whether the host got the message; it will not resend it."
                    ),
                );
            }
            Err(Failure::NotSent) if recover => {
                // The check itself never left the phone; ask again on the next connection.
                attempt.delivery = Delivery::Unconfirmed;
                self.drafts_changed();
            }
            Err(failure) if failure.code() == Some(ErrorCode::DeliveryUnknown) => {
                if recover {
                    attempt.delivery = Delivery::Unknown;
                    self.drafts_changed();
                    self.notify(
                        NoticeKind::Error,
                        tr!(
                            "电脑无法确认这条消息。再次发送前请先查看会话。",
                            "The host cannot confirm this message. Check the conversation before sending it again."
                        ),
                    );
                } else {
                    attempt.delivery = Delivery::Checking;
                    let attempt = attempt.clone();
                    self.drafts_changed();
                    self.submit(key, &attempt, true, SendMode::Default);
                }
            }
            Err(failure) if recover => {
                attempt.delivery = Delivery::Unknown;
                self.drafts_changed();
                self.notify(
                    NoticeKind::Error,
                    trf!(
                        "没能确认是否送达：{failure}",
                        "Could not confirm delivery: {failure}"
                    ),
                );
            }
            Err(failure) => {
                self.not_sent(key);
                self.notify(
                    NoticeKind::Error,
                    trf!("没有发送：{failure}", "Not sent: {failure}"),
                );
            }
        }
    }

    /// The host has the message of the draft `key`. What the user wrote meanwhile stays.
    fn settle(&mut self, key: &str) {
        if let Some(draft) = self.drafts.get_mut(key) {
            draft.attempt = None;
            if *draft == Draft::default() {
                self.drafts.remove(key);
            }
            self.drafts_changed();
        }
    }

    /// The host did not get the message of the draft `key`. It goes back into the composer, or
    /// waits beside it while the user is already writing the next one: nothing changes under
    /// their hands.
    fn not_sent(&mut self, key: &str) {
        let Some(draft) = self.drafts.get_mut(key) else {
            return;
        };
        if draft.is_blank() && draft.returning.is_empty() {
            thread_ops::put_back_sent(draft);
        } else if let Some(attempt) = draft.attempt.as_mut() {
            attempt.delivery = Delivery::NotSent;
        }
        self.drafts_changed();
    }

    /// The message of the draft `key` that waits for the user, neither confirmed nor under way.
    fn waiting(&mut self, key: &str) -> Result<&mut Draft, Refusal> {
        self.drafts_ready()?;
        let draft = self.drafts.get_mut(key).ok_or(Refusal::Empty)?;
        match draft.settled() {
            Err(Refusal::Unsettled) => Ok(draft),
            Err(refusal) => Err(refusal),
            Ok(()) => Err(Refusal::Empty),
        }
    }

    /// Puts a message the host could not confirm, or did not take, back into its composer, ahead
    /// of what the user wrote since. Refused while its pictures have no room there.
    pub fn take_back_sent(&mut self, key: &str) -> Result<(), Refusal> {
        let returning = self.returning_images(key);
        let draft = self.waiting(key)?;
        let pictures = draft.attempt.as_ref().map_or(0, |attempt| attempt.images.len());
        if draft.images.len() + returning + pictures > MAX_IMAGES {
            return Err(Refusal::NoImageRoom);
        }
        thread_ops::put_back_sent(draft);
        self.drafts_changed();
        Ok(())
    }

    /// Forgets a message the host could not confirm or did not take. The user has seen to it.
    pub fn forget_sent(&mut self, key: &str) -> Result<(), Refusal> {
        self.waiting(key)?;
        self.settle(key);
        Ok(())
    }

    /// Sends the content of an attempt the host could not confirm, or did not take, once more, to
    /// the target it was meant for, under a new `clientMessageId`. For an unconfirmed one the user
    /// accepted the duplicate risk.
    pub fn resend(&mut self, key: &str) -> Result<(), Refusal> {
        self.ready()?;
        self.drafts_ready()?;
        // Like a first send, it waits for an edit or a file rewind of its conversation.
        if self
            .thread
            .as_ref()
            .is_some_and(|thread| thread.id == key && thread.ops.restoring())
        {
            return Err(Refusal::Busy);
        }
        let attempt = self.waiting(key)?.attempt.as_mut().ok_or(Refusal::Empty)?;
        attempt.client_message_id = random::client_message_id();
        attempt.delivery = Delivery::Sending;
        let attempt = attempt.clone();
        self.drafts_changed();
        self.submit(key, &attempt, false, SendMode::Default);
        Ok(())
    }

    /// Takes back first submits that are still in the outbox, into their composers. The app calls
    /// it when their receipt could not be saved: without one, a restart could not check whether
    /// the host got the message, so it is safer not to send it at all.
    pub fn withdraw_new_submits(&mut self, reason: &str) -> usize {
        let mut withdrawn = Vec::new();
        self.outbox
            .retain(|outgoing| match self.pending.get(&outgoing.id) {
                Some(Pending::Submit {
                    key,
                    client_message_id,
                    recover: false,
                }) => {
                    withdrawn.push((outgoing.id, key.clone(), client_message_id.clone()));
                    false
                }
                _ => true,
            });
        for (id, key, client_message_id) in &withdrawn {
            self.pending.remove(id);
            let ours = self
                .drafts
                .get(key)
                .and_then(|draft| draft.attempt.as_ref())
                .is_some_and(|attempt| &attempt.client_message_id == client_message_id);
            if ours {
                self.not_sent(key);
            }
        }
        if !withdrawn.is_empty() {
            self.notify(
                NoticeKind::Error,
                trf!("没有发送：{reason}", "Not sent: {reason}"),
            );
        }
        withdrawn.len()
    }

    /// Drafts, unresolved receipts and messages on their way back, for keeping across app
    /// restarts.
    pub fn export_drafts(&self) -> BTreeMap<String, Draft> {
        self.drafts
            .iter()
            .filter(|(_, draft)| {
                !draft.is_blank() || draft.attempt.is_some() || !draft.returning.is_empty()
            })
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
    /// host is reachable. Messages saved on their way back got no answer before the app stopped:
    /// the host may have taken them out of the conversation, so they go back into their drafts
    /// with a note to check, and nothing is sent again.
    pub fn import_drafts(&mut self, mut drafts: BTreeMap<String, Draft>) {
        self.drafts_held = false;
        self.return_unanswered(&mut drafts);
        self.drafts.extend(drafts);
        if self.link == Link::Ready {
            self.recover_attempts();
        }
        self.drafts_changed();
        self.touch();
    }

    // --- controls -------------------------------------------------------------------------

    /// Stops the running turn. Through a relay the stop names the turn on screen, so it can
    /// never stop a turn that started after it.
    pub fn interrupt(&mut self) -> Result<(), Refusal> {
        self.ready()?;
        let relay = self.on_relay();
        let id = self.next_id;
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        thread.check_write()?;
        if !relay && !thread.is_active() {
            return Err(Refusal::NotPending);
        }
        if thread.interrupting() {
            return Err(Refusal::Busy);
        }
        let thread_id = thread.id.clone();
        let guard = if relay {
            let guards = thread.relay.as_ref().ok_or(Refusal::Syncing)?;
            match (&guards.incarnation, &guards.turn_id) {
                (Some(incarnation), Some(turn_id)) => Some(RelayInterruptParams {
                    thread_id: thread_id.clone(),
                    incarnation: incarnation.clone(),
                    turn_id: turn_id.clone(),
                }),
                _ => return Err(Refusal::Syncing),
            }
        } else {
            None
        };
        thread.interrupt_request = Some(id);
        let pending = Pending::Interrupt {
            generation: thread.generation,
            thread_id: thread_id.clone(),
        };
        match guard {
            Some(params) => self.request("threads.interrupt", &params, ReplyKind::Empty, pending),
            None => {
                let params = ThreadIdParams { thread_id };
                self.request("threads.interrupt", &params, ReplyKind::Empty, pending);
            }
        }
        self.touch();
        Ok(())
    }

    /// A stop only belongs to the turn for which the user requested it. Drop an unsent
    /// request once that turn is gone and ignore any answer to an already forwarded one.
    fn clear_interrupt(&mut self) {
        if let Some(id) = self
            .thread
            .as_mut()
            .and_then(|thread| thread.interrupt_request.take())
        {
            self.pending.remove(&id);
            self.outbox.retain(|outgoing| outgoing.id != id);
        }
    }

    /// Removes one waiting message from the open thread's queue. The host checks that this
    /// device may: a managed thread's entry belongs to the device that queued it.
    pub fn cancel_queued(&mut self, queue_id: &str) -> Result<(), Refusal> {
        self.ready()?;
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        thread.check_write()?;
        if !thread.queue.iter().any(|message| message.id == queue_id) {
            return Err(Refusal::NotQueued);
        }
        if thread.is_queue_busy(queue_id) {
            return Err(Refusal::Busy);
        }
        thread.cancelling.insert(queue_id.to_owned());
        let params = ThreadQueueCancelParams {
            thread_id: thread.id.clone(),
            queue_id: queue_id.to_owned(),
        };
        let pending = Pending::CancelQueued {
            generation: thread.generation,
            thread_id: thread.id.clone(),
            queue_id: queue_id.to_owned(),
        };
        self.request("threads.cancelQueued", &params, ReplyKind::Empty, pending);
        self.touch();
        Ok(())
    }

    /// Delivers one waiting message into the running turn now, ahead of the others. The host
    /// checks that the turn takes input and that this device may; a refusal keeps it queued.
    pub fn steer_queued(&mut self, queue_id: &str) -> Result<(), Refusal> {
        self.ready()?;
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        thread.check_write()?;
        if !thread.is_active() {
            return Err(Refusal::NotPending);
        }
        if !thread.queue.iter().any(|message| message.id == queue_id) {
            return Err(Refusal::NotQueued);
        }
        if thread.is_queue_busy(queue_id) {
            return Err(Refusal::Busy);
        }
        thread.steering.insert(queue_id.to_owned());
        let params = ThreadQueueCancelParams {
            thread_id: thread.id.clone(),
            queue_id: queue_id.to_owned(),
        };
        let pending = Pending::SteerQueued {
            generation: thread.generation,
            thread_id: thread.id.clone(),
            queue_id: queue_id.to_owned(),
        };
        self.request("threads.steerQueued", &params, ReplyKind::Empty, pending);
        self.touch();
        Ok(())
    }

    /// The open thread's agent takes messages into a running turn (`midTurnInput`). Without it a
    /// message sent during a turn always waits for the turn to end.
    pub fn can_steer(&self) -> bool {
        let Some(agent_id) = self
            .thread
            .as_ref()
            .and_then(|thread| thread.summary.as_ref())
            .map(|summary| summary.agent_id.as_str())
        else {
            return false;
        };
        self.agents
            .iter()
            .any(|agent| agent.id == agent_id && agent.capabilities.mid_turn_input)
    }

    /// Answers a permission request or questions of the open thread. Only a request that is
    /// still pending in this thread, with one of its own option or question IDs, is sent, and
    /// only while the thread is not reloading: until the new snapshot arrives the request on
    /// screen may already be settled.
    pub fn respond(
        &mut self,
        request_id: &str,
        resolution: RequestResolution,
    ) -> Result<(), Refusal> {
        self.ready()?;
        let relay = self.on_relay();
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        thread.check_write()?;
        if thread.is_syncing() {
            return Err(Refusal::Syncing);
        }
        let request = thread
            .timeline
            .as_ref()
            .and_then(|timeline| timeline.pending_request(request_id))
            .ok_or(Refusal::NotPending)?;
        if thread.responding.contains(request_id) {
            return Err(Refusal::Busy);
        }
        validate_resolution(&request.body, &resolution)?;
        let guard = if relay {
            let guards = thread.relay.as_mut().ok_or(Refusal::Syncing)?;
            match guards.state(request) {
                Answerable::Yes => {}
                Answerable::Syncing => return Err(Refusal::Syncing),
                Answerable::Uncertain => return Err(Refusal::Uncertain),
                Answerable::OnHost => {
                    // The list may only be older than the request: look again.
                    guards.again = guards.refreshing;
                    let refresh = !guards.refreshing;
                    if refresh {
                        self.refresh_guards();
                    }
                    return Err(Refusal::OnHost);
                }
            }
            let incarnation = guards.incarnation.clone().ok_or(Refusal::Syncing)?;
            let (action_id, uncertain, _) =
                guards.actions.get_mut(request_id).ok_or(Refusal::OnHost)?;
            // Like the host: until the request settles, never answer it twice.
            *uncertain = true;
            Some((incarnation, action_id.clone()))
        } else {
            None
        };
        thread.responding.insert(request_id.to_owned());
        let params = ThreadRespondParams {
            thread_id: thread.id.clone(),
            request_id: request_id.to_owned(),
            resolution,
        };
        let pending = Pending::Respond {
            generation: thread.generation,
            thread_id: thread.id.clone(),
            request_id: request_id.to_owned(),
        };
        match guard {
            Some((incarnation, action_id)) => {
                let params = RelayRespondParams {
                    response: params,
                    incarnation,
                    action_id,
                };
                self.request("threads.respond", &params, ReplyKind::Empty, pending);
            }
            None => self.request("threads.respond", &params, ReplyKind::Empty, pending),
        }
        self.touch();
        Ok(())
    }

    /// The user opened the list of models, of the open conversation or of the form for a new
    /// one. When no model is known yet the agent is asked, which may start a session for it.
    pub fn list_models(&mut self, new_thread: bool) {
        if self.ready().is_err() {
            return;
        }
        if new_thread {
            let form = &self.new_thread;
            let missing = form
                .options
                .as_ref()
                .is_some_and(|answer| !options::has_models(&answer.options));
            if missing && !form.loading {
                self.prepare_new_options();
            }
        } else if self.thread.as_ref().is_some_and(|thread| {
            thread.writable() && !thread.options_loading && !options::has_models(&thread.options)
        }) {
            // A host lists nothing with a conversation that does not run and that it has no
            // stored options for.
            self.ask_thread_options(false);
        }
    }

    fn ask_thread_options(&mut self, prepare: bool) {
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        let Some(summary) = thread.summary.as_ref() else {
            return;
        };
        // Behind ACP, and with Pi, the history can name a model in another way than the options.
        let same_names = self
            .agents
            .iter()
            .any(|agent| agent.id == summary.agent_id && agent.kind != AgentKind::Acp);
        let model = summary.model.clone().filter(|_| same_names);
        let params = AgentOptionsParams {
            agent_id: summary.agent_id.clone(),
            cwd: summary.cwd.clone(),
            selected: model.map(|model| BTreeMap::from([("model".to_owned(), model)])),
            prepare: prepare.then_some(true),
            thread_id: None,
        };
        let pending = Pending::ThreadOptions {
            thread_id: thread.id.clone(),
            prepared: prepare,
        };
        thread.options_loading = true;
        self.request("agents.options", &params, ReplyKind::AgentOptions, pending);
        self.touch();
    }

    fn on_thread_options(
        &mut self,
        thread_id: &str,
        prepared: bool,
        result: Result<Reply, Failure>,
    ) {
        let Some(thread) = self.thread.as_mut().filter(|thread| thread.id == thread_id) else {
            return;
        };
        thread.options_loading = false;
        // What the conversation reports itself counts more, and may have arrived meanwhile.
        if options::has_models(&thread.options) || thread.option_change.is_some() {
            return;
        }
        match result {
            Ok(Reply::AgentOptions(answer)) => {
                if !prepared && !options::has_models(&answer.options) {
                    // Nothing stored, or stored from before the agent had a model service.
                    self.ask_thread_options(true);
                    return;
                }
                let own = std::mem::take(&mut thread.options);
                let model = thread.summary.as_ref().and_then(|s| s.model.as_deref());
                thread.options = options::offered(own, answer.options, model);
                thread.options_offered = true;
                thread.options_revision += 1;
            }
            Err(failure) => self.notify(
                NoticeKind::Error,
                trf!(
                    "没能加载模型：{failure}",
                    "Could not load the models: {failure}"
                ),
            ),
            Ok(_) => {}
        }
    }

    /// Changes a thread option such as the model. Keep the confirmed value until the host replies.
    pub fn set_option(
        &mut self,
        option_id: &str,
        value: &str,
        confirmed: bool,
    ) -> Result<(), Refusal> {
        self.ready()?;
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        thread.check_write()?;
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
        if option.current_value == value && !thread.options_offered {
            return Ok(());
        }

        thread.option_change = Some(OptionChange {
            option_id: option_id.to_owned(),
            revision: thread.options_revision,
            value: value.to_owned(),
        });
        let params = ThreadSetOptionParams {
            thread_id: thread.id.clone(),
            option_id: option_id.to_owned(),
            value: value.to_owned(),
        };
        let pending = Pending::SetOption {
            generation: thread.generation,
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
                if thread.options_revision != change.revision {
                    return;
                }
                thread.options = result.options;
                thread.options_offered = false;
                thread.options_revision += 1;
                let kept = thread
                    .options
                    .iter()
                    .find(|option| option.id == option_id)
                    .map(|option| option.current_value.clone());
                if kept.as_deref() != Some(change.value.as_str()) {
                    self.notify(
                        NoticeKind::Info,
                        tr!(
                            "智能体保留了原来的设置。",
                            "The agent kept its previous setting."
                        ),
                    );
                }
            }
            result => {
                let reason = match result {
                    Err(failure) => failure.to_string(),
                    Ok(_) => tr!("回答无法识别", "unexpected answer").to_owned(),
                };
                self.notify(
                    NoticeKind::Error,
                    trf!(
                        "设置没有更改：{reason}",
                        "The setting was not changed: {reason}"
                    ),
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
        self.ask_new_thread_git();
        self.touch();
    }

    /// Asks for the branch and the uncommitted changes of the form's folder, shown on its
    /// project card, each time the form opens and again after a reconnect. Until the answer the
    /// card shows none, and only the answer to the newest question counts.
    fn ask_new_thread_git(&mut self) {
        self.new_thread.git = None;
        self.new_thread.git_asked = None;
        let Some(cwd) = self.new_thread.cwd.clone() else {
            return;
        };
        if self.ready().is_err() {
            return;
        }
        let params = WorkspacePathParams { cwd: cwd.clone() };
        self.new_thread.git_asked = Some(self.next_id);
        self.request(
            "workspace.gitStatus",
            &params,
            ReplyKind::GitStatus,
            Pending::NewThreadGit { cwd },
        );
    }

    /// Asks for the branch and the uncommitted changes of the projects the home lists, the
    /// newest first, for the changes tab. What was read before shows until the new answers.
    /// Offline it only marks the tab as open: the next connection asks.
    pub fn ask_changes(&mut self) {
        self.changes.generation += 1;
        if self.ready().is_err() {
            return;
        }
        for cwd in self.changes_paths() {
            self.changes
                .by_project
                .entry(cwd.clone())
                .or_insert(ProjectChanges::Loading);
            self.ask_project_changes(cwd);
        }
        self.touch();
    }

    /// Once the changes tab was open, asks about the projects that came into its list without
    /// an answer, such as those of a list that arrived after the tab opened.
    fn ask_unread_changes(&mut self) {
        if self.changes.generation == 0 || self.ready().is_err() {
            return;
        }
        let unread: Vec<String> = self
            .changes_paths()
            .into_iter()
            .filter(|path| !self.changes.by_project.contains_key(path))
            .collect();
        if unread.is_empty() {
            return;
        }
        for cwd in unread {
            self.changes
                .by_project
                .insert(cwd.clone(), ProjectChanges::Loading);
            self.ask_project_changes(cwd);
        }
        self.touch();
    }

    /// The projects the changes tab asks about: those the home lists, the newest first, at most
    /// `CHANGES_LIMIT`.
    fn changes_paths(&self) -> Vec<String> {
        let mut projects: Vec<&Project> = self.visible_projects().collect();
        projects.sort_by_key(|project| {
            std::cmp::Reverse(
                project
                    .last_root_activity_at
                    .or(project.last_activity_at)
                    .unwrap_or(0),
            )
        });
        projects
            .into_iter()
            .take(CHANGES_LIMIT)
            .map(|project| project.path.clone())
            .collect()
    }

    fn ask_project_changes(&mut self, cwd: String) {
        let params = WorkspacePathParams { cwd: cwd.clone() };
        let generation = self.changes.generation;
        self.request(
            "workspace.gitStatus",
            &params,
            ReplyKind::GitStatus,
            Pending::ProjectChanges { cwd, generation },
        );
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
        form.model_change = None;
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
            // Only the model decides what the other options offer.
            selected: form
                .model_change
                .clone()
                .map(|model| BTreeMap::from([model])),
            prepare: prepare.then_some(true),
            thread_id: None,
        };
        self.touch();
        if self.ready().is_err() {
            self.new_thread.loading = false;
            self.new_thread.model_change = None;
            return;
        }
        self.request(
            "agents.options",
            &params,
            ReplyKind::AgentOptions,
            Pending::AgentOptions {
                generation,
                prepared: prepare,
            },
        );
    }

    /// Shows the options the form asked for. A new model counts once the answer has it in use;
    /// until then, and when it is refused, the form keeps the options it had.
    fn on_agent_options(&mut self, prepared: bool, result: Result<Reply, Failure>) {
        self.new_thread.loading = false;
        let change = self.new_thread.model_change.take();
        let mut answer = match result {
            Ok(Reply::AgentOptions(answer)) => answer,
            Err(failure) => {
                let text = if change.is_some() {
                    trf!(
                        "模型没有切换：{failure}",
                        "The model was not changed: {failure}"
                    )
                } else {
                    trf!(
                        "没能加载选项：{failure}",
                        "Could not load options: {failure}"
                    )
                };
                self.notify(NoticeKind::Error, text);
                return;
            }
            Ok(_) => return,
        };
        if let Some((option_id, value)) = change {
            let in_use = !answer.needs_session
                && answer
                    .options
                    .iter()
                    .any(|option| option.id == option_id && option.current_value == value);
            if !in_use && !prepared {
                // The host answers from what it has stored. An agent that reports its options
                // per session has nothing stored for a model nobody used here, so it is asked.
                self.new_thread.model_change = Some((option_id, value));
                self.load_new_options(true);
                return;
            }
            if !in_use {
                self.notify(
                    NoticeKind::Info,
                    tr!(
                        "智能体没有换用这个模型，仍使用原来的模型。",
                        "The agent did not switch to this model and keeps the previous one."
                    ),
                );
                return;
            }
            // A thinking level belongs to the model it was chosen for.
            self.new_thread.selected.retain(|id, _| {
                answer.options.iter().any(|option| {
                    option.id == *id && option.category != ConfigCategory::ThoughtLevel
                })
            });
            self.new_thread.selected.insert(option_id, value);
        }
        self.new_thread.selected.retain(|id, value| {
            let offered = answer.options.iter_mut().find(|option| {
                option.id == *id && option.choices.iter().any(|choice| choice.value == *value)
            });
            if let Some(option) = offered {
                option.current_value.clone_from(value);
                true
            } else {
                false
            }
        });
        self.new_thread.options = Some(answer);
    }

    /// Changes one option of the new conversation. A model loads the options that depend on it;
    /// every other choice applies at once.
    pub fn set_new_option(
        &mut self,
        option_id: &str,
        value: &str,
        confirmed: bool,
    ) -> Result<(), Refusal> {
        self.ready()?;
        if self.new_thread.loading {
            return Err(Refusal::Busy);
        }
        let option = self
            .new_thread
            .options
            .as_mut()
            .and_then(|options| {
                options
                    .options
                    .iter_mut()
                    .find(|option| option.id == option_id)
            })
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
        if option.category == ConfigCategory::Model {
            self.new_thread.model_change = Some((option_id.to_owned(), value.to_owned()));
            self.load_new_options(false);
        } else {
            option.current_value = value.to_owned();
            self.new_thread
                .selected
                .insert(option_id.to_owned(), value.to_owned());
            self.touch();
        }
        Ok(())
    }

    /// The draft key of the new-conversation form on screen.
    pub fn new_thread_draft_key(&self) -> Option<String> {
        self.new_thread.cwd.as_deref().map(new_thread_key)
    }

    /// Starts a conversation in the form's project with that project's draft as its first
    /// message. The receipt keeps the agent, folder and options it was sent with.
    pub fn start_thread(&mut self) -> Result<(), Refusal> {
        self.ready()?;
        self.drafts_ready()?;
        let form = &self.new_thread;
        let (Some(cwd), Some(agent_id)) = (form.cwd.clone(), form.agent_id.clone()) else {
            return Err(Refusal::NoAgent);
        };
        if form.model_change.is_some() {
            return Err(Refusal::Busy);
        }
        let options = form.selected.clone();
        let key = new_thread_key(&cwd);
        if let Some(draft) = self.drafts.get(&key) {
            self.check_images(draft, &agent_id)?;
        }
        let draft = self.drafts.entry(key.clone()).or_default();
        draft.settled()?;
        if draft.is_blank() {
            return Err(Refusal::Empty);
        }
        let target = Target::Start {
            agent_id,
            cwd,
            options,
        };
        let attempt = draft.hand_over(target).clone();
        self.drafts_changed();
        self.submit(&key, &attempt, false, SendMode::Default);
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
            edge: None,
            known_snapshot: None,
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
            let picture = crate::media::image_mime(path).is_some();
            let params = WorkspaceFileParams {
                cwd,
                path: path.to_owned(),
                edge: picture.then_some(crate::media::FULL_SIDE),
                known_snapshot: None,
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

#[path = "session_work.rs"]
mod work;

#[path = "session_usage.rs"]
mod tokens;

#[path = "session_download.rs"]
mod download;
pub use download::{Download, exchange_folder, file_name};

#[path = "session_workflows.rs"]
mod flows;
pub use flows::StepAction;
#[cfg(test)]
#[path = "session_tests.rs"]
mod tests;

#[path = "pictures.rs"]
mod pictures;
use pictures::Pictures;
pub use pictures::{ChatPicture, PictureKey};

#[path = "thread_ops.rs"]
mod thread_ops;
pub use thread_ops::{
    Children, EditFrom, Find, ItemActions, MENTION_FILES, Mentions, Rewind, RewindPhase, Side,
    SideEntry, Suggestion, ThreadOps, accept_mention, is_own, mention_at,
};

/// `round_trip` in milliseconds, rounded to the nearest.
fn whole_millis(round_trip: Duration) -> u64 {
    u64::try_from(round_trip.as_micros().saturating_add(500) / 1000).unwrap_or(u64::MAX)
}

/// Why a queued message did not go into the running turn. The host keeps it queued unless the
/// outcome is unknown.
fn steer_failure_text(failure: &Failure) -> String {
    match failure.code() {
        Some(ErrorCode::Unauthorized) => tr!(
            "这条排队消息属于另一台设备，请在那台设备或电脑上处理。",
            "This queued message belongs to another device. Handle it there or on the host."
        )
        .to_owned(),
        Some(ErrorCode::Busy) => tr!(
            "当前回合现在不能插入消息，它仍在队列里。",
            "The running turn cannot take it right now. It stays in the queue."
        )
        .to_owned(),
        _ if failure.is_uncertain() => tr!(
            "无法确认这条消息是否已插入当前回合，请先查看会话。",
            "Could not confirm whether the message reached the running turn. Check the conversation first."
        )
        .to_owned(),
        _ => trf!(
            "没能立即发送排队消息：{failure}",
            "Could not send the queued message now: {failure}"
        ),
    }
}

/// `text` without its last whole-word `mention` and the space attaching put after it.
/// `current` with the composer's edit from `shown` to `text` made where `shown` sits in it:
/// `shown` found once in `current`, or nothing shown, when what was typed follows the draft.
/// `None` when the edit has no single place.
fn rebase_edit(current: &str, shown: &str, text: &str) -> Option<String> {
    if shown.is_empty() {
        if current.trim().is_empty() {
            return Some(text.to_owned());
        }
        if text.is_empty() {
            return Some(current.to_owned());
        }
        let gap = if current.ends_with(char::is_whitespace) {
            ""
        } else {
            "\n\n"
        };
        return Some(format!("{current}{gap}{text}"));
    }
    let at = current.find(shown)?;
    if current.rfind(shown) != Some(at) {
        return None;
    }
    Some(format!(
        "{}{text}{}",
        &current[..at],
        &current[at + shown.len()..]
    ))
}

/// The answer read the agent's limits after the reading known now.
fn limits_read_later(answer: &AgentInfo, known: &AgentInfo) -> bool {
    match (answer.rate_limits_updated_at, known.rate_limits_updated_at) {
        (Some(answer), Some(known)) => answer > known,
        (Some(_), None) => true,
        _ => false,
    }
}

fn without_mention(text: &str, mention: &str) -> String {
    let mut search = text.len();
    while let Some(start) = text[..search].rfind(mention) {
        let end = start + mention.len();
        let before = text[..start].chars().next_back();
        let after = text[end..].chars().next();
        if before.is_none_or(char::is_whitespace) && after.is_none_or(char::is_whitespace) {
            let end = if after == Some(' ') { end + 1 } else { end };
            let start = if after != Some(' ') && before == Some(' ') {
                start - 1
            } else {
                start
            };
            return format!("{}{}", &text[..start], &text[end..]);
        }
        search = start;
    }
    text.to_owned()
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
                let Some(values) = answers.get(&question.id) else {
                    if question.optional {
                        continue;
                    }
                    return Err(Refusal::Incomplete);
                };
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
