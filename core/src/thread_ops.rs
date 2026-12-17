//! Operations on the open conversation besides sending and answering: forking it, editing it
//! from an earlier message (`threads.rollback`), putting files back (`threads.rewindFiles`), side
//! questions, finding text, taking a queued message back into the composer, `@` suggestions, its
//! sub-conversations, and telling the host that the user saw a failed turn.
//!
//! Each answer is matched to the conversation and to the operation's own serial, not to the
//! snapshot generation: the host has already acted on the request, so its outcome still applies
//! after the conversation reloaded. A queued message taken back and a message edited from go back
//! into the conversation's draft, ahead of what the user typed meanwhile, so their text is never
//! lost; until they are back the draft cannot be sent.
//!
//! This is a child module of [`crate::session`], so it reads the session's own state directly.

use std::collections::HashSet;

use arco_proto::{
    AgentCapabilities, ContentBlock, Item, ItemKind, MentionTarget, ThreadStatus, ThreadSummary,
    rpc::{
        AgentMentionsParams, ErrorCode, FsFindParams, RewindFilesResult,
        ThreadAcknowledgeFailureParams, ThreadFindMatch, ThreadFindParams, ThreadForkParams,
        ThreadIdParams, ThreadQueueCancelParams, ThreadRewindFilesParams, ThreadRollbackParams,
        ThreadSideQuestionParams, ThreadsListParams,
    },
};

use super::{DraftImage, LIST_PAGE, MAX_IMAGES, NoticeKind, Pending, Refusal, Session};
use crate::{
    random,
    rpc::{Failure, Reply, ReplyKind},
    timeline::Timeline,
    tr, trf,
};

/// Project files one `@` search lists, like the desktop composer.
pub const MENTION_FILES: u32 = 30;
/// Agent entries the `@` menu lists before anything is typed after the `@`.
const FIRST_TARGETS: usize = 6;
/// Agent entries it lists for a typed query.
const MATCHED_TARGETS: usize = 30;

/// What the open conversation's operations show and wait for. It belongs to one open
/// conversation and goes away with it.
#[derive(Debug, Clone, Default)]
pub struct ThreadOps {
    /// The find bar, while it is open.
    pub find: Option<Find>,
    pub side: Side,
    /// The file rewind dialog, while it is open.
    pub rewind: Option<Rewind>,
    /// The sub-conversations, once asked for.
    pub children: Option<Children>,
    pub mentions: Mentions,
    /// Queued messages on their way back into the composer.
    pub editing: HashSet<String>,
    /// An edit from an earlier message is on its way.
    pub rolling_back: bool,
    /// A fork is on its way.
    pub forking: bool,
    forked: Option<ThreadSummary>,
    jump: Option<Jump>,
    jumped: Option<String>,
    /// The failure this phone told the host the user saw.
    acknowledged: Option<String>,
    serial: u64,
}

impl ThreadOps {
    /// Content is on its way back into the draft, so the draft must not be sent before it arrives.
    pub fn restoring(&self) -> bool {
        self.rolling_back || !self.editing.is_empty()
    }

    fn next_serial(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }
}

/// What one item of the conversation offers besides copying.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ItemActions {
    /// Fork the conversation up to the end of this turn.
    pub fork_turn: Option<String>,
    /// Take this message and everything after it out, back into the composer.
    pub edit: bool,
    /// Put the files back to how they were before this message.
    pub rewind: bool,
}

/// The find bar of the open conversation (`threads.find`).
#[derive(Debug, Clone, Default)]
pub struct Find {
    /// What the find field holds.
    pub query: String,
    /// The query the matches belong to.
    pub matched: String,
    /// Oldest first.
    pub matches: Vec<ThreadFindMatch>,
    pub error: Option<String>,
    /// The search on its way. One at a time: text typed meanwhile is searched when it returns.
    sent: Option<u64>,
}

impl Find {
    pub fn searching(&self) -> bool {
        self.sent.is_some()
    }
}

/// Side questions (`threads.sideQuestion`): answered from the conversation's context, never
/// added to it, and asked without interrupting a running turn.
#[derive(Debug, Clone, Default)]
pub struct Side {
    /// The side question panel is open.
    pub open: bool,
    /// Oldest first.
    pub entries: Vec<SideEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideEntry {
    pub question: String,
    /// `None` while the agent answers; the answer, or why there is none.
    pub answer: Option<Result<String, String>>,
    serial: u64,
}

/// Putting the files back to a user message's checkpoint (`threads.rewindFiles`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Rewind {
    pub item_id: String,
    pub phase: RewindPhase,
    serial: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RewindPhase {
    /// The agent checks which files would change.
    Checking,
    /// Waiting for the user, with what the check found, or `None` when the agent cannot check.
    Ready(Option<RewindFilesResult>),
    /// The files are being put back.
    Rewinding,
    /// The files are back, except for this many a link in their path made unsafe to restore.
    Skipped(u64),
    /// Nothing was put back, for this reason.
    Failed(String),
}

/// The conversations the open one started (`threads.list` with `parentId`).
#[derive(Debug, Clone, Default)]
pub struct Children {
    pub loading: bool,
    /// Newest first.
    pub threads: Vec<ThreadSummary>,
    pub error: Option<String>,
    serial: u64,
}

/// What the composer's `@` menu offers: the agent's own entries (`agents.mentions`) and project
/// files (`fs.find`).
#[derive(Debug, Clone, Default)]
pub struct Mentions {
    /// The `@` word at the caret, without the `@`; `None` when the caret is not in one.
    pub query: Option<String>,
    /// The agent's entries, once loaded.
    pub targets: Option<Vec<MentionTarget>>,
    /// Project files found for `files_query`.
    pub files: Vec<String>,
    pub files_query: Option<String>,
    targets_asked: bool,
    /// The file search on its way, by query. One at a time, like [`Find`].
    files_sent: Option<String>,
}

/// One entry of the `@` menu and what choosing it inserts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Suggestion {
    pub label: String,
    pub detail: String,
    /// Replaces the `@` word, a space included.
    pub insert: String,
    /// A project file, which also goes along as a `file` block.
    pub path: Option<String>,
}

