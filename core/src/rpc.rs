//! Direct WebSocket frames and binary relay packets share the same typed replies.
//!
//! Frames are decoded on the connection thread. The session registers a [`ReplyKind`] with each
//! request, so a large `threads.open` page arrives on the UI thread already parsed.
//!
//! Hosts update independently of phones. Timeline items are therefore decoded one by one: an item
//! of a kind this build does not know becomes a placeholder notice instead of failing the page,
//! and a thread event this build cannot read still advances the thread's `seq`.

use arco_proto::{
    ConfigOption, Item, ItemKind, NoticeLevel, QueuedMessage, SlashCommand, ThreadEvent,
    ThreadSummary, ThreadUsage,
    rpc::{
        AgentMentionsResult, AgentOptionsResult, AgentsResult, AppInfo, ErrorCode,
        FilePreviewContent, FsEntry, FsFindResult, GitDiffResult, GitStatusResult, OptionsResult,
        ProjectsResult, RelayActions, RemoteStatus, RewindFilesResult, RpcError, ServerEvent,
        ThreadFindResult, ThreadItemsResult, ThreadOpenResult, ThreadResult,
        ThreadSideQuestionResult, ThreadsListResult, WorkspaceFileResult,
    },
};
use arco_relay_client::packet::{self, Kind};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::value::RawValue;

use crate::{tr, trf};

/// Which result type a request returns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReplyKind {
    Empty,
    Hello,
    Agents,
    AgentOptions,
    Projects,
    ThreadsList,
    ThreadOpen,
    /// `threads.open` on a relay connection: the snapshot plus the approval guards.
    RelayOpen,
    /// `threads.relayActions`.
    RelayActions,
    ThreadItems,
    Thread,
    Options,
    Files,
    File,
    /// `threads.readImage`.
    Image,
    GitStatus,
    GitDiff,
    Remote,
    /// Search, project changes, folders and Git history, see [`crate::workbench`].
    Work(crate::workbench::WorkKind),
    /// `threads.rewindFiles`.
    RewindFiles,
    /// `threads.sideChat`.
    SideAnswer,
    /// `threads.find`.
    Find,
    /// `agents.mentions`.
    Mentions,
    /// `fs.find`.
    FileMatches,
}

#[derive(Debug, Clone)]
pub enum Reply {
    Empty,
    Hello(AppInfo),
    Agents(AgentsResult),
    AgentOptions(AgentOptionsResult),
    Projects(ProjectsResult),
    ThreadsList(ThreadsListResult),
    ThreadOpen(Box<ThreadOpenResult>),
    RelayOpen(Box<ThreadOpenResult>, Box<RelayActions>),
    RelayActions(Box<RelayActions>),
    ThreadItems(ThreadItemsResult),
    Thread(ThreadResult),
    Options(OptionsResult),
    Files(Vec<FsEntry>),
    File(Box<WorkspaceFileResult>),
    Image(Box<FilePreviewContent>),
    GitStatus(GitStatusResult),
    GitDiff(Box<GitDiffResult>),
    Remote(RemoteStatus),
    Work(Box<crate::workbench::WorkReply>),
    RewindFiles(RewindFilesResult),
    SideAnswer(ThreadSideQuestionResult),
    Find(ThreadFindResult),
    Mentions(AgentMentionsResult),
    FileMatches(FsFindResult),
}

/// Why a request has no result.
#[derive(Debug, Clone, PartialEq)]
pub enum Failure {
    /// The host answered with an error.
    Rpc { code: ErrorCode, message: String },
    /// The request was written but the connection closed before the answer. The host may have
    /// acted on it.
    Disconnected,
    /// The request never left the phone.
    NotSent,
    /// The answer did not match the expected type.
    Malformed(String),
}

impl Failure {
    pub fn code(&self) -> Option<ErrorCode> {
        match self {
            Self::Rpc { code, .. } => Some(*code),
            _ => None,
        }
    }

