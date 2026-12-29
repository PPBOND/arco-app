//! Operations on the open conversation besides sending and answering: forking it, editing it
//! from an earlier message (`threads.rollback`), putting files back (`threads.rewindFiles`), side
//! questions, finding text, taking a queued message back into the composer, `@` suggestions, its
//! sub-conversations, and telling the host that the user saw a failed turn.
//!
//! Each answer is matched to the opening of the conversation it was sent from and to the
//! operation's own serial, not to the snapshot generation: the host has already acted on the
//! request, so its outcome still applies after the conversation reloaded, but a conversation
//! opened again never shows what an earlier opening asked for. A queued message taken back and a
//! message edited from go back into the conversation's draft, ahead of what the user typed
//! meanwhile, so their text is never lost; until they are back, and until a file rewind settled,
//! the draft cannot be sent. Opening the conversation again keeps waiting for them. Images that a
//! page left out are read before the edit leaves, since the host drops them with the message.
//!
//! This is a child module of [`crate::session`], so it reads the session's own state directly.

use std::collections::HashSet;

use arco_proto::{
    AgentCapabilities, ContentBlock, Item, ItemKind, MentionTarget, ThreadStatus, ThreadSummary,
    rpc::{
        AgentMentionsParams, ErrorCode, FsFindParams, RewindFilesResult, SideChatId,
        SideChatOptions, SideChatParams, ThreadAcknowledgeFailureParams, ThreadFindMatch,
        ThreadFindParams, ThreadForkParams, ThreadIdParams, ThreadImageParams,
        ThreadQueueCancelParams, ThreadRewindFilesParams, ThreadRollbackParams, ThreadsListParams,
    },
};

use super::{
    Draft, DraftImage, LIST_PAGE, MAX_IMAGES, NoticeKind, Pending, Refusal, Returning, Session,
};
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

/// What the open conversation's operations show and wait for. It belongs to one opening of a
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
    /// Queued messages already back in the composer that the queue still lists until its next
    /// update. Nothing else may act on them meanwhile.
    pub(super) returned: HashSet<String>,
    /// An edit from an earlier message is on its way.
    pub rolling_back: bool,
    /// The images that edit still reads. Nothing has changed on the host yet.
    fetching: Option<Fetching>,
    /// A fork is on its way.
    pub forking: bool,
    /// The real file rewind on its way, kept apart from its dialog: closing the dialog does not
    /// stop it on the host.
    rewinding: Option<Rewind>,
    forked: Option<ThreadSummary>,
    jump: Option<Jump>,
    jumped: Option<String>,
    /// The failure this phone told the host the user saw.
    acknowledged: Option<String>,
    /// The session generation the conversation opened with. A snapshot reload keeps it; opening
    /// the conversation again gets a new one, so answers to an earlier opening are told apart.
    opened: u64,
    serial: u64,
}

impl ThreadOps {
    pub(super) fn new(opened: u64) -> Self {
        Self {
            opened,
            ..Self::default()
        }
    }

    /// Content is on its way back into the draft, or the files are being put back, so the draft
    /// must not be sent before that settles.
    pub fn restoring(&self) -> bool {
        self.rolling_back || !self.editing.is_empty() || self.rewinding.is_some()
    }

    fn next_serial(&mut self) -> u64 {
        self.serial += 1;
        self.serial
    }
}

/// An edit whose message has images that the page left out.
#[derive(Debug, Clone)]
struct Fetching {
    edit: EditFrom,
    serial: u64,
    waiting: usize,
    /// Those that arrived, with their places in the message.
    images: Vec<(usize, ContentBlock)>,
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
    /// The query the matches belong to. Matches and errors only ever answer the query in the
    /// field: a changed query drops them, and an answer to an earlier one is not shown.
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

    /// The matches to list and to jump to: those of the query in the field now, none while they
    /// answer another one.
    pub fn shown(&self) -> &[ThreadFindMatch] {
        if self.matched == self.query.trim() {
            &self.matches
        } else {
            &[]
        }
    }
}

/// Side questions (`threads.sideChat`): answered from the conversation's context, never added to
/// it, and asked without interrupting a running turn. Each may refer to the ones before it.
#[derive(Debug, Clone, Default)]
pub struct Side {
    /// The side question panel is open.
    pub open: bool,
    /// Oldest first.
    pub entries: Vec<SideEntry>,
    /// The question being typed. It belongs to this conversation on this host, and it leaves the
    /// field only once the question is on its way.
    pub input: String,
    /// The side chat on the computer that remembers the questions so far, by the ID this phone
    /// gave it. It ends with the connection; the next question then starts another.
    chat: Option<u64>,
}