#[derive(Debug, Clone)]
struct Jump {
    item_id: String,
    ordinal: u64,
    /// The paging cursor when the last older page was asked for. Still the same once that page
    /// settled means the page never came, so the jump stops instead of asking forever.
    asked_at: Option<u64>,
}

/// What an operation waits for. Its answer is matched by conversation and serial.
#[derive(Debug, Clone)]
pub(super) enum OpsPending {
    Fork {
        thread_id: String,
    },
    Edit {
        thread_id: String,
        content: Vec<ContentBlock>,
    },
    Rewind {
        thread_id: String,
        serial: u64,
        dry_run: bool,
    },
    Side {
        thread_id: String,
        serial: u64,
    },
    Find {
        thread_id: String,
        serial: u64,
        query: String,
    },
    EditQueued {
        thread_id: String,
        queue_id: String,
        content: Vec<ContentBlock>,
    },
    Targets {
        thread_id: String,
    },
    Files {
        thread_id: String,
        query: String,
    },
    Children {
        thread_id: String,
        serial: u64,
    },
    Acknowledge {
        thread_id: String,
        failure_id: String,
    },
}

/// The `@` word that ends at `caret` in `text`: the byte index of its `@` and what follows it.
/// The `@` starts the text or follows white space, and the word holds no space or second `@`.
pub fn mention_at(text: &str, caret: usize) -> Option<(usize, &str)> {
    let before = text.get(..caret)?;
    let at = before.rfind('@')?;
    let query = &before[at + 1..];
    let starts_word = before[..at]
        .chars()
        .next_back()
        .is_none_or(char::is_whitespace);
    (starts_word && !query.contains(char::is_whitespace)).then_some((at, query))
}

/// `text` with the `@` word from `at` to `caret` replaced by `insert`, and the caret after it.
pub fn accept_mention(text: &str, at: usize, caret: usize, insert: &str) -> (String, usize) {
    (
        format!("{}{insert}{}", &text[..at], &text[caret..]),
        at + insert.len(),
    )
}

/// Agent entries whose name holds `query`, best first: a name that starts with it or has it after
/// a `:`, then by where it appears, then by name.
fn rank_targets<'a>(
    targets: &'a [MentionTarget],
    query: &str,
    limit: usize,
) -> Vec<&'a MentionTarget> {
    let mut ranked: Vec<(usize, &MentionTarget)> = targets
        .iter()
        .filter_map(|target| {
            let name = target.name.to_lowercase();
            let at = name.find(query)?;
            let first = at == 0 || name.contains(&format!(":{query}"));
            Some((if first { 0 } else { 1 + at }, target))
        })
        .collect();
    ranked.sort_by(|left, right| left.0.cmp(&right.0).then(left.1.name.cmp(&right.1.name)));
    ranked
        .into_iter()
        .take(limit)
        .map(|(_, target)| target)
        .collect()
}

/// The query's characters appear in the path in order, so results of an earlier query never
/// offer a file the current one rules out.
fn still_matches(path: &str, query: &str) -> bool {
    let path = path.to_lowercase().replace('\\', "/");
    let mut rest = path.as_str();
    for ch in query.to_lowercase().replace('\\', "/").chars() {
        match rest.find(ch) {
            Some(at) => rest = &rest[at + ch.len_utf8()..],
            None => return false,
        }
    }
    true
}

/// The turn ended in the loaded history, so a fork can cut after it.
fn turn_ended(timeline: &Timeline, turn_id: &str) -> bool {
    timeline.items().iter().any(|item| {
        matches!(item.kind, ItemKind::TurnEnd { .. }) && item.turn_id.as_deref() == Some(turn_id)
    })
}

/// The user message opened its turn. A message that joined a running turn cannot be taken back
/// alone, and the oldest loaded turn may have opened on a page that is not loaded yet.
fn opens_turn(timeline: &Timeline, item_id: &str) -> bool {
    let items = timeline.items();
    let mut opened: HashSet<&str> = HashSet::new();
    if timeline.has_more()
        && let Some(turn_id) = items.front().and_then(|item| item.turn_id.as_deref())
    {
        opened.insert(turn_id);
    }
    for item in items {
        let ItemKind::UserMessage { .. } = item.kind else {
            continue;
        };
        let Some(turn_id) = item.turn_id.as_deref() else {
            continue;
        };
        let opener = opened.insert(turn_id);
        if item.id == item_id {
            return opener;
        }
    }
    false
}

fn latest_user_message(timeline: &Timeline) -> Option<&Item> {
    timeline
        .items()
        .iter()
        .rev()
        .find(|item| matches!(item.kind, ItemKind::UserMessage { .. }))
}

/// How a rewind answer ends.
enum Rewound {
    Phase(RewindPhase),
    Done,
}