    /// `true` when the host may have performed the request even though no success arrived.
    pub fn is_uncertain(&self) -> bool {
        matches!(self, Self::Disconnected) || self.code() == Some(ErrorCode::DeliveryUnknown)
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Rpc { message, .. } => f.write_str(message),
            Self::Disconnected => f.write_str(tr!(
                "主机回答之前连接已断开。",
                "The connection closed before the host answered."
            )),
            Self::NotSent => f.write_str(tr!("没有连接到主机。", "Not connected to the host.")),
            Self::Malformed(error) => f.write_str(&trf!(
                "主机的回答无法识别：{error}",
                "Unexpected answer from the host: {error}"
            )),
        }
    }
}

impl From<RpcError> for Failure {
    fn from(error: RpcError) -> Self {
        Self::Rpc {
            code: error.code,
            message: error.message,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct OpenPage {
    thread: ThreadSummary,
    items: Vec<Box<RawValue>>,
    has_more: bool,
    seq: u64,
    options: Vec<ConfigOption>,
    commands: Vec<SlashCommand>,
    usage: ThreadUsage,
    #[serde(default)]
    queue: Vec<QueuedMessage>,
    #[serde(default)]
    pending_requests: Vec<Box<RawValue>>,
    /// The relay adds its approval guards beside the snapshot.
    #[serde(default)]
    incarnation: Option<String>,
    #[serde(default)]
    turn_id: Option<String>,
    #[serde(default)]
    pending_actions: Vec<Box<RawValue>>,
}

impl OpenPage {
    fn split(self) -> (ThreadOpenResult, RelayActions) {
        let actions = RelayActions {
            incarnation: self.incarnation,
            turn_id: self.turn_id,
            pending_actions: decode_actions(&self.pending_actions),
        };
        let decode = |items: Vec<Box<RawValue>>| items.iter().map(|raw| decode_item(raw)).collect();
        let snapshot = ThreadOpenResult {
            thread: self.thread,
            items: decode(self.items),
            pending_requests: decode(self.pending_requests),
            has_more: self.has_more,
            seq: self.seq,
            options: self.options,
            commands: self.commands,
            usage: self.usage,
            queue: self.queue,
        };
        (snapshot, actions)
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Guards {
    #[serde(default)]
    incarnation: Option<String>,
    #[serde(default)]
    turn_id: Option<String>,
    #[serde(default)]
    pending_actions: Vec<Box<RawValue>>,
}

/// Pending actions one by one: one this build cannot read is left out, so its request stays
/// unanswerable here instead of failing the whole page.
fn decode_actions(raw: &[Box<RawValue>]) -> Vec<arco_proto::rpc::RelayPendingAction> {
    raw.iter()
        .filter_map(|raw| serde_json::from_str(raw.get()).ok())
        .collect()
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ItemsPage {
    items: Vec<Box<RawValue>>,
    has_more: bool,
    #[serde(default)]
    seq: Option<u64>,
}

/// Parses a successful result into the type `kind` names.
pub fn decode(kind: ReplyKind, raw: Option<&RawValue>) -> Result<Reply, Failure> {
    decode_body(kind, Source::Json(raw))
}

#[derive(Clone, Copy)]
pub(crate) enum Source<'a> {
    Json(Option<&'a RawValue>),
    Binary(&'a [u8]),
}

pub(crate) fn parse<T: DeserializeOwned>(raw: Source<'_>) -> Result<T, Failure> {
    match raw {
        Source::Json(text) => serde_json::from_str(text.map_or("{}", RawValue::get))
            .map_err(|e| Failure::Malformed(e.to_string())),
        Source::Binary(bytes) => {
            packet::decode(bytes).map_err(|e| Failure::Malformed(e.to_string()))
        }
    }
}

fn decode_body(kind: ReplyKind, raw: Source<'_>) -> Result<Reply, Failure> {
    Ok(match kind {
        ReplyKind::Empty => Reply::Empty,
        ReplyKind::Hello => Reply::Hello(parse(raw)?),
        ReplyKind::Agents => Reply::Agents(parse(raw)?),
        ReplyKind::AgentOptions => Reply::AgentOptions(parse(raw)?),
        ReplyKind::Projects => Reply::Projects(parse(raw)?),
        ReplyKind::ThreadsList => Reply::ThreadsList(parse(raw)?),
        ReplyKind::ThreadOpen if matches!(raw, Source::Binary(_)) => Reply::ThreadOpen(parse(raw)?),
        ReplyKind::RelayOpen if matches!(raw, Source::Binary(_)) => {
            let page: arco_proto::rpc::RelayThreadOpenResult = parse(raw)?;
            Reply::RelayOpen(Box::new(page.snapshot), Box::new(page.actions))
        }
        ReplyKind::RelayActions if matches!(raw, Source::Binary(_)) => {
            Reply::RelayActions(parse(raw)?)
        }
        ReplyKind::ThreadItems if matches!(raw, Source::Binary(_)) => {
            Reply::ThreadItems(parse(raw)?)
        }
        ReplyKind::ThreadOpen => {
            let (snapshot, _) = parse::<OpenPage>(raw)?.split();
            Reply::ThreadOpen(Box::new(snapshot))
        }
        ReplyKind::RelayOpen => {
            let (snapshot, actions) = parse::<OpenPage>(raw)?.split();
            Reply::RelayOpen(Box::new(snapshot), Box::new(actions))
        }
        ReplyKind::RelayActions => {
            let guards: Guards = parse(raw)?;
            Reply::RelayActions(Box::new(RelayActions {
                incarnation: guards.incarnation,
                turn_id: guards.turn_id,
                pending_actions: decode_actions(&guards.pending_actions),
            }))
        }
        ReplyKind::ThreadItems => {
            let page: ItemsPage = parse(raw)?;
            Reply::ThreadItems(ThreadItemsResult {
                items: page.items.iter().map(|raw| decode_item(raw)).collect(),
                has_more: page.has_more,
                seq: page.seq,
            })
        }
        ReplyKind::Thread => Reply::Thread(parse(raw)?),
        ReplyKind::Options => Reply::Options(parse(raw)?),
        ReplyKind::Files => Reply::Files(parse(raw)?),
        ReplyKind::File => Reply::File(Box::new(parse(raw)?)),
        ReplyKind::Image => Reply::Image(Box::new(parse(raw)?)),
        ReplyKind::GitStatus => Reply::GitStatus(parse(raw)?),
        ReplyKind::GitDiff => Reply::GitDiff(Box::new(parse(raw)?)),
        ReplyKind::Remote => Reply::Remote(parse(raw)?),
        ReplyKind::Work(kind) => Reply::Work(Box::new(crate::workbench::decode_body(kind, raw)?)),
        ReplyKind::RewindFiles => Reply::RewindFiles(parse(raw)?),
        ReplyKind::SideAnswer => Reply::SideAnswer(parse(raw)?),
        ReplyKind::Find => Reply::Find(parse(raw)?),
        ReplyKind::Mentions => Reply::Mentions(parse(raw)?),
        ReplyKind::FileMatches => Reply::FileMatches(parse(raw)?),
    })
}

/// Decodes one timeline item, or keeps its place with a notice when its kind is unknown.
pub fn decode_item(raw: &RawValue) -> Item {
    if let Ok(item) = serde_json::from_str(raw.get()) {
        return item;
    }
    #[derive(Deserialize, Default)]
    #[serde(rename_all = "camelCase", default)]
    struct Head {
        id: String,
        ordinal: u64,
        ts: Option<i64>,
        turn_id: Option<String>,
        #[serde(rename = "type")]
        kind: String,
    }
    let head: Head = serde_json::from_str(raw.get()).unwrap_or_default();
    Item {
        id: head.id,
        ordinal: head.ordinal,
        ts: head.ts,
        turn_id: head.turn_id,
        kind: ItemKind::Notice {
            level: NoticeLevel::Warning,
            text: trf!(
                "这条“{}”记录需要更新版本的 Arco Mobile 才能显示。",
                "This `{}` entry needs a newer version of Arco Mobile.",
                head.kind
            ),
            detail: None,
        },
    }
}

#[derive(Debug)]
pub enum Body {
    Direct(Option<Box<RawValue>>),
    Relay(Kind, Vec<u8>),
}

impl Body {
    pub fn decode(self, kind: ReplyKind) -> Result<Reply, Failure> {
        match self {
            Self::Direct(raw) => decode(kind, raw.as_deref()),
            Self::Relay(tag, bytes) => {
                // threads.active and threads.list share a result type. Only list uses Catalog.
                if tag != Kind::Reply && !(tag == Kind::Catalog && kind == ReplyKind::ThreadsList) {
                    return Err(Failure::Malformed(
                        tr!("响应类型错误。", "Unexpected response type.").to_owned(),
                    ));
                }
                decode_body(kind, Source::Binary(&bytes))
            }
        }
    }
}

/// One complete RPC frame from the host.
#[derive(Debug)]
pub enum Frame {
    Reply {
        id: u64,
        result: Result<Body, RpcError>,
    },
    Event(Box<ServerEvent>),
    /// A thread event this build cannot read. Its `seq` still counts.
    SkippedThreadEvent {
        thread_id: String,
        seq: u64,
    },
    /// An event this client does not know. Unknown events are ignored by contract.
    Ignored,
}

#[derive(Deserialize)]
struct Envelope {
    id: Option<u64>,
    result: Option<Box<RawValue>>,
    error: Option<RpcError>,
    event: Option<String>,
}

#[derive(Deserialize)]
struct ThreadEnvelope {
    data: ThreadData,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ThreadData {
    thread_id: String,
    seq: u64,
    event: Box<RawValue>,
}

#[derive(Deserialize)]
struct ItemEvent {
    #[serde(rename = "type")]
    kind: String,
    item: Box<RawValue>,
}

/// Splits a frame into a reply or an event.
pub fn parse_frame(text: &str) -> Result<Frame, serde_json::Error> {
    let envelope: Envelope = serde_json::from_str(text)?;
    if let Some(id) = envelope.id {
        return Ok(Frame::Reply {
            id,
            result: match envelope.error {
                Some(error) => Err(error),
                None => Ok(Body::Direct(envelope.result)),
            },
        });
    }
    let Some(name) = envelope.event else {
        return Ok(Frame::Ignored);
    };
    if let Ok(event) = serde_json::from_str::<ServerEvent>(text) {
        return Ok(Frame::Event(Box::new(event)));
    }
    if name != "thread.event" {
        return Ok(Frame::Ignored);
    }
    let ThreadEnvelope { data } = serde_json::from_str(text)?;
    let event = serde_json::from_str::<ItemEvent>(data.event.get())
        .ok()
        .and_then(|event| {
            let item = decode_item(&event.item);
            match event.kind.as_str() {
                "item_added" => Some(ThreadEvent::ItemAdded { item }),
                "item_updated" => Some(ThreadEvent::ItemUpdated { item }),
                _ => None,
            }
        });
    Ok(match event {
        Some(event) => Frame::Event(Box::new(ServerEvent::Thread {
            thread_id: data.thread_id,
            seq: data.seq,
            event,
        })),
        None => Frame::SkippedThreadEvent {
            thread_id: data.thread_id,
            seq: data.seq,
        },
    })
}

#[derive(Serialize)]
struct RequestFrame<'a, P: Serialize> {
    id: u64,
    method: &'a str,
    params: &'a P,
}

/// Serializes one request frame.
pub fn request_text<P: Serialize>(id: u64, method: &str, params: &P) -> String {
    serde_json::to_string(&RequestFrame { id, method, params })
        .expect("request parameters always serialize")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_and_events_are_split_and_typed() {
        let Frame::Reply { id, result } =
            parse_frame(r#"{"id":7,"result":{"projects":[]},"extra":1}"#).unwrap()
        else {
            panic!("reply expected");
        };
        assert_eq!(id, 7);
        let Reply::Projects(projects) = result.unwrap().decode(ReplyKind::Projects).unwrap() else {
            panic!("projects expected");
        };
        assert!(projects.projects.is_empty());

        let Frame::Reply {
            result: Err(error), ..
        } = parse_frame(r#"{"id":8,"error":{"code":"history_changed","message":"reopen"}}"#)
            .unwrap()
        else {
            panic!("error expected");
        };
        assert_eq!(Failure::from(error).code(), Some(ErrorCode::HistoryChanged));

        let Frame::Event(event) = parse_frame(
            r#"{"event":"thread.event","data":{"threadId":"fake:1","seq":3,"event":{"type":"text_delta","itemId":"m","delta":"Hi"}}}"#,
        )
        .unwrap() else {
            panic!("event expected");
        };
        let ServerEvent::Thread { seq, event, .. } = *event else {
            panic!("thread event expected");
        };
        assert_eq!(seq, 3);
        assert!(matches!(event, ThreadEvent::TextDelta { .. }));
    }

    #[test]
    fn unknown_events_and_mismatched_results_are_contained() {
        assert!(matches!(
            parse_frame(r#"{"event":"future.thing","data":{}}"#).unwrap(),
            Frame::Ignored
        ));
        assert!(parse_frame("not json").is_err());
        let raw = RawValue::from_string(r#"{"unexpected":true}"#.into()).unwrap();
        assert!(matches!(
            decode(ReplyKind::ThreadOpen, Some(&raw)),
            Err(Failure::Malformed(_))
        ));
        assert!(matches!(decode(ReplyKind::Empty, None), Ok(Reply::Empty)));
    }

    #[test]
    fn items_from_a_newer_host_keep_their_place() {
        let page = RawValue::from_string(
            r#"{"items":[
                {"id":"a","ordinal":1,"ts":null,"turnId":null,"type":"agent_message","text":"Hi","streaming":false},
                {"id":"b","ordinal":2,"ts":5,"turnId":"t","type":"hologram","beams":3}
            ],"hasMore":false}"#
                .into(),
        )
        .unwrap();
        let Reply::ThreadItems(page) = decode(ReplyKind::ThreadItems, Some(&page)).unwrap() else {
            panic!("items expected");
        };
        assert_eq!(page.items.len(), 2);
        assert_eq!(page.items[1].id, "b");
        assert_eq!(page.items[1].ordinal, 2);
        assert!(matches!(
            &page.items[1].kind,
            ItemKind::Notice { level: NoticeLevel::Warning, text, .. } if text.contains("hologram")
        ));

        let Frame::Event(event) = parse_frame(
            r#"{"event":"thread.event","data":{"threadId":"t","seq":4,"event":{"type":"item_added","item":{"id":"c","ordinal":3,"type":"hologram"}}}}"#,
        )
        .unwrap() else {
            panic!("event expected");
        };
        assert!(matches!(
            *event,
            ServerEvent::Thread {
                seq: 4,
                event: ThreadEvent::ItemAdded { .. },
                ..
            }
        ));
        assert!(matches!(
            parse_frame(
                r#"{"event":"thread.event","data":{"threadId":"t","seq":5,"event":{"type":"teleport"}}}"#
            )
            .unwrap(),
            Frame::SkippedThreadEvent { seq: 5, .. }
        ));
    }

    #[test]
    fn requests_are_single_json_objects() {
        let text = request_text(
            3,
            "threads.interrupt",
            &serde_json::json!({"threadId": "a:b"}),
        );
        assert_eq!(
            text,
            r#"{"id":3,"method":"threads.interrupt","params":{"threadId":"a:b"}}"#
        );
    }
}