impl Side {
    /// The agent still answers the last question. It takes one at a time.
    pub fn is_answering(&self) -> bool {
        self.entries
            .last()
            .is_some_and(|entry| entry.answer.is_none())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SideEntry {
    pub question: String,
    /// `None` while the agent answers; the answer, or why there is none.
    pub answer: Option<Result<String, String>>,
    /// It started a side chat, which knows nothing of the entries before it.
    pub starts: bool,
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

/// The conversations the open one started (`threads.list` with `parentId`), a page at a time.
#[derive(Debug, Clone, Default)]
pub struct Children {
    pub loading: bool,
    /// Newest first.
    pub threads: Vec<ThreadSummary>,
    pub error: Option<String>,
    /// Where the next page starts, while the host has more.
    pub next_cursor: Option<String>,
    serial: u64,
}

/// An edit from a user message as the user was asked to confirm it: the conversation, the
/// message, and the newest user message on screen when the question was asked. The host refuses
/// the edit if a newer message arrived since (`lastSeenUserMessageId`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditFrom {
    pub thread_id: String,
    pub item_id: String,
    pub last_seen: String,
    /// Pictures of the message the host only links to: they cannot come back into the draft.
    pub linked_images: usize,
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

/// What an operation waits for. Its answer is matched by the opening of the conversation it was
/// sent from (`opened`, see [`ThreadOps`]) and, where several can be on their way, by serial.
/// Generations are unique within the session, so `opened` also names the conversation.
#[derive(Debug, Clone)]
pub(super) enum OpsPending {
    Fork {
        opened: u64,
    },
    /// The image at `place` in the message an edit starts from.
    EditImage {
        opened: u64,
        serial: u64,
        place: usize,
    },
    /// The message comes back as the draft's [`Returning`] with `token`.
    Edit {
        thread_id: String,
        opened: u64,
        token: String,
    },
    Rewind {
        thread_id: String,
        opened: u64,
        serial: u64,
        item_id: String,
        dry_run: bool,
    },
    Side {
        opened: u64,
        serial: u64,
    },
    Find {
        opened: u64,
        serial: u64,
        query: String,
    },
    /// Like [`Self::Edit`].
    EditQueued {
        thread_id: String,
        opened: u64,
        queue_id: String,
        token: String,
    },
    Targets {
        opened: u64,
    },
    Files {
        opened: u64,
        query: String,
    },
    Children {
        opened: u64,
        serial: u64,
        /// A later page, added to the ones listed.
        more: bool,
    },
    Acknowledge {
        thread_id: String,
        opened: u64,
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

/// The user wrote it. Arco tells a conversation of its child sessions in such messages too, and the
/// agent that started a child session writes to it in them.
pub fn is_own(item: &Item) -> bool {
    matches!(item.kind, ItemKind::UserMessage { from: None, .. })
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

/// The images of sent content that can come back into a draft: those carried inline.
fn inline_images(content: &[ContentBlock]) -> usize {
    content
        .iter()
        .filter(|block| matches!(block, ContentBlock::Image { data: Some(_), .. }))
        .count()
}

/// The places of the images that the page left out.
fn left_out_images(content: &[ContentBlock]) -> Vec<usize> {
    let left_out = |block: &ContentBlock| matches!(block, ContentBlock::Image { data: Some(data), .. } if data.is_empty());
    (0..content.len())
        .filter(|place| left_out(&content[*place]))
        .collect()
}

/// `content` as a message on its way back into a draft, under a new token: its text, its
/// files, its inline pictures under IDs for their files, and how many pictures the host only
/// links to.
fn returning(content: &[ContentBlock]) -> Returning {
    let mut texts = Vec::new();
    let mut files: Vec<String> = Vec::new();
    let mut images = Vec::new();
    let mut lost = 0;
    for block in content {
        match block {
            ContentBlock::Text { text } => texts.push(text.as_str()),
            ContentBlock::File { path, .. } => {
                if !files.contains(path) {
                    files.push(path.clone());
                }
            }
            ContentBlock::Image {
                mime_type,
                data: Some(data),
                ..
            } if !data.is_empty() => images.push(DraftImage {
                mime_type: mime_type.clone(),
                id: random::hex(16),
                data: data.as_str().into(),
            }),
            ContentBlock::Image { .. } => lost += 1,
        }
    }
    Returning {
        token: random::hex(16),
        text: texts.join("\n"),
        files,
        images,
        lost,
    }
}

/// Puts a message back into `draft`, ahead of what the user typed meanwhile. Returns how many
/// of its pictures could not come back: those the host only links to, and any past the draft's
/// room.
fn put_back(draft: &mut Draft, returning: Returning) -> usize {
    let Returning {
        text,
        files,
        mut images,
        lost,
        ..
    } = returning;
    for path in files {
        if !draft.files.contains(&path) {
            draft.files.push(path);
        }
    }
    let room = MAX_IMAGES.saturating_sub(draft.images.len());
    let dropped = images.len().saturating_sub(room);
    images.truncate(room);
    draft.text = [text.as_str(), draft.text.as_str()]
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\n");
    draft.images.splice(0..0, images);
    lost + dropped
}

/// Puts the message sent last from `draft` back into it, ahead of what the user wrote since. The
/// caller has seen to the room for its pictures.
pub(super) fn put_back_sent(draft: &mut Draft) {
    let Some(sent) = draft.attempt.take() else {
        return;
    };
    let mut inserted = sent.inserted;
    inserted.retain(|path| !draft.files.contains(path));
    put_back(
        draft,
        Returning {
            token: String::new(),
            text: sent.text,
            files: sent.files,
            images: sent.images,
            lost: 0,
        },
    );
    draft.inserted.extend(inserted);
}

/// How a rewind answer ends.
enum Rewound {
    Phase(RewindPhase),
    Done,
    /// Whether the files changed is not known; the user checks on the computer.
    Unknown(String),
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
        // Only an answer for the phase that was asked settles it: a check never reports a
        // rewind, and a rewind never reports a check.
        Ok(Reply::RewindFiles(result)) if result.dry_run != dry_run => Rewound::Unknown(
            tr!(
                "电脑的回答与请求不符，无法确认文件是否改变，请在电脑上查看。",
                "The host's answer does not match the request, so it is unclear whether the files changed. Check on the computer."
            )
            .to_owned(),
        ),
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
        Err(failure) if !dry_run && failure.is_uncertain() => Rewound::Unknown(
            tr!(
                "连接断开了，无法确认文件是否已恢复，请在电脑上查看。",
                "The connection dropped; check on the computer whether the files were restored."
            )
            .to_owned(),
        ),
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
            edit: is_own(item)
                && caps.history_edit.rollback_conversation
                && opens_turn(timeline, item_id),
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

    /// The operations of the conversation on screen, while it is still the opening `opened`.
    fn ops_for(&mut self, opened: u64) -> Option<&mut ThreadOps> {
        self.thread
            .as_mut()
            .map(|thread| &mut thread.ops)
            .filter(|ops| ops.opened == opened)
    }

    /// Hands the edits and the file rewind an earlier opening of the open conversation sent to
    /// this opening: they change the conversation, so sending waits for them here too, and their
    /// answers settle here. Everything else an earlier opening asked for stays behind with it.
    pub(super) fn adopt_ops(&mut self) {
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        let ops = &mut thread.ops;
        for pending in self.pending.values_mut() {
            match pending {
                Pending::Ops(OpsPending::Edit {
                    thread_id, opened, ..
                }) if *thread_id == thread.id => {
                    *opened = ops.opened;
                    ops.rolling_back = true;
                }
                Pending::Ops(OpsPending::EditQueued {
                    thread_id,
                    opened,
                    queue_id,
                    ..
                }) if *thread_id == thread.id => {
                    *opened = ops.opened;
                    ops.editing.insert(queue_id.clone());
                }
                Pending::Ops(OpsPending::Rewind {
                    thread_id,
                    opened,
                    serial,
                    item_id,
                    dry_run: false,
                }) if *thread_id == thread.id => {
                    *opened = ops.opened;
                    // Later serials of this opening stay above the one carried over.
                    ops.serial = ops.serial.max(*serial);
                    ops.rewinding = Some(Rewind {
                        item_id: item_id.clone(),
                        phase: RewindPhase::Rewinding,
                        serial: *serial,
                    });
                }
                _ => {}
            }
        }
    }

    /// Settles what the host may already have done for this phone before the app drops the
    /// session, as a dropped connection would: an edit's or a queued message's content goes back
    /// into its draft and a real file rewind is reported unknown, each telling the user to check.
    /// Nothing is sent again.
    pub fn settle_unanswered(&mut self) {
        let mut ids: Vec<u64> = self
            .pending
            .iter()
            .filter(|(_, pending)| {
                matches!(
                    pending,
                    Pending::Ops(
                        OpsPending::Edit { .. }
                            | OpsPending::EditQueued { .. }
                            | OpsPending::Rewind { dry_run: false, .. }
                    )
                )
            })
            .map(|(id, _)| *id)
            .collect();
        ids.sort_unstable();
        for id in ids {
            self.on_reply(id, Err(Failure::Disconnected));
        }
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
        let params = ThreadForkParams {
            thread_id: thread.id.clone(),
            turn_id: turn_id.map(str::to_owned),
        };
        let opened = thread.ops.opened;
        if let Some(thread) = self.thread.as_mut() {
            thread.ops.forking = true;
        }
        let pending = Pending::Ops(OpsPending::Fork { opened });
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

    /// Only the opening that asked moves to the fork. Anywhere else, the same conversation
    /// opened again included, the fork is announced and its subscription released.
    fn on_forked(&mut self, opened: u64, result: Result<Reply, Failure>) {
        if let Some(ops) = self.ops_for(opened) {
            ops.forking = false;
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
        match self.ops_for(opened) {
            Some(ops) => ops.forked = Some(summary),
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

    /// The open conversation and its user message `item_id`, when the conversation can be edited
    /// from that message now: the message opened its turn, and nothing else is on its way back
    /// into the draft or sending from it.
    fn edit_start(&self, item_id: &str) -> Result<(&super::OpenThread, &Item), Refusal> {
        self.drafts_ready()?;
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
        let opens = is_own(item)
            && item.turn_id.is_some()
            && opens_turn(timeline, item_id);
        if !opens {
            return Err(Refusal::Unsupported);
        }
        let draft = self.drafts.get(&thread.id);
        draft.map_or(Ok(()), Draft::settled)?;
        // The message's pictures come back into the draft. Refuse before the host takes the
        // message out of the conversation when the draft has no room for all of them.
        if let ItemKind::UserMessage { content, .. } = &item.kind {
            let room = MAX_IMAGES
                .saturating_sub(draft.map_or(0, |draft| draft.images.len()))
                .saturating_sub(self.returning_images(&thread.id));
            if inline_images(content) > room {
                return Err(Refusal::NoImageRoom);
            }
        }
        Ok((thread, item))
    }

    /// What the confirmation of an edit from `item_id` shows, with the newest user message on
    /// screen now. [`Self::edit_from`] sends that message's ID, so the host refuses the edit if
    /// a newer message arrives before the user confirms.
    pub fn ask_edit(&self, item_id: &str) -> Result<EditFrom, Refusal> {
        let (thread, item) = self.edit_start(item_id)?;
        let latest = thread
            .timeline
            .as_ref()
            .and_then(latest_user_message)
            .ok_or(Refusal::Gone)?;
        let linked_images = match &item.kind {
            ItemKind::UserMessage { content, .. } => content
                .iter()
                .filter(|block| matches!(block, ContentBlock::Image { data: None, .. }))
                .count(),
            _ => 0,
        };
        Ok(EditFrom {
            thread_id: thread.id.clone(),
            item_id: item_id.to_owned(),
            last_seen: latest.id.clone(),
            linked_images,
        })
    }

    /// Takes the confirmed user message and everything after it out of the conversation
    /// (`threads.rollback`) and puts the message back into the composer. The host refuses if a
    /// newer message than the one the confirmation saw arrived: `lastSeenUserMessageId` names
    /// it. Files on disk stay as they are.
    pub fn edit_from(&mut self, edit: &EditFrom) -> Result<(), Refusal> {
        let (thread, item) = self.edit_start(&edit.item_id)?;
        if thread.id != edit.thread_id {
            return Err(Refusal::Gone);
        }
        let left_out = match &item.kind {
            ItemKind::UserMessage { content, .. } => left_out_images(content),
            _ => Vec::new(),
        };
        if left_out.is_empty() {
            return self.roll_back(edit, Vec::new());
        }
        let (thread_id, ordinal, opened) = (thread.id.clone(), item.ordinal, thread.ops.opened);
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        let serial = thread.ops.next_serial();
        thread.ops.rolling_back = true;
        thread.ops.fetching = Some(Fetching {
            edit: edit.clone(),
            serial,
            waiting: left_out.len(),
            images: Vec::new(),
        });
        for place in left_out {
            let params = ThreadImageParams {
                thread_id: thread_id.clone(),
                ordinal,
                index: place as u32,
                edge: None,
            };
            let pending = Pending::Ops(OpsPending::EditImage {
                opened,
                serial,
                place,
            });
            self.request("threads.readImage", &params, ReplyKind::Image, pending);
        }
        self.touch();
        Ok(())
    }

    /// Goes on with the edit once every image is here. Without one of them the conversation stays
    /// as it is.
    fn on_edit_image(
        &mut self,
        opened: u64,
        serial: u64,
        place: usize,
        result: Result<Reply, Failure>,
    ) {
        let Some(ops) = self.ops_for(opened) else {
            return;
        };
        let Some(fetching) = ops
            .fetching
            .as_mut()
            .filter(|fetching| fetching.serial == serial)
        else {
            return;
        };
        let read = match result {
            Ok(Reply::Image(content)) => super::pictures::image(*content),
            _ => None,
        };
        let Some((mime_type, data, _)) = read else {
            ops.fetching = None;
            ops.rolling_back = false;
            self.notify(
                NoticeKind::Error,
                tr!(
                    "没能读取这条消息的图片，会话没有改动。请重试。",
                    "The images of this message could not be read, so nothing was changed. Try again."
                ),
            );
            return;
        };
        fetching.images.push((
            place,
            ContentBlock::Image {
                mime_type,
                data: Some(data),
                uri: None,
            },
        ));
        fetching.waiting -= 1;
        if fetching.waiting > 0 {
            return;
        }
        ops.rolling_back = false;
        if let Some(Fetching { edit, images, .. }) = ops.fetching.take()
            && let Err(refusal) = self.roll_back(&edit, images)
        {
            self.notify(NoticeKind::Error, refusal.to_string());
        }
    }

    /// Sends an edit. `images` take their places in the message, whose page left them out.
    fn roll_back(
        &mut self,
        edit: &EditFrom,
        images: Vec<(usize, ContentBlock)>,
    ) -> Result<(), Refusal> {
        let (thread, item) = self.edit_start(&edit.item_id)?;
        let (ItemKind::UserMessage { content, .. }, Some(turn_id)) = (&item.kind, &item.turn_id)
        else {
            return Err(Refusal::Unsupported);
        };
        let params = ThreadRollbackParams {
            thread_id: thread.id.clone(),
            before_turn_id: turn_id.clone(),
            last_seen_user_message_id: edit.last_seen.clone(),
            force: None,
        };
        let left_out = left_out_images(content);
        if left_out.len() != images.len()
            || images.iter().any(|(place, _)| !left_out.contains(place))
        {
            return Err(Refusal::Gone);
        }
        let mut content = content.clone();
        for (place, image) in images {
            content[place] = image;
        }
        let back = returning(&content);
        let thread_id = thread.id.clone();
        let opened = thread.ops.opened;
        let token = self.take_back(&thread_id, back);
        let pending = Pending::Ops(OpsPending::Edit {
            thread_id,
            opened,
            token,
        });
        if let Some(thread) = self.thread.as_mut() {
            thread.ops.rolling_back = true;
        }
        self.request("threads.rollback", &params, ReplyKind::Empty, pending);
        self.touch();
        Ok(())
    }

    /// Saves a message on its way back into the draft `key` and returns its token. The request
    /// that takes it out of the conversation leaves only once the drafts holding it are on
    /// storage (see [`Self::has_new_takebacks`]).
    fn take_back(&mut self, key: &str, back: Returning) -> String {
        let token = back.token.clone();
        self.drafts
            .entry(key.to_owned())
            .or_default()
            .returning
            .push(back);
        self.drafts_changed();
        token
    }

    /// Brings the message `token` back into the draft `key`, ahead of what the user typed
    /// meanwhile. A message comes back once: with its answer, or after a restart. Returns how
    /// many of its pictures could not come back, for the caller's notice.
    fn bring_back(&mut self, key: &str, token: &str) -> usize {
        let Some(draft) = self.drafts.get_mut(key) else {
            return 0;
        };
        let Some(index) = draft.returning.iter().position(|back| back.token == token) else {
            return 0;
        };
        let back = draft.returning.remove(index);
        let lost = put_back(draft, back);
        self.drafts_changed();
        lost
    }

    /// Forgets the message `token` on its way back into the draft `key`: it stays in the
    /// conversation.
    fn keep_out(&mut self, key: &str, token: &str) {
        if let Some(draft) = self.drafts.get_mut(key)
            && let Some(index) = draft.returning.iter().position(|back| back.token == token)
        {
            draft.returning.remove(index);
            self.drafts_changed();
        }
    }

    fn notify_lost_images(&mut self) {
        self.notify(
            NoticeKind::Info,
            tr!(
                "有图片没能放回输入框，请重新添加。",
                "Some images could not be put back. Add them again."
            ),
        );
    }

    /// Tells the user to check the conversation before sending a message that came back without
    /// a sure answer, in one notice with the pictures that could not come back, so neither
    /// hides the other.
    fn notify_check(&mut self, text: &str, lost: usize) {
        let text = if lost > 0 {
            format!(
                "{text}{}",
                tr!(
                    "有图片没能放回，请重新添加。",
                    " Some images could not be put back; add them again."
                )
            )
        } else {
            text.to_owned()
        };
        self.notify(NoticeKind::Info, text);
    }

    /// A request that would take a message out of the conversation waits in the outbox. The
    /// drafts holding the message must reach storage before it is sent.
    pub fn has_new_takebacks(&self) -> bool {
        self.outbox.iter().any(|outgoing| {
            matches!(
                self.pending.get(&outgoing.id),
                Some(Pending::Ops(
                    OpsPending::Edit { .. } | OpsPending::EditQueued { .. }
                ))
            )
        })
    }

    /// Takes back the requests still in the outbox that would take a message out of the
    /// conversation, and forgets their messages on the way back. The app calls it when the
    /// drafts holding those messages could not be saved: if the answer and the app were both
    /// lost then, nothing on the phone would hold the message, so it stays in the conversation.
    pub fn withdraw_new_takebacks(&mut self, reason: &str) -> usize {
        let mut withdrawn = Vec::new();
        self.outbox.retain(|outgoing| {
            let takes_back = matches!(
                self.pending.get(&outgoing.id),
                Some(Pending::Ops(
                    OpsPending::Edit { .. } | OpsPending::EditQueued { .. }
                ))
            );
            if takes_back {
                withdrawn.push(outgoing.id);
            }
            !takes_back
        });
        for id in &withdrawn {
            match self.pending.remove(id) {
                Some(Pending::Ops(OpsPending::Edit {
                    thread_id,
                    opened,
                    token,
                })) => {
                    if let Some(ops) = self.ops_for(opened) {
                        ops.rolling_back = false;
                    }
                    self.keep_out(&thread_id, &token);
                }
                Some(Pending::Ops(OpsPending::EditQueued {
                    thread_id,
                    opened,
                    queue_id,
                    token,
                })) => {
                    if let Some(ops) = self.ops_for(opened) {
                        ops.editing.remove(&queue_id);
                    }
                    self.keep_out(&thread_id, &token);
                }
                _ => {}
            }
        }
        if !withdrawn.is_empty() {
            self.touch();
            self.notify(
                NoticeKind::Error,
                trf!(
                    "没有取回消息：{reason}",
                    "The message was not taken back: {reason}"
                ),
            );
        }
        withdrawn.len()
    }

    /// Puts back the messages that imported drafts saved on their way back: no answer came
    /// before the app stopped, so the host may have taken them out of the conversation. They
    /// go back into their drafts with a note to check, and nothing is sent again.
    pub(super) fn return_unanswered(&mut self, drafts: &mut std::collections::BTreeMap<String, Draft>) {
        let mut returned = 0;
        let mut lost = 0;
        for draft in drafts.values_mut() {
            for back in std::mem::take(&mut draft.returning) {
                lost += put_back(draft, back);
                returned += 1;
            }
        }
        if returned == 0 {
            return;
        }
        self.notify_check(
            tr!(
                "上次编辑或取回的消息没等到电脑的答复，已放回输入框。发送前请先查看会话。",
                "A message edited or taken back last time got no answer from the host. It is back in the composer; check the conversation before sending it."
            ),
            lost,
        );
    }

    /// Settles an edit in the draft of the conversation it was sent from, wherever the user is
    /// now; only the opening that waits for it unlocks and reloads.
    fn on_edited(
        &mut self,
        thread_id: &str,
        opened: u64,
        token: &str,
        result: Result<Reply, Failure>,
    ) {
        let open = match self.ops_for(opened) {
            Some(ops) => {
                ops.rolling_back = false;
                true
            }
            None => false,
        };
        match result {
            Ok(_) => {
                if self.bring_back(thread_id, token) > 0 {
                    self.notify_lost_images();
                }
                // The host announces the change with `app.resync` too; reload either way.
                if open {
                    self.reopen_thread();
                }
            }
            Err(failure) if failure.is_uncertain() => {
                let lost = self.bring_back(thread_id, token);
                self.notify_check(
                    tr!(
                        "编辑时连接断开了。消息已放回输入框，发送前请先查看会话。",
                        "The connection dropped while editing. The message is back in the composer; check the conversation before sending it."
                    ),
                    lost,
                );
            }
            Err(failure) => {
                self.keep_out(thread_id, token);
                self.notify(
                    NoticeKind::Error,
                    trf!(
                        "没能从这里编辑：{failure}",
                        "Could not edit from here: {failure}"
                    ),
                );
            }
        }
    }

    // --- rewind files -------------------------------------------------------------------------

    /// Opens the file rewind to the user message `item_id`. An agent that can check first
    /// reports which files would change; [`Self::confirm_rewind`] then puts them back. While a
    /// real rewind is still on its way, its dialog shows again instead and nothing is sent.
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
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        if let Some(rewinding) = thread.ops.rewinding.clone() {
            thread.ops.rewind = Some(rewinding);
            self.touch();
            return Ok(());
        }
        let thread_id = thread.id.clone();
        let opened = thread.ops.opened;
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
            self.send_rewind(thread_id, opened, item_id, serial, true);
        }
        self.touch();
        Ok(())
    }

    /// Puts the files back to the checkpoint the rewind dialog shows. Until the host answers,
    /// nothing is sent from the composer, whether or not the dialog stays open.
    pub fn confirm_rewind(&mut self) -> Result<(), Refusal> {
        self.editable_thread()?;
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        if thread.ops.restoring() {
            return Err(Refusal::Busy);
        }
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
        thread.ops.rewinding = Some(rewind.clone());
        let thread_id = thread.id.clone();
        let opened = thread.ops.opened;
        self.send_rewind(thread_id, opened, &item_id, serial, false);
        self.touch();
        Ok(())
    }

    /// Closes the rewind dialog. A rewind already on its way goes on on the host and still
    /// reports how it ended.
    pub fn close_rewind(&mut self) {
        if let Some(thread) = self.thread.as_mut()
            && thread.ops.rewind.take().is_some()
        {
            self.touch();
        }
    }

    fn send_rewind(
        &mut self,
        thread_id: String,
        opened: u64,
        item_id: &str,
        serial: u64,
        dry_run: bool,
    ) {
        let params = ThreadRewindFilesParams {
            thread_id: thread_id.clone(),
            user_message_id: item_id.to_owned(),
            dry_run,
            displays_skipped_links: Some(true),
        };
        let pending = Pending::Ops(OpsPending::Rewind {
            thread_id,
            opened,
            serial,
            item_id: item_id.to_owned(),
            dry_run,
        });
        self.request(
            "threads.rewindFiles",
            &params,
            ReplyKind::RewindFiles,
            pending,
        );
    }

    /// Settles a rewind answer. A real rewind releases the composer however it ended; the dialog
    /// shows the answer only when it is still open on the same message and phase.
    fn on_rewound(
        &mut self,
        opened: u64,
        serial: u64,
        item_id: &str,
        dry_run: bool,
        result: Result<Reply, Failure>,
    ) {
        let outcome = rewind_outcome(dry_run, result);
        let shown = self.ops_for(opened).and_then(|ops| {
            if !dry_run
                && ops
                    .rewinding
                    .as_ref()
                    .is_some_and(|rewinding| rewinding.serial == serial)
            {
                ops.rewinding = None;
            }
            let asked = if dry_run {
                RewindPhase::Checking
            } else {
                RewindPhase::Rewinding
            };
            let rewind = ops.rewind.as_ref()?;
            let same =
                rewind.serial == serial && rewind.item_id == item_id && rewind.phase == asked;
            same.then_some(&mut ops.rewind)
        });
        let rewound = tr!("文件已恢复", "Files rewound");
        match (shown, outcome) {
            (Some(rewind), Rewound::Done) => {
                *rewind = None;
                self.notify(NoticeKind::Info, rewound);
            }
            (Some(Some(rewind)), Rewound::Phase(phase)) => rewind.phase = phase,
            (Some(Some(rewind)), Rewound::Unknown(text)) => {
                rewind.phase = RewindPhase::Failed(text);
            }
            // The dialog closed: only the outcome of a real rewind still matters, and an answer
            // that may have changed files is always reported.
            (_, Rewound::Unknown(text)) => self.notify(NoticeKind::Error, text),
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

    /// Keeps what the side question field holds, for the open conversation only.
    pub fn set_side_text(&mut self, text: &str) {
        if let Some(thread) = self.thread.as_mut()
            && thread.ops.side.input != text
        {
            thread.ops.side.input = text.to_owned();
            self.touch();
        }
    }

    /// Asks a side question about the open conversation, exactly as typed. It never enters the
    /// conversation and leaves a running turn alone. The field empties once it is on its way;
    /// a refused question stays in it.
    pub fn ask_side(&mut self, question: &str) -> Result<(), Refusal> {
        if question.trim().is_empty() {
            return Err(Refusal::Empty);
        }
        self.ready()?;
        if !self.can_ask_side() {
            return Err(Refusal::Unsupported);
        }
        // The IDs rise on one connection, whichever conversation they are for.
        let next = self.side_chats + 1;
        let thread = self.thread.as_mut().ok_or(Refusal::NoThread)?;
        if thread.ops.side.is_answering() {
            return Err(Refusal::Busy);
        }
        let serial = thread.ops.next_serial();
        let side = &mut thread.ops.side;
        let starts = side.chat.is_none();
        let chat_id = *side.chat.get_or_insert(next);
        side.entries.push(SideEntry {
            question: question.to_owned(),
            answer: None,
            starts,
            serial,
        });
        side.input.clear();
        let params = SideChatParams {
            id: SideChatId {
                thread_id: thread.id.clone(),
                chat_id,
            },
            question: question.to_owned(),
            follow: true,
            require_existing: !starts,
            inference: SideChatOptions::default(),
        };
        let opened = thread.ops.opened;
        self.side_chats = self.side_chats.max(chat_id);
        let pending = Pending::Ops(OpsPending::Side { opened, serial });
        self.request("threads.sideChat", &params, ReplyKind::SideAnswer, pending);
        self.touch();
        Ok(())
    }

    /// Forgets the side questions, here and on the computer. Answers still on their way are
    /// dropped.
    pub fn clear_side(&mut self) {
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        thread.ops.side.entries.clear();
        let chat = thread.ops.side.chat.take();
        let thread_id = thread.id.clone();
        self.touch();
        if let Some(chat_id) = chat
            && self.ready().is_ok()
        {
            let params = SideChatId { thread_id, chat_id };
            self.request(
                "threads.closeSideChat",
                &params,
                ReplyKind::Empty,
                Pending::Close,
            );
        }
    }

    /// The connection is gone, and with it what the computer remembered of the side questions.
    pub(super) fn end_side_chat(&mut self) {
        if let Some(thread) = self.thread.as_mut() {
            thread.ops.side.chat = None;
        }
    }

    fn on_side_answer(&mut self, opened: u64, serial: u64, result: Result<Reply, Failure>) {
        let Some(side) = self.ops_for(opened).map(|ops| &mut ops.side) else {
            return;
        };
        let Some(entry) = side.entries.iter_mut().find(|entry| entry.serial == serial) else {
            return;
        };
        // The computer cannot go on with it, or cannot say whether the question got there.
        let refused = result.as_ref().err().map(Failure::code);
        let lost = refused == Some(Some(ErrorCode::HistoryChanged));
        if lost || matches!(refused, Some(None | Some(ErrorCode::DeliveryUnknown))) {
            side.chat = None;
        }
        entry.answer = Some(match result {
            Ok(Reply::SideAnswer(result)) => Ok(result.answer),
            Ok(_) => Err(tr!("回答无法识别", "unexpected answer").to_owned()),
            Err(_) if lost => Err(tr!(
                "接不上前面的问答了，再问一次会重新开始。",
                "it cannot go on from the earlier ones. Asking again starts over."
            )
            .to_owned()),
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

    /// Searches the open conversation, history not loaded yet included, for `query`. The matches
    /// and the error of the previous query go at once: they do not answer this one.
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
        let changed = find.query.trim() != query.trim();
        find.query = query.to_owned();
        if changed {
            find.matches.clear();
            find.matched.clear();
            find.error = None;
        }
        // A new query, or one whose search failed, is searched (again).
        let search = changed || find.error.is_some();
        if search && !query.trim().is_empty() && !find.searching() {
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
            opened: thread.ops.opened,
            serial,
            query,
        });
        self.request("threads.find", &params, ReplyKind::Find, pending);
    }

    /// Shows an answer only while the field still holds its query; otherwise the text typed
    /// meanwhile is searched next.
    fn on_found(
        &mut self,
        opened: u64,
        serial: u64,
        query: String,
        result: Result<Reply, Failure>,
    ) {
        let Some(find) = self
            .ops_for(opened)
            .and_then(|ops| ops.find.as_mut())
            .filter(|find| find.sent == Some(serial))
        else {
            return;
        };
        find.sent = None;
        let latest = find.query.trim();
        if latest != query {
            if !latest.is_empty() {
                self.send_find();
            }
            return;
        }
        match result {
            Ok(Reply::Find(result)) => {
                find.matches = result.matches;
                find.matched = query;
                find.error = None;
            }
            Ok(_) => {}
            Err(failure) => find.error = Some(failure.to_string()),
        }
    }

    /// The find match the user tapped is one of those shown for the query in the field now.
    pub fn is_shown_match(&self, item_id: &str) -> bool {
        self.thread
            .as_ref()
            .and_then(|thread| thread.ops.find.as_ref())
            .is_some_and(|find| find.shown().iter().any(|found| found.item_id == item_id))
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

    /// Images of edited and queued messages on their way back into the draft `key`. They keep
    /// their room in the draft until they arrive, so neither another message taken back nor a
    /// new image can take it.
    pub(super) fn returning_images(&self, key: &str) -> usize {
        self.drafts.get(key).map_or(0, |draft| {
            draft.returning.iter().map(|back| back.images.len()).sum()
        })
    }

    /// Takes a waiting message out of the queue (`threads.editQueued`) and back into the
    /// composer, ahead of anything typed meanwhile. Sending waits until it is back. A message
    /// with an image that could not come back, or with more images than the draft has room for
    /// beside those already on their way back, stays queued.
    pub fn edit_queued(&mut self, queue_id: &str) -> Result<(), Refusal> {
        self.ready()?;
        self.drafts_ready()?;
        let thread = self.thread.as_ref().ok_or(Refusal::NoThread)?;
        thread.check_write()?;
        let message = thread
            .queue
            .iter()
            .find(|message| message.id == queue_id)
            .ok_or(Refusal::NotQueued)?;
        if thread.is_queue_busy(queue_id) || thread.ops.rolling_back {
            return Err(Refusal::Busy);
        }
        let draft = self.drafts.get(&thread.id);
        let lost = message
            .content
            .iter()
            .any(|block| matches!(block, ContentBlock::Image { data: None, .. }));
        let room = MAX_IMAGES
            .saturating_sub(draft.map_or(0, |draft| draft.images.len()))
            .saturating_sub(self.returning_images(&thread.id));
        if lost || inline_images(&message.content) > room {
            return Err(Refusal::ImageLost);
        }
        let params = ThreadQueueCancelParams {
            thread_id: thread.id.clone(),
            queue_id: queue_id.to_owned(),
        };
        let back = returning(&message.content);
        let thread_id = thread.id.clone();
        let opened = thread.ops.opened;
        let token = self.take_back(&thread_id, back);
        let pending = Pending::Ops(OpsPending::EditQueued {
            thread_id,
            opened,
            queue_id: queue_id.to_owned(),
            token,
        });
        if let Some(thread) = self.thread.as_mut() {
            thread.ops.editing.insert(queue_id.to_owned());
        }
        self.request("threads.editQueued", &params, ReplyKind::Empty, pending);
        self.touch();
        Ok(())
    }

    /// Settles a message taken back, in the draft of its conversation wherever the user is now.
    /// The opening that waits for it keeps the queue entry locked after a success until the
    /// queue stops listing it; a refusal unlocks it at once.
    fn on_queued_edit(
        &mut self,
        thread_id: &str,
        opened: u64,
        queue_id: &str,
        token: &str,
        result: Result<Reply, Failure>,
    ) {
        if let Some(thread) = self
            .thread
            .as_mut()
            .filter(|thread| thread.ops.opened == opened)
        {
            thread.ops.editing.remove(queue_id);
            let listed = thread.queue.iter().any(|message| message.id == queue_id);
            if result.is_ok() && listed {
                thread.ops.returned.insert(queue_id.to_owned());
            }
        }
        let failure = match result {
            Ok(_) => {
                if self.bring_back(thread_id, token) > 0 {
                    self.notify_lost_images();
                }
                return;
            }
            Err(failure) => failure,
        };
        if !failure.is_uncertain() {
            self.keep_out(thread_id, token);
        }
        let text = match failure.code() {
            _ if failure.is_uncertain() => {
                let lost = self.bring_back(thread_id, token);
                self.notify_check(
                    tr!(
                        "无法确认是否已移出队列。消息已放回输入框，发送前请先查看会话。",
                        "Could not confirm that it left the queue. The message is back in the composer; check the conversation before sending it."
                    ),
                    lost,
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
        let opened = thread.ops.opened;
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
            let pending = Pending::Ops(OpsPending::Targets { opened });
            self.request("agents.mentions", &params, ReplyKind::Mentions, pending);
        }
        if ask_files {
            self.send_files(cwd, query.to_owned());
        }
    }

    fn send_files(&mut self, cwd: String, query: String) {
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        thread.ops.mentions.files_sent = Some(query.clone());
        let opened = thread.ops.opened;
        let params = FsFindParams {
            cwd,
            query: query.clone(),
            limit: Some(MENTION_FILES),
            files_only: None,
        };
        let pending = Pending::Ops(OpsPending::Files { opened, query });
        self.request("fs.find", &params, ReplyKind::FileMatches, pending);
    }

    fn on_targets(&mut self, opened: u64, result: Result<Reply, Failure>) {
        let Some(ops) = self.ops_for(opened) else {
            return;
        };
        // Without the agent's entries the menu still offers files.
        ops.mentions.targets = Some(match result {
            Ok(Reply::Mentions(result)) => result.targets,
            _ => Vec::new(),
        });
    }

    fn on_files(&mut self, opened: u64, query: String, result: Result<Reply, Failure>) {
        let ready = self.ready().is_ok();
        let Some(thread) = self
            .thread
            .as_mut()
            .filter(|thread| thread.ops.opened == opened)
        else {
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
        if let (Some(latest), Some(cwd), true) = (latest, cwd, ready) {
            self.send_files(cwd, latest);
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

    /// Lists the conversations the open one started, from their first page.
    pub fn show_children(&mut self) {
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        let threads = thread
            .ops
            .children
            .take()
            .map(|children| children.threads)
            .unwrap_or_default();
        thread.ops.children = Some(Children {
            threads,
            ..Children::default()
        });
        self.send_children(None);
    }

    /// Lists the next page of the sub-conversations, while the host has more.
    pub fn more_children(&mut self) {
        let cursor = self
            .thread
            .as_ref()
            .and_then(|thread| thread.ops.children.as_ref())
            .filter(|children| !children.loading)
            .and_then(|children| children.next_cursor.clone());
        if cursor.is_some() {
            self.send_children(cursor);
        }
    }

    /// Asks for the page of sub-conversations at `cursor`, or the first page. Only the answer to
    /// the latest request counts.
    fn send_children(&mut self, cursor: Option<String>) {
        let ready = self.ready();
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        let serial = thread.ops.next_serial();
        let opened = thread.ops.opened;
        let parent_id = thread.id.clone();
        let Some(children) = thread.ops.children.as_mut() else {
            return;
        };
        children.serial = serial;
        children.loading = ready.is_ok();
        children.error = ready.err().map(|refusal| refusal.to_string());
        self.touch();
        if ready.is_err() {
            return;
        }
        let more = cursor.is_some();
        let params = ThreadsListParams {
            parent_id: Some(parent_id),
            limit: Some(LIST_PAGE),
            cursor,
            ..Default::default()
        };
        let pending = Pending::Ops(OpsPending::Children {
            opened,
            serial,
            more,
        });
        self.request("threads.list", &params, ReplyKind::ThreadsList, pending);
    }

    /// A first page replaces the list; a later one adds the conversations not listed yet.
    fn on_children(
        &mut self,
        opened: u64,
        serial: u64,
        more: bool,
        result: Result<Reply, Failure>,
    ) {
        let Some(children) = self
            .ops_for(opened)
            .and_then(|ops| ops.children.as_mut())
            .filter(|children| children.serial == serial)
        else {
            return;
        };
        children.loading = false;
        match result {
            Ok(Reply::ThreadsList(page)) => {
                if !more {
                    children.threads.clear();
                }
                let mut known: HashSet<String> = children
                    .threads
                    .iter()
                    .map(|child| child.id.clone())
                    .collect();
                children.threads.extend(
                    page.threads
                        .into_iter()
                        .filter(|child| known.insert(child.id.clone())),
                );
                children.next_cursor = page.next_cursor;
                children.error = None;
            }
            Ok(_) => {}
            Err(failure) => children.error = Some(failure.to_string()),
        }
    }

    // --- failures -----------------------------------------------------------------------------

    /// The failed turn the open conversation shows that this phone has not told the host about,
    /// when it could tell it now: the app is in the foreground, connected, and the conversation
    /// is loaded. One failure of one conversation is told once, an earlier opening included.
    pub fn unacknowledged_failure(&self) -> Option<&str> {
        if !self.visible || self.ready().is_err() {
            return None;
        }
        let thread = self.thread.as_ref()?;
        if thread.timeline.is_none() || thread.loading {
            return None;
        }
        let failure_id = thread
            .summary
            .as_ref()
            .filter(|summary| summary.status == ThreadStatus::Error)?
            .unseen_failure_id
            .as_deref()?;
        let on_its_way = self.pending.values().any(|pending| {
            matches!(pending, Pending::Ops(OpsPending::Acknowledge { thread_id, failure_id: told, .. })
                if *thread_id == thread.id && told == failure_id)
        });
        let told = on_its_way || thread.ops.acknowledged.as_deref() == Some(failure_id);
        (!told).then_some(failure_id)
    }

    /// Tells the host the user has seen the failure `failure_id`, if it is still the open
    /// conversation's failure the host waits to hear about: the one the chat screen drew.
    pub fn acknowledge_failure_seen(&mut self, failure_id: &str) {
        if self.unacknowledged_failure() == Some(failure_id) {
            self.acknowledge_seen_failure();
        }
    }

    /// Tells the host the user has seen the failed turn of the open conversation. The chat
    /// screen calls it once it drew the conversation in the foreground: a failure that arrives
    /// while another screen covers the conversation waits until it is in view.
    pub fn acknowledge_seen_failure(&mut self) {
        let Some(failure_id) = self.unacknowledged_failure().map(str::to_owned) else {
            return;
        };
        let Some(thread) = self.thread.as_mut() else {
            return;
        };
        thread.ops.acknowledged = Some(failure_id.clone());
        let params = ThreadAcknowledgeFailureParams {
            thread_id: thread.id.clone(),
            failure_id: failure_id.clone(),
        };
        let pending = Pending::Ops(OpsPending::Acknowledge {
            thread_id: thread.id.clone(),
            opened: thread.ops.opened,
            failure_id,
        });
        self.request(
            "threads.acknowledgeFailure",
            &params,
            ReplyKind::Thread,
            pending,
        );
        self.touch();
    }

    fn on_acknowledged(
        &mut self,
        thread_id: &str,
        opened: u64,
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
            // Never reached the host: tell it again once connected and in view.
            Err(Failure::Disconnected | Failure::NotSent) => {
                if let Some(ops) = self.ops_for(opened) {
                    ops.acknowledged = None;
                }
            }
            _ => {}
        }
    }

    // --- wiring -------------------------------------------------------------------------------

    /// Runs after every event from the connection: continues a jump to an older match.
    pub(super) fn after_net(&mut self) {
        self.advance_jump();
    }

    pub(super) fn on_ops_reply(&mut self, pending: OpsPending, result: Result<Reply, Failure>) {
        match pending {
            OpsPending::Fork { opened } => self.on_forked(opened, result),
            OpsPending::EditImage {
                opened,
                serial,
                place,
            } => self.on_edit_image(opened, serial, place, result),
            OpsPending::Edit {
                thread_id,
                opened,
                token,
            } => self.on_edited(&thread_id, opened, &token, result),
            OpsPending::Rewind {
                opened,
                serial,
                item_id,
                dry_run,
                ..
            } => self.on_rewound(opened, serial, &item_id, dry_run, result),
            OpsPending::Side { opened, serial } => self.on_side_answer(opened, serial, result),
            OpsPending::Find {
                opened,
                serial,
                query,
            } => self.on_found(opened, serial, query, result),
            OpsPending::EditQueued {
                thread_id,
                opened,
                queue_id,
                token,
            } => self.on_queued_edit(&thread_id, opened, &queue_id, &token, result),
            OpsPending::Targets { opened } => self.on_targets(opened, result),
            OpsPending::Files { opened, query } => self.on_files(opened, query, result),
            OpsPending::Children {
                opened,
                serial,
                more,
            } => self.on_children(opened, serial, more, result),
            OpsPending::Acknowledge {
                thread_id,
                opened,
                failure_id,
            } => self.on_acknowledged(&thread_id, opened, &failure_id, result),
        }
    }
}

impl super::OpenThread {
    /// A cancel, a steer or a take-back of this queued message has not settled yet. The three
    /// wait for each other, and a message already back in the composer waits until the queue
    /// stops listing it.
    pub fn is_queue_busy(&self, queue_id: &str) -> bool {
        self.cancelling.contains(queue_id)
            || self.steering.contains(queue_id)
            || self.ops.editing.contains(queue_id)
            || self.ops.returned.contains(queue_id)
    }
}

#[cfg(test)]
#[path = "thread_ops_tests.rs"]
mod tests;