fn rewind_outcome(dry_run: bool, result: Result<Reply, Failure>) -> Rewound {
    let unavailable = || {
        tr!(
            "这条消息没有可用的文件检查点。",
            "No file checkpoint is available for this message."
        )
        .to_owned()
    };
    match result {
        Ok(Reply::RewindFiles(result)) if !result.can_rewind => Rewound::Phase(
            RewindPhase::Failed(result.error.unwrap_or_else(unavailable)),
        ),
        Ok(Reply::RewindFiles(result)) if dry_run => {
            Rewound::Phase(RewindPhase::Ready(Some(result)))
        }
        Ok(Reply::RewindFiles(result)) if result.skipped_links > 0 => {
            Rewound::Phase(RewindPhase::Skipped(result.skipped_links))
        }
        Ok(Reply::RewindFiles(_)) => Rewound::Done,
        Ok(_) => Rewound::Phase(RewindPhase::Failed(unavailable())),
        Err(failure) if !dry_run && failure.is_uncertain() => Rewound::Phase(RewindPhase::Failed(
            tr!(
                "连接断开了，无法确认文件是否已恢复，请在电脑上查看。",
                "The connection dropped; check on the computer whether the files were restored."
            )
            .to_owned(),
        )),
        Err(failure) => Rewound::Phase(RewindPhase::Failed(failure.to_string())),
    }
}

fn skipped_text(count: u64) -> String {
    trf!(
        "文件已恢复，但有 {count} 个文件的路径上有链接，恢复不安全，已保持原样。",
        "Files rewound, except {count} that a link in their path made unsafe to restore."
    )
}

impl Session {
    /// The capabilities of the open conversation's agent, when the agent is listed.
    fn open_capabilities(&self) -> Option<&AgentCapabilities> {
        let agent_id = &self.thread.as_ref()?.summary.as_ref()?.agent_id;
        self.agents
            .iter()
            .find(|agent| &agent.id == agent_id)
            .map(|agent| &agent.capabilities)
    }

    /// The open conversation, when its history can change now: connected, loaded, continuable
    /// and no turn running.
    fn editable_thread(&self) -> Result<&super::OpenThread, Refusal> {
        self.ready()?;
        let thread = self.thread.as_ref().ok_or(Refusal::NoThread)?;
        thread.check_write()?;
        if thread.is_active() {
            return Err(Refusal::Running);
        }
        Ok(thread)
    }

    /// What the open conversation offers for one of its items now.
    pub fn item_actions(&self, item_id: &str) -> ItemActions {
        let (Some(caps), Ok(thread)) = (self.open_capabilities(), self.editable_thread()) else {
            return ItemActions::default();
        };
        let Some((timeline, item)) = thread
            .timeline
            .as_ref()
            .and_then(|timeline| Some((timeline, timeline.item(item_id)?)))
        else {
            return ItemActions::default();
        };
        let user = matches!(item.kind, ItemKind::UserMessage { .. });
        ItemActions {
            fork_turn: item
                .turn_id
                .clone()
                .filter(|turn_id| caps.fork.at_turn && turn_ended(timeline, turn_id)),
            edit: user && caps.history_edit.rollback_conversation && opens_turn(timeline, item_id),
            rewind: user && caps.history_edit.rewind_files,
        }
    }

    /// The whole open conversation can be forked now.
    pub fn can_fork_whole(&self) -> bool {
        self.open_capabilities().is_some_and(|caps| caps.fork.whole)
            && self.editable_thread().is_ok()
    }

    /// The open conversation's agent answers side questions.
    pub fn can_ask_side(&self) -> bool {
        self.open_capabilities()
            .is_some_and(|caps| caps.side_question)
            && self
                .thread
                .as_ref()
                .and_then(|thread| thread.summary.as_ref())
                .is_some_and(|summary| summary.resumable)
    }

    // --- fork ---------------------------------------------------------------------------------

    /// Forks the open conversation into a new one, up to the end of `turn_id` or all of it. The
    /// host opens the fork for this connection; [`Self::take_forked`] hands it to the screen.
    pub fn fork(&mut self, turn_id: Option<&str>) -> Result<(), Refusal> {
        let fork = self
            .open_capabilities()
            .map(|caps| caps.fork.clone())
            .unwrap_or_default();
        let thread = self.editable_thread()?;
        let allowed = match turn_id {
            Some(_) => fork.at_turn,
            None => fork.whole,
        };
        if !allowed {
            return Err(Refusal::Unsupported);
        }
        if thread.ops.forking {
            return Err(Refusal::Busy);
        }
        let thread_id = thread.id.clone();
        let params = ThreadForkParams {
            thread_id: thread_id.clone(),
            turn_id: turn_id.map(str::to_owned),
        };
        if let Some(thread) = self.thread.as_mut() {
            thread.ops.forking = true;
        }
        let pending = Pending::Ops(OpsPending::Fork { thread_id });
        self.request("threads.fork", &params, ReplyKind::Thread, pending);
        self.touch();
        Ok(())
    }

    /// The conversation a fork of the open one created, once.
    pub fn take_forked(&mut self) -> Option<ThreadSummary> {
        self.thread.as_mut()?.ops.forked.take()
    }

    /// Unsubscribes from a conversation the host opened for this connection but the screen
    /// does not show.
    pub fn release_thread(&mut self, thread_id: &str) {
        let shown = self
            .thread
            .as_ref()
            .is_some_and(|thread| thread.id == thread_id);
        if !shown && self.ready().is_ok() {
            let params = ThreadIdParams {
                thread_id: thread_id.to_owned(),
            };
            self.request("threads.close", &params, ReplyKind::Empty, Pending::Close);
        }
    }

    fn on_forked(&mut self, thread_id: &str, result: Result<Reply, Failure>) {
        if let Some(thread) = self.thread.as_mut().filter(|thread| thread.id == thread_id) {
            thread.ops.forking = false;
        }
        let summary = match result {
            Ok(Reply::Thread(result)) => result.thread,
            Ok(_) => return,
            Err(failure) => {
                self.notify(
                    NoticeKind::Error,
                    trf!(
                        "没能分叉会话：{failure}",
                        "Could not fork the conversation: {failure}"
                    ),
                );
                return;
            }
        };
        self.merge_summaries(vec![summary.clone()]);
        match self.thread.as_mut().filter(|thread| thread.id == thread_id) {
            Some(thread) => thread.ops.forked = Some(summary),
            None => {
                self.release_thread(&summary.id);
                self.notify(
                    NoticeKind::Info,
                    trf!(
                        "已分叉为“{}”，可在会话列表中打开。",
                        "Forked as \"{}\". Open it from the conversation list.",
                        summary.title
                    ),
                );
            }
        }
    }

    // --- edit from a message --------------------------------------------------------------------

    /// Takes the user message `item_id` and everything after it out of the conversation
    /// (`threads.rollback`) and puts the message back into the composer. The host refuses if a
    /// newer message arrived meanwhile: `lastSeenUserMessageId` names the newest one on screen.
    /// Files on disk stay as they are.
    pub fn edit_from(&mut self, item_id: &str) -> Result<(), Refusal> {
        let rollback = self
            .open_capabilities()
            .is_some_and(|caps| caps.history_edit.rollback_conversation);
        let thread = self.editable_thread()?;
        if !rollback {
            return Err(Refusal::Unsupported);
        }
        if thread.ops.restoring() {
            return Err(Refusal::Busy);
        }
        let timeline = thread.timeline.as_ref().ok_or(Refusal::Syncing)?;
        let item = timeline.item(item_id).ok_or(Refusal::Gone)?;
        let (ItemKind::UserMessage { content }, Some(turn_id)) = (&item.kind, &item.turn_id) else {
            return Err(Refusal::Unsupported);
        };
        if !opens_turn(timeline, item_id) {
            return Err(Refusal::Unsupported);
        }
        let latest = latest_user_message(timeline).ok_or(Refusal::Gone)?;
        if self
            .drafts
            .get(&thread.id)
            .is_some_and(super::Draft::is_locked)
        {
            return Err(Refusal::Busy);
        }
        let params = ThreadRollbackParams {
            thread_id: thread.id.clone(),
            before_turn_id: turn_id.clone(),
            last_seen_user_message_id: latest.id.clone(),
        };
        let pending = Pending::Ops(OpsPending::Edit {
            thread_id: thread.id.clone(),
            content: content.clone(),
        });
        if let Some(thread) = self.thread.as_mut() {
            thread.ops.rolling_back = true;
        }
        self.request("threads.rollback", &params, ReplyKind::Empty, pending);
        self.touch();
        Ok(())
    }

    fn on_edited(
        &mut self,
        thread_id: &str,
        content: &[ContentBlock],
        result: Result<Reply, Failure>,
    ) {
        let open = match self.thread.as_mut().filter(|thread| thread.id == thread_id) {
            Some(thread) => {
                thread.ops.rolling_back = false;
                true
            }
            None => false,
        };
        match result {
            Ok(_) => {
                self.restore_draft(thread_id, content);
                // The host announces the change with `app.resync` too; reload either way.
                if open {
                    self.reopen_thread();
                }
            }
            Err(failure) if failure.is_uncertain() => {
                self.restore_draft(thread_id, content);
                self.notify(
                    NoticeKind::Info,
                    tr!(
                        "编辑时连接断开了。消息已放回输入框，发送前请先查看会话。",
                        "The connection dropped while editing. The message is back in the composer; check the conversation before sending it."
                    ),
                );
            }
            Err(failure) => self.notify(
                NoticeKind::Error,
                trf!(
                    "没能从这里编辑：{failure}",
                    "Could not edit from here: {failure}"
                ),
            ),
        }
    }

    /// Puts sent content back into a draft, ahead of what the draft holds: the text first, the
    /// files and images beside the draft's own. An image the host only names by address, or one
    /// past the limit, cannot come back; the user is told.
    fn restore_draft(&mut self, key: &str, content: &[ContentBlock]) {
        let draft = self.drafts.entry(key.to_owned()).or_default();
        let mut texts = Vec::new();
        let mut images = Vec::new();
        let mut lost = 0;
        for block in content {
            match block {
                ContentBlock::Text { text } => texts.push(text.as_str()),
                ContentBlock::File { path, .. } => {
                    if !draft.files.contains(path) {
                        draft.files.push(path.clone());
                    }
                }
                ContentBlock::Image {
                    mime_type,
                    data: Some(data),
                    ..
                } if draft.images.len() + images.len() < MAX_IMAGES => images.push(DraftImage {
                    mime_type: mime_type.clone(),
                    id: random::hex(16),
                    data: data.as_str().into(),
                }),
                ContentBlock::Image { .. } => lost += 1,
            }
        }
        let restored = texts.join("\n");
        draft.text = [restored.as_str(), draft.text.as_str()]
            .into_iter()
            .filter(|part| !part.trim().is_empty())
            .collect::<Vec<_>>()
            .join("\n\n");
        draft.images.splice(0..0, images);
        self.drafts_changed();
        if lost > 0 {
            self.notify(
                NoticeKind::Info,
                tr!(
                    "有图片没能放回输入框，请重新添加。",
                    "Some images could not be put back. Add them again."
                ),
            );
        }
    }

    // --- rewind files -------------------------------------------------------------------------

    /// Opens the file rewind to the user message `item_id`. An agent that can check first
    /// reports which files would change; [`Self::confirm_rewind`] then puts them back.
    pub fn begin_rewind(&mut self, item_id: &str) -> Result<(), Refusal> {
        let edits = self
            .open_capabilities()
            .map(|caps| caps.history_edit.clone())
            .unwrap_or_default();
        let thread = self.editable_thread()?;
        if !edits.rewind_files {
            return Err(Refusal::Unsupported);
        }
        let item = thread
            .timeline
            .as_ref()
            .and_then(|timeline| timeline.item(item_id))
            .ok_or(Refusal::Gone)?;
        if !matches!(item.kind, ItemKind::UserMessage { .. }) {
            return Err(Refusal::Unsupported);
        }
        if thread
            .ops
            .rewind
            .as_ref()
            .is_some_and(|rewind| rewind.phase == RewindPhase::Rewinding)
        {
            return Err(Refusal::Busy);
        }
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        let thread_id = thread.id.clone();
        let serial = thread.ops.next_serial();
        let phase = if edits.preview_rewind_files {
            RewindPhase::Checking
        } else {
            RewindPhase::Ready(None)
        };
        thread.ops.rewind = Some(Rewind {
            item_id: item_id.to_owned(),
            phase,
            serial,
        });
        if edits.preview_rewind_files {
            self.send_rewind(thread_id, item_id, serial, true);
        }
        self.touch();
        Ok(())
    }

    /// Puts the files back to the checkpoint the rewind dialog shows.
    pub fn confirm_rewind(&mut self) -> Result<(), Refusal> {
        self.editable_thread()?;
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        let serial = thread.ops.next_serial();
        let rewind = thread.ops.rewind.as_mut().ok_or(Refusal::NotPending)?;
        let ready = matches!(&rewind.phase, RewindPhase::Ready(preview)
            if preview.as_ref().is_none_or(|preview| preview.can_rewind));
        if !ready {
            return Err(Refusal::Busy);
        }
        rewind.phase = RewindPhase::Rewinding;
        rewind.serial = serial;
        let item_id = rewind.item_id.clone();
        let thread_id = thread.id.clone();
        self.send_rewind(thread_id, &item_id, serial, false);
        self.touch();
        Ok(())
    }

    /// Closes the rewind dialog. A rewind already on its way still reports how it ended.
    pub fn close_rewind(&mut self) {
        if let Some(thread) = self.thread.as_mut()
            && thread.ops.rewind.take().is_some()
        {
            self.touch();
        }
    }

    fn send_rewind(&mut self, thread_id: String, item_id: &str, serial: u64, dry_run: bool) {
        let params = ThreadRewindFilesParams {
            thread_id: thread_id.clone(),
            user_message_id: item_id.to_owned(),
            dry_run,
            displays_skipped_links: Some(true),
        };
        let pending = Pending::Ops(OpsPending::Rewind {
            thread_id,
            serial,
            dry_run,
        });
        self.request(
            "threads.rewindFiles",
            &params,
            ReplyKind::RewindFiles,
            pending,
        );
    }

    fn on_rewound(
        &mut self,
        thread_id: &str,
        serial: u64,
        dry_run: bool,
        result: Result<Reply, Failure>,
    ) {
        let outcome = rewind_outcome(dry_run, result);
        let thread = self.thread.as_mut().filter(|thread| thread.id == thread_id);
        let shown = thread.and_then(|thread| {
            let rewind = thread.ops.rewind.as_mut()?;
            (rewind.serial == serial).then_some(&mut thread.ops.rewind)
        });
        let rewound = tr!("文件已恢复", "Files rewound");
        match (shown, outcome) {
            (Some(rewind), Rewound::Done) => {
                *rewind = None;
                self.notify(NoticeKind::Info, rewound);
            }
            (Some(Some(rewind)), Rewound::Phase(phase)) => rewind.phase = phase,
            // The dialog closed: only the outcome of a real rewind still matters.
            (_, Rewound::Done) if !dry_run => self.notify(NoticeKind::Info, rewound),
            (_, Rewound::Phase(RewindPhase::Skipped(count))) if !dry_run => {
                self.notify(NoticeKind::Info, skipped_text(count));
            }
            (_, Rewound::Phase(RewindPhase::Failed(reason))) if !dry_run => self.notify(
                NoticeKind::Error,
                trf!(
                    "没能恢复文件：{reason}",
                    "Could not rewind the files: {reason}"
                ),
            ),
            _ => {}
        }
    }

    // --- side questions -----------------------------------------------------------------------

    pub fn open_side(&mut self) {
        if let Some(thread) = self.thread.as_mut() {
            thread.ops.side.open = true;
            self.touch();
        }
    }

    pub fn close_side(&mut self) {
        if let Some(thread) = self.thread.as_mut() {
            thread.ops.side.open = false;
            self.touch();
        }
    }

    /// Asks a side question about the open conversation. It never enters the conversation and
    /// leaves a running turn alone.
    pub fn ask_side(&mut self, question: &str) -> Result<(), Refusal> {
        let question = question.trim();
        if question.is_empty() {
            return Err(Refusal::Empty);
        }
        self.ready()?;
        if !self.can_ask_side() {
            return Err(Refusal::Unsupported);
        }
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        let serial = thread.ops.next_serial();
        thread.ops.side.entries.push(SideEntry {
            question: question.to_owned(),
            answer: None,
            serial,
        });
        let thread_id = thread.id.clone();
        let params = ThreadSideQuestionParams {
            thread_id: thread_id.clone(),
            question: question.to_owned(),
        };
        let pending = Pending::Ops(OpsPending::Side { thread_id, serial });
        self.request(
            "threads.sideQuestion",
            &params,
            ReplyKind::SideAnswer,
            pending,
        );
        self.touch();
        Ok(())
    }

    /// Forgets the side questions on screen. Answers still on their way are dropped.
    pub fn clear_side(&mut self) {
        if let Some(thread) = self.thread.as_mut() {
            thread.ops.side.entries.clear();
            self.touch();
        }
    }

    fn on_side_answer(&mut self, thread_id: &str, serial: u64, result: Result<Reply, Failure>) {
        let Some(entry) = self
            .thread
            .as_mut()
            .filter(|thread| thread.id == thread_id)
            .and_then(|thread| {
                thread
                    .ops
                    .side
                    .entries
                    .iter_mut()
                    .find(|entry| entry.serial == serial)
            })
        else {
            return;
        };
        entry.answer = Some(match result {
            Ok(Reply::SideAnswer(result)) => Ok(result.answer),
            Ok(_) => Err(tr!("回答无法识别", "unexpected answer").to_owned()),
            Err(failure) => Err(failure.to_string()),
        });
    }

    // --- find ---------------------------------------------------------------------------------

    pub fn open_find(&mut self) {
        if let Some(thread) = self.thread.as_mut() {
            thread.ops.find.get_or_insert_with(Find::default);
            self.touch();
        }
    }

    pub fn close_find(&mut self) {
        if let Some(thread) = self.thread.as_mut() {
            thread.ops.find = None;
            thread.ops.jump = None;
            self.touch();
        }
    }

    /// Searches the open conversation, history not loaded yet included, for `query`.
    pub fn find_text(&mut self, query: &str) {
        let Some(find) = self
            .thread
            .as_mut()
            .and_then(|thread| thread.ops.find.as_mut())
        else {
            return;
        };
        if find.query == query {
            return;
        }
        find.query = query.to_owned();
        if query.trim().is_empty() {
            find.matches.clear();
            find.matched.clear();
            find.error = None;
        } else if !find.searching() {
            self.send_find();
        }
        self.touch();
    }

    fn send_find(&mut self) {
        let ready = self.ready();
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        let serial = thread.ops.next_serial();
        let Some(find) = thread.ops.find.as_mut() else {
            return;
        };
        if let Err(refusal) = ready {
            find.error = Some(refusal.to_string());
            return;
        }
        let query = find.query.trim().to_owned();
        find.sent = Some(serial);
        let params = ThreadFindParams {
            thread_id: thread.id.clone(),
            query: query.clone(),
        };
        let pending = Pending::Ops(OpsPending::Find {
            thread_id: thread.id.clone(),
            serial,
            query,
        });
        self.request("threads.find", &params, ReplyKind::Find, pending);
    }

    fn on_found(
        &mut self,
        thread_id: &str,
        serial: u64,
        query: String,
        result: Result<Reply, Failure>,
    ) {
        let Some(find) = self
            .thread
            .as_mut()
            .filter(|thread| thread.id == thread_id)
            .and_then(|thread| thread.ops.find.as_mut())
            .filter(|find| find.sent == Some(serial))
        else {
            return;
        };
        find.sent = None;
        match result {
            Ok(Reply::Find(result)) => {
                find.matches = result.matches;
                find.matched = query.clone();
                find.error = None;
            }
            Ok(_) => {}
            Err(failure) => find.error = Some(failure.to_string()),
        }
        let latest = find.query.trim();
        if !latest.is_empty() && latest != query {
            self.send_find();
        }
    }

    /// Brings an item into view: at once when it is loaded, otherwise after the older pages up
    /// to its `ordinal` arrived. [`Self::take_jump`] hands it to the list once it is there.
    pub fn jump_to(&mut self, item_id: &str, ordinal: u64) {
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        thread.ops.jump = Some(Jump {
            item_id: item_id.to_owned(),
            ordinal,
            asked_at: None,
        });
        self.advance_jump();
    }

    /// The item the list should show now, once.
    pub fn take_jump(&mut self) -> Option<String> {
        self.thread.as_mut()?.ops.jumped.take()
    }

    fn advance_jump(&mut self) {
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        let (Some(jump), Some(timeline)) = (thread.ops.jump.as_mut(), thread.timeline.as_ref())
        else {
            return;
        };
        if thread.loading || thread.loading_older {
            return;
        }
        if timeline.item(&jump.item_id).is_some() {
            thread.ops.jumped = thread.ops.jump.take().map(|jump| jump.item_id);
            self.touch();
            return;
        }
        let cursor = timeline.older_cursor();
        let older = timeline.has_more() && cursor.is_some_and(|cursor| jump.ordinal < cursor);
        if !older {
            thread.ops.jump = None;
            self.notify(
                NoticeKind::Info,
                tr!(
                    "这条消息已不在会话里。",
                    "This message is no longer in the conversation."
                ),
            );
            return;
        }
        if jump.asked_at == cursor {
            // The page asked for did not arrive; loading it already said why.
            thread.ops.jump = None;
            return;
        }
        jump.asked_at = cursor;
        self.load_older();
    }

    // --- queue --------------------------------------------------------------------------------

    /// Takes a waiting message out of the queue (`threads.editQueued`) and back into the
    /// composer, ahead of anything typed meanwhile. Sending waits until it is back. A message
    /// with an image that could not come back stays queued.
    pub fn edit_queued(&mut self, queue_id: &str) -> Result<(), Refusal> {
        self.ready()?;
        let thread = self.thread.as_ref().ok_or(Refusal::NoThread)?;
        thread.check_write()?;
        let message = thread
            .queue
            .iter()
            .find(|message| message.id == queue_id)
            .ok_or(Refusal::NotQueued)?;
        if thread.cancelling.contains(queue_id)
            || thread.steering.contains(queue_id)
            || thread.ops.editing.contains(queue_id)
            || thread.ops.rolling_back
        {
            return Err(Refusal::Busy);
        }
        let draft = self.drafts.get(&thread.id);
        if draft.is_some_and(super::Draft::is_locked) {
            return Err(Refusal::Busy);
        }
        let images = message
            .content
            .iter()
            .filter(|block| matches!(block, ContentBlock::Image { .. }))
            .count();
        let lost = message
            .content
            .iter()
            .any(|block| matches!(block, ContentBlock::Image { data: None, .. }));
        if lost || images + draft.map_or(0, |draft| draft.images.len()) > MAX_IMAGES {
            return Err(Refusal::ImageLost);
        }
        let params = ThreadQueueCancelParams {
            thread_id: thread.id.clone(),
            queue_id: queue_id.to_owned(),
        };
        let pending = Pending::Ops(OpsPending::EditQueued {
            thread_id: thread.id.clone(),
            queue_id: queue_id.to_owned(),
            content: message.content.clone(),
        });
        if let Some(thread) = self.thread.as_mut() {
            thread.ops.editing.insert(queue_id.to_owned());
        }
        self.request("threads.editQueued", &params, ReplyKind::Empty, pending);
        self.touch();
        Ok(())
    }

    fn on_queued_edit(
        &mut self,
        thread_id: &str,
        queue_id: &str,
        content: &[ContentBlock],
        result: Result<Reply, Failure>,
    ) {
        if let Some(thread) = self.thread.as_mut().filter(|thread| thread.id == thread_id) {
            thread.ops.editing.remove(queue_id);
        }
        let failure = match result {
            Ok(_) => {
                self.restore_draft(thread_id, content);
                return;
            }
            Err(failure) => failure,
        };
        let text = match failure.code() {
            _ if failure.is_uncertain() => {
                self.restore_draft(thread_id, content);
                self.notify(
                    NoticeKind::Info,
                    tr!(
                        "无法确认是否已移出队列。消息已放回输入框，发送前请先查看会话。",
                        "Could not confirm that it left the queue. The message is back in the composer; check the conversation before sending it."
                    ),
                );
                return;
            }
            Some(ErrorCode::NotFound) => Refusal::NotQueued.to_string(),
            Some(ErrorCode::Unauthorized) => tr!(
                "这条排队消息属于另一台设备，请在那台设备或电脑上处理。",
                "This queued message belongs to another device. Handle it there or on the host."
            )
            .to_owned(),
            _ => trf!(
                "没能退回编辑：{failure}",
                "Could not take the message back: {failure}"
            ),
        };
        self.notify(NoticeKind::Error, text);
    }

    // --- @ suggestions ------------------------------------------------------------------------

    /// The `@` word at the composer's caret changed: `query` without the `@`, or `None`. Loads the
    /// agent's own entries once per conversation and searches the project's files.
    pub fn mention_query(&mut self, query: Option<&str>) {
        let targets = self
            .open_capabilities()
            .is_some_and(|caps| caps.mention_targets);
        let ready = self.ready().is_ok();
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        let mentions = &mut thread.ops.mentions;
        if mentions.query.as_deref() == query {
            return;
        }
        mentions.query = query.map(str::to_owned);
        let place = thread
            .summary
            .as_ref()
            .and_then(|summary| Some((summary.agent_id.clone(), summary.cwd.clone()?)));
        let thread_id = thread.id.clone();
        let ask_targets = targets && !mentions.targets_asked;
        let ask_files = mentions.files_sent.is_none() && mentions.files_query.as_deref() != query;
        self.touch();
        let (Some(query), Some((agent_id, cwd)), true) = (query, place, ready) else {
            return;
        };
        if ask_targets {
            if let Some(thread) = self.thread.as_mut() {
                thread.ops.mentions.targets_asked = true;
            }
            let params = AgentMentionsParams {
                agent_id,
                cwd: cwd.clone(),
            };
            let pending = Pending::Ops(OpsPending::Targets {
                thread_id: thread_id.clone(),
            });
            self.request("agents.mentions", &params, ReplyKind::Mentions, pending);
        }
        if ask_files {
            self.send_files(thread_id, cwd, query.to_owned());
        }
    }

    fn send_files(&mut self, thread_id: String, cwd: String, query: String) {
        if let Some(thread) = self.thread.as_mut() {
            thread.ops.mentions.files_sent = Some(query.clone());
        }
        let params = FsFindParams {
            cwd,
            query: query.clone(),
            limit: Some(MENTION_FILES),
            files_only: None,
        };
        let pending = Pending::Ops(OpsPending::Files { thread_id, query });
        self.request("fs.find", &params, ReplyKind::FileMatches, pending);
    }

    fn on_targets(&mut self, thread_id: &str, result: Result<Reply, Failure>) {
        let Some(thread) = self.thread.as_mut().filter(|thread| thread.id == thread_id) else {
            return;
        };
        // Without the agent's entries the menu still offers files.
        thread.ops.mentions.targets = Some(match result {
            Ok(Reply::Mentions(result)) => result.targets,
            _ => Vec::new(),
        });
    }

    fn on_files(&mut self, thread_id: &str, query: String, result: Result<Reply, Failure>) {
        let Some(thread) = self.thread.as_mut().filter(|thread| thread.id == thread_id) else {
            return;
        };
        let mentions = &mut thread.ops.mentions;
        mentions.files_sent = None;
        if let Ok(Reply::FileMatches(result)) = result {
            mentions.files = result.paths;
            mentions.files_query = Some(query.clone());
        }
        let latest = mentions.query.clone().filter(|latest| *latest != query);
        let cwd = thread
            .summary
            .as_ref()
            .and_then(|summary| summary.cwd.clone());
        if let (Some(latest), Some(cwd), true) = (latest, cwd, self.ready().is_ok()) {
            self.send_files(thread_id.to_owned(), cwd, latest);
        }
    }

    /// What the `@` menu offers for the word at the caret: the agent's entries, then files.
    pub fn mention_suggestions(&self) -> Vec<Suggestion> {
        let Some(mentions) = self.thread.as_ref().map(|thread| &thread.ops.mentions) else {
            return Vec::new();
        };
        let Some(query) = mentions.query.as_deref() else {
            return Vec::new();
        };
        let lower = query.to_lowercase();
        let limit = if lower.is_empty() {
            FIRST_TARGETS
        } else {
            MATCHED_TARGETS
        };
        let targets = mentions.targets.as_deref().unwrap_or_default();
        let mut suggestions: Vec<Suggestion> = rank_targets(targets, &lower, limit)
            .into_iter()
            .map(|target| Suggestion {
                label: target.name.clone(),
                detail: target.description.clone().unwrap_or_default(),
                insert: format!("{} ", target.insert),
                path: None,
            })
            .collect();
        suggestions.extend(
            mentions
                .files
                .iter()
                .filter(|path| still_matches(path, query))
                .map(|path| Suggestion {
                    label: path.rsplit('/').next().unwrap_or(path).to_owned(),
                    detail: path.clone(),
                    insert: format!("@{path} "),
                    path: Some(path.clone()),
                }),
        );
        suggestions
    }

    // --- sub-conversations --------------------------------------------------------------------

    /// Lists the conversations the open one started.
    pub fn show_children(&mut self) {
        let ready = self.ready();
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        let serial = thread.ops.next_serial();
        let threads = thread
            .ops
            .children
            .take()
            .map(|children| children.threads)
            .unwrap_or_default();
        thread.ops.children = Some(Children {
            loading: ready.is_ok(),
            threads,
            error: ready.err().map(|refusal| refusal.to_string()),
            serial,
        });
        let thread_id = thread.id.clone();
        self.touch();
        if ready.is_err() {
            return;
        }
        let params = ThreadsListParams {
            parent_id: Some(thread_id.clone()),
            limit: Some(LIST_PAGE),
            ..Default::default()
        };
        let pending = Pending::Ops(OpsPending::Children { thread_id, serial });
        self.request("threads.list", &params, ReplyKind::ThreadsList, pending);
    }

    fn on_children(&mut self, thread_id: &str, serial: u64, result: Result<Reply, Failure>) {
        let Some(children) = self
            .thread
            .as_mut()
            .filter(|thread| thread.id == thread_id)
            .and_then(|thread| thread.ops.children.as_mut())
            .filter(|children| children.serial == serial)
        else {
            return;
        };
        children.loading = false;
        match result {
            Ok(Reply::ThreadsList(page)) => {
                children.threads = page.threads;
                children.error = None;
            }
            Ok(_) => {}
            Err(failure) => children.error = Some(failure.to_string()),
        }
    }

    // --- failures -----------------------------------------------------------------------------

    /// Tells the host the user has seen the failed turn of the open conversation: once per
    /// failure, while the screen is visible and the conversation is loaded.
    fn acknowledge_seen_failure(&mut self) {
        if !self.visible || self.ready().is_err() {
            return;
        }
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        if thread.timeline.is_none() || thread.loading {
            return;
        }
        let Some(failure_id) = thread
            .summary
            .as_ref()
            .filter(|summary| summary.status == ThreadStatus::Error)
            .and_then(|summary| summary.unseen_failure_id.clone())
        else {
            return;
        };
        if thread.ops.acknowledged.as_ref() == Some(&failure_id) {
            return;
        }
        thread.ops.acknowledged = Some(failure_id.clone());
        let params = ThreadAcknowledgeFailureParams {
            thread_id: thread.id.clone(),
            failure_id: failure_id.clone(),
        };
        let pending = Pending::Ops(OpsPending::Acknowledge {
            thread_id: thread.id.clone(),
            failure_id,
        });
        self.request(
            "threads.acknowledgeFailure",
            &params,
            ReplyKind::Thread,
            pending,
        );
    }

    fn on_acknowledged(
        &mut self,
        thread_id: &str,
        failure_id: &str,
        result: Result<Reply, Failure>,
    ) {
        let Some(thread) = self.thread.as_mut().filter(|thread| thread.id == thread_id) else {
            return;
        };
        match result {
            Ok(Reply::Thread(result)) => {
                // Only an answer about the failure still shown may replace the summary.
                let current = thread
                    .summary
                    .as_ref()
                    .and_then(|summary| summary.unseen_failure_id.as_deref());
                if current == Some(failure_id) {
                    self.merge_summaries(vec![result.thread]);
                }
            }
            // Never reached the host: tell it again once connected.
            Err(Failure::Disconnected | Failure::NotSent) => thread.ops.acknowledged = None,
            _ => {}
        }
    }

    // --- wiring -------------------------------------------------------------------------------

    /// Runs after every event from the connection: continues a jump to an older match and
    /// acknowledges a failure the user now sees.
    pub(super) fn after_net(&mut self) {
        self.advance_jump();
        self.acknowledge_seen_failure();
    }

    pub(super) fn on_ops_reply(&mut self, pending: OpsPending, result: Result<Reply, Failure>) {
        match pending {
            OpsPending::Fork { thread_id } => self.on_forked(&thread_id, result),
            OpsPending::Edit { thread_id, content } => {
                self.on_edited(&thread_id, &content, result);
            }
            OpsPending::Rewind {
                thread_id,
                serial,
                dry_run,
            } => self.on_rewound(&thread_id, serial, dry_run, result),
            OpsPending::Side { thread_id, serial } => {
                self.on_side_answer(&thread_id, serial, result);
            }
            OpsPending::Find {
                thread_id,
                serial,
                query,
            } => self.on_found(&thread_id, serial, query, result),
            OpsPending::EditQueued {
                thread_id,
                queue_id,
                content,
            } => self.on_queued_edit(&thread_id, &queue_id, &content, result),
            OpsPending::Targets { thread_id } => self.on_targets(&thread_id, result),
            OpsPending::Files { thread_id, query } => self.on_files(&thread_id, query, result),
            OpsPending::Children { thread_id, serial } => {
                self.on_children(&thread_id, serial, result);
            }
            OpsPending::Acknowledge {
                thread_id,
                failure_id,
            } => self.on_acknowledged(&thread_id, &failure_id, result),
        }
    }
}

#[cfg(test)]
#[path = "thread_ops_tests.rs"]
mod tests;
