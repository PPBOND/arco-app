//! Tests of the conversation operations, driven by the frames the host would send.

use arco_proto::{
    AgentAuth, AgentCapabilities, AgentInfo, AgentKind, AuthState, ContentBlock, ForkCapabilities,
    HistoryEditCapabilities, Item, ItemKind, MentionKind, MentionTarget, QueuedMessage, StopReason,
    ThreadEvent, ThreadSource, ThreadStatus, ThreadSummary, ThreadUsage,
    rpc::{
        AgentMentionsResult, AppInfo, ErrorCode, FsFindResult, RewindFilesResult, ServerEvent,
        ThreadFindMatch, ThreadFindResult, ThreadItemsResult, ThreadOpenResult, ThreadResult,
        ThreadSideQuestionResult, ThreadsListResult,
    },
};
use serde_json::{Value, json};

use super::*;
use crate::{
    net::NetEvent,
    session::{Attempt, Delivery, Draft, NoticeKind, Refusal, SendMode, Session, Target},
};

const THREAD: &str = "fake:a";

fn info() -> AppInfo {
    AppInfo {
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
    }
}

fn capabilities() -> AgentCapabilities {
    AgentCapabilities {
        resume: true,
        fork: ForkCapabilities {
            whole: true,
            at_turn: true,
        },
        history_edit: HistoryEditCapabilities {
            rollback_conversation: true,
            rewind_files: true,
            preview_rewind_files: true,
            delete_conversation: None,
        },
        side_question: true,
        mention_targets: true,
        ..Default::default()
    }
}

fn agent(capabilities: AgentCapabilities) -> AgentInfo {
    AgentInfo {
        id: "fake".into(),
        name: "Fake".into(),
        kind: AgentKind::Acp,
        installed: true,
        path: None,
        folder: None,
        version: None,
        auth: AgentAuth {
            state: AuthState::Ok,
            methods: Vec::new(),
            account: None,
            provider: None,
            endpoint: None,
            can_sign_out: false,
            email: None,
            services: Vec::new(),
        },
        capabilities,
        error: None,
        rate_limits: Vec::new(),
        rate_limits_updated_at: None,
        rate_limits_source: None,
        rate_limits_external: false,
    }
}

fn summary(id: &str, status: ThreadStatus) -> ThreadSummary {
    ThreadSummary {
        id: id.into(),
        agent_id: "fake".into(),
        native_id: id.into(),
        title: id.into(),
        preview: None,
        cwd: Some("/work".into()),
        created_at: Some(1),
        updated_at: 1,
        source: ThreadSource::Arco,
        origin: None,
        status,
        live: true,
        resumable: true,
        parent: None,
        child_count: 0,
        model: None,
        archived: false,
        pinned: false,
        internal: false,
        unseen_failure_id: None,
        can_accept_direct_input: None,
        parent_led: false,
        after_answer: None,
        last_turn: None,
    }
}

fn item(id: &str, ordinal: u64, turn: &str, kind: ItemKind) -> Item {
    Item {
        id: id.into(),
        ordinal,
        ts: None,
        turn_id: Some(turn.into()),
        kind,
    }
}

fn user(id: &str, ordinal: u64, turn: &str, text: &str) -> Item {
    item(
        id,
        ordinal,
        turn,
        ItemKind::UserMessage {
            content: vec![ContentBlock::Text { text: text.into() }],
            from: None,
        },
    )
}

fn reply_item(id: &str, ordinal: u64, turn: &str) -> Item {
    item(
        id,
        ordinal,
        turn,
        ItemKind::AgentMessage {
            text: "Done".into(),
            streaming: false,
        },
    )
}

fn end(id: &str, ordinal: u64, turn: &str) -> Item {
    item(
        id,
        ordinal,
        turn,
        ItemKind::TurnEnd {
            stop_reason: StopReason::EndTurn,
            usage: None,
            duration_ms: None,
        },
    )
}

/// Two finished turns; the second opened with `u2` and was joined by `u3`.
fn history() -> Vec<Item> {
    vec![
        user("u1", 1, "t1", "First"),
        reply_item("a1", 2, "t1"),
        end("e1", 3, "t1"),
        user("u2", 4, "t2", "Second"),
        user("u3", 5, "t2", "Joined"),
        reply_item("a2", 6, "t2"),
        end("e2", 7, "t2"),
    ]
}

fn snapshot(items: Vec<Item>, thread: ThreadSummary, has_more: bool) -> ThreadOpenResult {
    ThreadOpenResult {
        thread,
        items,
        pending_requests: Vec::new(),
        has_more,
        seq: 1,
        options: Vec::new(),
        commands: Vec::new(),
        usage: ThreadUsage::default(),
        queue: Vec::new(),
    }
}

/// Parsed requests: (id, method, params).
fn sent(session: &mut Session) -> Vec<(u64, String, Value)> {
    session
        .take_outbox()
        .into_iter()
        .map(|outgoing| (outgoing.id, outgoing.method, outgoing.params))
        .collect()
}

fn request(requests: &[(u64, String, Value)], method: &str) -> (u64, Value) {
    requests
        .iter()
        .find(|(_, name, _)| name == method)
        .map(|(id, _, params)| (*id, params.clone()))
        .unwrap_or_else(|| panic!("{method} not sent in {requests:?}"))
}

fn methods(requests: &[(u64, String, Value)]) -> Vec<&str> {
    requests
        .iter()
        .map(|(_, method, _)| method.as_str())
        .collect()
}

fn reply(session: &mut Session, id: u64, result: Result<Reply, Failure>) {
    session.on_net(NetEvent::Reply { id, result });
}

fn rpc_error(code: ErrorCode) -> Failure {
    Failure::Rpc {
        code,
        message: format!("{code:?}"),
    }
}

/// A connected session showing `THREAD` with `items`, its agent offering `capabilities`.
fn viewing_with(
    capabilities: AgentCapabilities,
    items: Vec<Item>,
    thread: ThreadSummary,
    has_more: bool,
) -> Session {
    let mut session = Session::new("device-1");
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    session.agents = vec![agent(capabilities)];
    session.open_thread(THREAD);
    let (id, _) = request(&sent(&mut session), "threads.open");
    reply(
        &mut session,
        id,
        Ok(Reply::ThreadOpen(Box::new(snapshot(
            items, thread, has_more,
        )))),
    );
    sent(&mut session);
    session
}

fn viewing(items: Vec<Item>) -> Session {
    viewing_with(
        capabilities(),
        items,
        summary(THREAD, ThreadStatus::Idle),
        false,
    )
}

fn ops(session: &Session) -> &ThreadOps {
    &session.thread.as_ref().unwrap().ops
}

/// Leaves the conversation and opens it again with the same history, as a new opening.
fn reopen(session: &mut Session, thread: ThreadSummary) {
    session.close_thread();
    session.open_thread(&thread.id);
    let (id, _) = request(&sent(session), "threads.open");
    reply(
        session,
        id,
        Ok(Reply::ThreadOpen(Box::new(snapshot(
            history(),
            thread,
            false,
        )))),
    );
}

/// Applies one event of the open conversation.
fn thread_event(session: &mut Session, seq: u64, event: ThreadEvent) {
    session.on_net(NetEvent::Event(Box::new(ServerEvent::Thread {
        thread_id: THREAD.into(),
        seq,
        event,
    })));
}

/// Asks to edit from `item_id` and confirms at once.
fn edit_now(session: &mut Session, item_id: &str) -> Result<(), Refusal> {
    let edit = session.ask_edit(item_id)?;
    session.edit_from(&edit)
}

fn text(text: &str) -> Vec<ContentBlock> {
    vec![ContentBlock::Text { text: text.into() }]
}

fn image() -> ContentBlock {
    ContentBlock::Image {
        mime_type: "image/png".into(),
        data: Some("iVBORw==".into()),
        uri: None,
    }
}

/// A message with `count` inline images.
fn with_images(words: &str, count: usize) -> Vec<ContentBlock> {
    let mut content = text(words);
    content.extend(std::iter::repeat_n(image(), count));
    content
}

fn notices(session: &mut Session) -> Vec<(NoticeKind, String)> {
    session
        .take_notices()
        .into_iter()
        .map(|notice| (notice.kind, notice.text))
        .collect()
}

#[test]
fn items_offer_what_the_agent_and_the_turn_allow() {
    let session = viewing(history());
    assert_eq!(
        session.item_actions("u2"),
        ItemActions {
            fork_turn: Some("t2".into()),
            edit: true,
            rewind: true,
        }
    );
    // A message that joined a running turn cannot be taken out alone.
    assert!(!session.item_actions("u3").edit);
    assert!(session.item_actions("u3").rewind);
    // A reply forks at its turn and nothing else.
    assert_eq!(
        session.item_actions("a1"),
        ItemActions {
            fork_turn: Some("t1".into()),
            ..Default::default()
        }
    );
    assert_eq!(session.item_actions("gone"), ItemActions::default());

    // The oldest loaded turn may have opened on a page that is not loaded.
    let paged = viewing_with(
        capabilities(),
        history()[3..].to_vec(),
        summary(THREAD, ThreadStatus::Idle),
        true,
    );
    assert!(!paged.item_actions("u2").edit);

    // A running turn changes nothing, and neither does an agent without these features.
    let running = viewing_with(
        capabilities(),
        history(),
        summary(THREAD, ThreadStatus::Running),
        false,
    );
    assert_eq!(running.item_actions("u1"), ItemActions::default());
    assert!(!running.can_fork_whole());
    let plain = viewing_with(
        AgentCapabilities::default(),
        history(),
        summary(THREAD, ThreadStatus::Idle),
        false,
    );
    assert_eq!(plain.item_actions("u1"), ItemActions::default());
    assert!(!plain.can_ask_side());
    // An unfinished turn cannot be cut after.
    let mut open_turn = history();
    open_turn.pop();
    let session = viewing(open_turn);
    assert_eq!(session.item_actions("a2").fork_turn, None);
}

#[test]
fn a_fork_opens_on_this_screen_or_is_released() {
    let mut session = viewing(history());
    session.fork(Some("t1")).unwrap();
    assert_eq!(session.fork(Some("t1")), Err(Refusal::Busy));
    let (id, params) = request(&sent(&mut session), "threads.fork");
    assert_eq!(params, json!({"threadId": THREAD, "turnId": "t1"}));
    let fork = summary("fake:fork", ThreadStatus::Idle);
    reply(
        &mut session,
        id,
        Ok(Reply::Thread(ThreadResult {
            thread: fork.clone(),
        })),
    );
    assert_eq!(session.take_forked(), Some(fork.clone()));
    assert_eq!(session.take_forked(), None);
    assert!(!ops(&session).forking);

    // The user left before the answer: the host's subscription is released.
    session.fork(None).unwrap();
    let (id, params) = request(&sent(&mut session), "threads.fork");
    assert_eq!(params["turnId"], Value::Null);
    session.close_thread();
    sent(&mut session);
    reply(
        &mut session,
        id,
        Ok(Reply::Thread(ThreadResult { thread: fork })),
    );
    let (_, params) = request(&sent(&mut session), "threads.close");
    assert_eq!(params["threadId"], "fake:fork");
    assert!(notices(&mut session)[0].1.contains("fake:fork"));

    let mut plain = viewing_with(
        AgentCapabilities {
            fork: ForkCapabilities {
                whole: true,
                at_turn: false,
            },
            ..Default::default()
        },
        history(),
        summary(THREAD, ThreadStatus::Idle),
        false,
    );
    assert_eq!(plain.fork(Some("t1")), Err(Refusal::Unsupported));
    assert!(plain.can_fork_whole());
}

#[test]
fn editing_from_a_message_takes_it_out_and_back_into_the_composer() {
    let mut session = viewing(history());
    session.set_draft_text(THREAD, "typed meanwhile");
    assert_eq!(session.ask_edit("u3"), Err(Refusal::Unsupported));
    edit_now(&mut session, "u2").unwrap();
    let (id, params) = request(&sent(&mut session), "threads.rollback");
    // The newest message on screen guards against a turn that arrived meanwhile.
    assert_eq!(
        params,
        json!({"threadId": THREAD, "beforeTurnId": "t2", "lastSeenUserMessageId": "u3"})
    );
    // Nothing can be sent before the message is back.
    assert_eq!(session.send(), Err(Refusal::Busy));
    reply(&mut session, id, Ok(Reply::Empty));
    assert_eq!(
        session.draft(THREAD).unwrap().text,
        "Second\n\ntyped meanwhile"
    );
    // The changed history reloads.
    assert_eq!(methods(&sent(&mut session)), ["threads.open"]);
    assert!(!ops(&session).restoring());

    // A refusal leaves the draft alone; a lost answer keeps the text safe in the composer.
    let mut session = viewing(history());
    edit_now(&mut session, "u1").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.rollback");
    reply(&mut session, id, Err(rpc_error(ErrorCode::BadRequest)));
    assert!(
        session
            .draft(THREAD)
            .is_none_or(|draft| draft.text.is_empty())
    );
    assert_eq!(notices(&mut session)[0].0, NoticeKind::Error);
    edit_now(&mut session, "u1").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.rollback");
    reply(&mut session, id, Err(Failure::Disconnected));
    assert_eq!(session.draft(THREAD).unwrap().text, "First");

    let running = &mut viewing_with(
        capabilities(),
        history(),
        summary(THREAD, ThreadStatus::Running),
        false,
    );
    assert_eq!(running.ask_edit("u2"), Err(Refusal::Running));
}

#[test]
fn only_messages_of_the_user_come_back_into_the_composer() {
    use arco_proto::MessageSource;
    let parent = MessageSource::Parent {
        thread_id: "claude:parent".into(),
    };
    let news = MessageSource::Arco {
        children: Vec::new(),
    };
    for source in [None, Some(parent), Some(news)] {
        let own = source.is_none();
        let mut items = history();
        let ItemKind::UserMessage { from, .. } = &mut items[0].kind else {
            panic!("the first item is a message");
        };
        *from = source;
        assert_eq!(is_own(&items[0]), own);
        let session = viewing(items);
        assert_eq!(session.item_actions("u1").edit, own);
        assert_eq!(session.ask_edit("u1").is_ok(), own);
        assert!(session.item_actions("u2").edit);
    }
}

#[test]
fn an_edit_confirmed_after_a_newer_turn_names_the_message_seen_when_asked() {
    let mut session = viewing(history());
    let edit = session.ask_edit("u2").unwrap();
    assert_eq!(edit.last_seen, "u3");
    // While the question is open the computer sends u4 and its turn ends.
    let mut running = summary(THREAD, ThreadStatus::Running);
    running.updated_at = 2;
    thread_event(&mut session, 2, ThreadEvent::Summary { thread: running });
    thread_event(
        &mut session,
        3,
        ThreadEvent::ItemAdded {
            item: user("u4", 8, "t3", "From the desk"),
        },
    );
    thread_event(
        &mut session,
        4,
        ThreadEvent::ItemAdded {
            item: end("e3", 9, "t3"),
        },
    );
    let mut idle = summary(THREAD, ThreadStatus::Idle);
    idle.updated_at = 3;
    thread_event(&mut session, 5, ThreadEvent::Summary { thread: idle });
    sent(&mut session);
    // The confirmation still names u3, so the host refuses instead of taking u4 out too.
    session.edit_from(&edit).unwrap();
    let (_, params) = request(&sent(&mut session), "threads.rollback");
    assert_eq!(params["lastSeenUserMessageId"], "u3");
    assert_eq!(params["beforeTurnId"], "t2");

    // A confirmation for another conversation is refused on the phone.
    let mut other = viewing(history());
    let mut elsewhere = other.ask_edit("u2").unwrap();
    elsewhere.thread_id = "fake:other".into();
    assert_eq!(other.edit_from(&elsewhere), Err(Refusal::Gone));
    assert!(sent(&mut other).is_empty());
}

#[test]
fn restored_content_keeps_its_files_and_images() {
    let mut session = viewing(vec![
        item(
            "u1",
            1,
            "t1",
            ItemKind::UserMessage {
                content: vec![
                    ContentBlock::Text {
                        text: "See @src/a.rs".into(),
                    },
                    ContentBlock::File {
                        path: "src/a.rs".into(),
                        name: Some("a.rs".into()),
                    },
                    ContentBlock::Image {
                        mime_type: "image/png".into(),
                        data: Some("iVBORw==".into()),
                        uri: None,
                    },
                    ContentBlock::Image {
                        mime_type: "image/png".into(),
                        data: None,
                        uri: Some("https://example.test/a.png".into()),
                    },
                ],
                from: None,
            },
        ),
        end("e1", 2, "t1"),
    ]);
    edit_now(&mut session, "u1").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.rollback");
    reply(&mut session, id, Ok(Reply::Empty));
    let draft = session.draft(THREAD).unwrap();
    assert_eq!(draft.text, "See @src/a.rs");
    assert_eq!(draft.files, ["src/a.rs"]);
    assert_eq!(draft.images.len(), 1);
    assert_eq!(&*draft.images[0].data, "iVBORw==");
    // The image the host only names by address could not come back, and the user is told.
    assert!(
        notices(&mut session)
            .iter()
            .any(|(kind, _)| *kind == NoticeKind::Info)
    );
}

/// What a check (`dryRun: true`) reports: the files a rewind would change. A check never
/// skips links.
fn preview(can_rewind: bool) -> RewindFilesResult {
    RewindFilesResult {
        can_rewind,
        dry_run: true,
        error: (!can_rewind).then(|| "No checkpoint".into()),
        files_changed: vec!["src/a.rs".into()],
        insertions: Some(3),
        deletions: Some(1),
        skipped_links: 0,
    }
}

/// What a real rewind (`dryRun: false`) reports: the files are back, except for those a link
/// in their path made unsafe to restore.
fn rewound(skipped_links: u64) -> RewindFilesResult {
    RewindFilesResult {
        can_rewind: true,
        dry_run: false,
        error: None,
        files_changed: vec!["src/a.rs".into()],
        insertions: Some(3),
        deletions: Some(1),
        skipped_links,
    }
}

fn rewind_phase(session: &Session) -> Option<RewindPhase> {
    ops(session)
        .rewind
        .as_ref()
        .map(|rewind| rewind.phase.clone())
}

/// Checks the rewind to `item_id` and confirms it; returns the ID of the real rewind.
fn rewinding(session: &mut Session, item_id: &str) -> u64 {
    session.begin_rewind(item_id).unwrap();
    let (id, _) = request(&sent(session), "threads.rewindFiles");
    reply(session, id, Ok(Reply::RewindFiles(preview(true))));
    session.confirm_rewind().unwrap();
    let (id, params) = request(&sent(session), "threads.rewindFiles");
    assert_eq!(params["dryRun"], false);
    id
}

#[test]
fn file_rewind_checks_first_and_reports_how_it_ended() {
    let mut session = viewing(history());
    session.begin_rewind("u2").unwrap();
    assert_eq!(rewind_phase(&session), Some(RewindPhase::Checking));
    assert_eq!(session.confirm_rewind(), Err(Refusal::Busy));
    let (id, params) = request(&sent(&mut session), "threads.rewindFiles");
    assert_eq!(
        params,
        json!({"threadId": THREAD, "userMessageId": "u2", "dryRun": true, "displaysSkippedLinks": true})
    );
    reply(&mut session, id, Ok(Reply::RewindFiles(preview(true))));
    assert_eq!(
        rewind_phase(&session),
        Some(RewindPhase::Ready(Some(preview(true))))
    );
    session.confirm_rewind().unwrap();
    let (id, params) = request(&sent(&mut session), "threads.rewindFiles");
    assert_eq!(params["dryRun"], false);
    // Skipped links: the files are back except those, and the dialog says which.
    reply(&mut session, id, Ok(Reply::RewindFiles(rewound(2))));
    assert_eq!(rewind_phase(&session), Some(RewindPhase::Skipped(2)));
    assert!(!ops(&session).restoring());

    // Done: the dialog closes and says so.
    let id = rewinding(&mut session, "u1");
    reply(&mut session, id, Ok(Reply::RewindFiles(rewound(0))));
    assert!(ops(&session).rewind.is_none());
    assert!(
        notices(&mut session)
            .iter()
            .any(|(_, text)| text == "文件已恢复")
    );

    // No checkpoint: nothing to confirm.
    session.begin_rewind("u1").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.rewindFiles");
    reply(&mut session, id, Ok(Reply::RewindFiles(preview(false))));
    assert_eq!(
        ops(&session).rewind.as_ref().unwrap().phase,
        RewindPhase::Failed("No checkpoint".into())
    );
    assert_eq!(session.confirm_rewind(), Err(Refusal::Busy));
    session.close_rewind();
    assert!(ops(&session).rewind.is_none());

    // An agent that cannot check first goes straight to the confirmation.
    let mut blind = viewing_with(
        AgentCapabilities {
            history_edit: HistoryEditCapabilities {
                rewind_files: true,
                ..Default::default()
            },
            ..Default::default()
        },
        history(),
        summary(THREAD, ThreadStatus::Idle),
        false,
    );
    blind.begin_rewind("u1").unwrap();
    assert!(sent(&mut blind).is_empty());
    assert_eq!(
        blind
            .thread
            .as_ref()
            .unwrap()
            .ops
            .rewind
            .as_ref()
            .unwrap()
            .phase,
        RewindPhase::Ready(None)
    );
    assert_eq!(blind.begin_rewind("a1"), Err(Refusal::Unsupported));
}

#[test]
fn a_rewind_answer_for_the_other_phase_or_a_lost_one_is_no_success() {
    let mut session = viewing(history());
    // A real rewind answered as a check: whether the files changed is unknown.
    let id = rewinding(&mut session, "u2");
    reply(&mut session, id, Ok(Reply::RewindFiles(preview(true))));
    let Some(RewindPhase::Failed(reason)) = rewind_phase(&session) else {
        panic!("{:?}", rewind_phase(&session));
    };
    assert!(reason.contains("请在电脑上查看"), "{reason}");
    assert!(notices(&mut session).is_empty(), "no success is claimed");
    assert!(!ops(&session).restoring());

    // A check answered as a real rewind offers nothing to confirm.
    session.close_rewind();
    session.begin_rewind("u2").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.rewindFiles");
    reply(&mut session, id, Ok(Reply::RewindFiles(rewound(0))));
    assert!(matches!(
        rewind_phase(&session),
        Some(RewindPhase::Failed(_))
    ));
    assert_eq!(session.confirm_rewind(), Err(Refusal::Busy));
    assert!(sent(&mut session).is_empty());

    // A lost answer to a real rewind is reported as unknown, not as a failure or a success.
    session.close_rewind();
    let id = rewinding(&mut session, "u2");
    reply(&mut session, id, Err(Failure::Disconnected));
    let Some(RewindPhase::Failed(reason)) = rewind_phase(&session) else {
        panic!("{:?}", rewind_phase(&session));
    };
    assert!(reason.contains("无法确认"), "{reason}");
    assert!(!ops(&session).restoring());
}

#[test]
fn a_real_rewind_keeps_sending_locked_after_its_dialog_closes() {
    let mut session = viewing(history());
    // An answer the host could not confirm waits on the draft.
    session.import_drafts(
        [(
            THREAD.to_owned(),
            Draft {
                attempt: Some(Attempt {
                    client_message_id: "m1".into(),
                    text: "Earlier".into(),
                    files: Vec::new(),
                    inserted: Vec::new(),
                    images: Vec::new(),
                    target: Target::Send {
                        thread_id: THREAD.into(),
                    },
                    delivery: Delivery::Unknown,
                }),
                ..Default::default()
            },
        )]
        .into(),
    );
    let id = rewinding(&mut session, "u2");
    // The dialog offers no cancel while the rewind runs; closing it hides it only.
    session.close_rewind();
    assert!(ops(&session).rewind.is_none());
    assert!(ops(&session).restoring());
    assert_eq!(session.resend(THREAD), Err(Refusal::Busy));
    assert_eq!(session.ask_edit("u2"), Err(Refusal::Busy));
    // Opening the rewind again shows the one on its way and sends nothing.
    session.begin_rewind("u1").unwrap();
    let shown = ops(&session).rewind.clone().unwrap();
    assert_eq!(
        (shown.item_id.as_str(), &shown.phase),
        ("u2", &RewindPhase::Rewinding)
    );
    assert_eq!(session.confirm_rewind(), Err(Refusal::Busy));
    assert!(sent(&mut session).is_empty());
    // The answer settles it in the dialog shown again, and sending is free.
    reply(&mut session, id, Ok(Reply::RewindFiles(rewound(0))));
    assert!(ops(&session).rewind.is_none());
    assert!(!ops(&session).restoring());
    session.resend(THREAD).unwrap();
    assert_eq!(
        methods(&sent(&mut session)),
        ["threads.send"],
        "the explicit resend goes now"
    );

    // With the dialog closed each ending is reported once, and every one unlocks.
    let endings: [(Result<Reply, Failure>, NoticeKind, &str); 3] = [
        (
            Ok(Reply::RewindFiles(rewound(0))),
            NoticeKind::Info,
            "文件已恢复",
        ),
        (
            Err(rpc_error(ErrorCode::BadRequest)),
            NoticeKind::Error,
            "没能恢复文件",
        ),
        (Err(Failure::Disconnected), NoticeKind::Error, "无法确认"),
    ];
    for (ending, kind, says) in endings {
        let mut session = viewing(history());
        let id = rewinding(&mut session, "u2");
        session.close_rewind();
        session.set_draft_text(THREAD, "Next");
        assert_eq!(session.send(), Err(Refusal::Busy));
        reply(&mut session, id, ending);
        let told = notices(&mut session);
        assert_eq!(told.len(), 1, "{told:?}");
        assert_eq!(told[0].0, kind);
        assert!(told[0].1.contains(says), "{told:?}");
        assert!(ops(&session).rewind.is_none());
        session.send().unwrap();
    }
}

#[test]
fn side_questions_keep_their_answers_beside_the_conversation() {
    let mut session = viewing_with(
        capabilities(),
        history(),
        summary(THREAD, ThreadStatus::Running),
        false,
    );
    // A running turn is no obstacle; the question goes exactly as typed.
    assert_eq!(session.ask_side("  "), Err(Refusal::Empty));
    session.ask_side(" Why? ").unwrap();
    let (id, params) = request(&sent(&mut session), "threads.sideChat");
    assert_eq!(
        params,
        json!({
            "threadId": THREAD, "chatId": 1, "question": " Why? ",
            "follow": true, "requireExisting": false, "inference": {}
        })
    );
    // The agent takes one at a time.
    assert_eq!(session.ask_side("And?"), Err(Refusal::Busy));
    reply(
        &mut session,
        id,
        Ok(Reply::SideAnswer(ThreadSideQuestionResult {
            answer: "Because.".into(),
        })),
    );
    // The next one goes on from it, and a question the computer refused ends nothing.
    session.ask_side("And?").unwrap();
    let (id, params) = request(&sent(&mut session), "threads.sideChat");
    assert_eq!(params["chatId"], 1);
    assert_eq!(params["requireExisting"], true);
    reply(&mut session, id, Err(rpc_error(ErrorCode::BadRequest)));
    let entries = &ops(&session).side.entries;
    assert_eq!(entries[0].question, " Why? ");
    assert_eq!(entries[0].answer, Some(Ok("Because.".into())));
    assert!(matches!(entries[1].answer, Some(Err(_))));

    // A cleared panel drops a late answer, and the computer forgets the questions too.
    session.ask_side("Late?").unwrap();
    let (id, params) = request(&sent(&mut session), "threads.sideChat");
    assert_eq!(params["requireExisting"], true);
    session.clear_side();
    let (_, params) = request(&sent(&mut session), "threads.closeSideChat");
    assert_eq!(params, json!({"threadId": THREAD, "chatId": 1}));
    reply(
        &mut session,
        id,
        Ok(Reply::SideAnswer(ThreadSideQuestionResult {
            answer: "Late.".into(),
        })),
    );
    assert!(ops(&session).side.entries.is_empty());

    let mut plain = viewing_with(
        AgentCapabilities::default(),
        history(),
        summary(THREAD, ThreadStatus::Idle),
        false,
    );
    assert_eq!(plain.ask_side("Why?"), Err(Refusal::Unsupported));
}

#[test]
fn side_questions_start_over_once_the_computer_lost_the_earlier_ones() {
    let mut session = viewing(history());
    let asks = |session: &mut Session, question: &str| {
        session.ask_side(question).unwrap();
        let (id, params) = request(&sent(session), "threads.sideChat");
        (
            id,
            params["chatId"].clone(),
            params["requireExisting"].clone(),
        )
    };
    let answer = || {
        Ok(Reply::SideAnswer(ThreadSideQuestionResult {
            answer: "Yes.".into(),
        }))
    };
    let (id, chat, _) = asks(&mut session, "One?");
    assert_eq!(chat, 1);
    reply(&mut session, id, answer());
    // The computer cannot go on with it: the next question starts another.
    let (id, ..) = asks(&mut session, "Two?");
    reply(&mut session, id, Err(rpc_error(ErrorCode::HistoryChanged)));
    let (id, chat, existing) = asks(&mut session, "Three?");
    assert_eq!((chat, existing), (json!(2), json!(false)));
    reply(&mut session, id, answer());
    // Nor does it outlive the connection.
    session.on_net(NetEvent::Offline {
        reason: "gone".into(),
        retry_in: std::time::Duration::from_secs(1),
    });
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    sent(&mut session);
    let (_, chat, existing) = asks(&mut session, "Four?");
    assert_eq!((chat, existing), (json!(3), json!(false)));
    let starts: Vec<bool> = ops(&session)
        .side
        .entries
        .iter()
        .map(|entry| entry.starts)
        .collect();
    assert_eq!(starts, [true, false, true, true]);
}

#[test]
fn the_side_question_field_belongs_to_its_conversation() {
    let mut session = viewing(history());
    session.set_side_text("Only about A");
    // Another conversation starts with an empty field.
    session.open_thread("fake:b");
    let (id, _) = request(&sent(&mut session), "threads.open");
    reply(
        &mut session,
        id,
        Ok(Reply::ThreadOpen(Box::new(snapshot(
            history(),
            summary("fake:b", ThreadStatus::Idle),
            false,
        )))),
    );
    assert_eq!(ops(&session).side.input, "");

    // A refused question stays in the field.
    let question = "  Why this?\n    indented line  ";
    session.set_side_text(question);
    session.on_net(NetEvent::Offline {
        reason: "gone".into(),
        retry_in: std::time::Duration::from_secs(1),
    });
    assert_eq!(session.ask_side(question), Err(Refusal::Offline));
    assert_eq!(ops(&session).side.input, question);
    // Once on its way it leaves the field, sent exactly as typed.
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    sent(&mut session);
    session.ask_side(question).unwrap();
    assert_eq!(ops(&session).side.input, "");
    let (_, params) = request(&sent(&mut session), "threads.sideChat");
    assert_eq!(params["question"], question);
    assert_eq!(ops(&session).side.entries[0].question, question);
}

#[test]
fn find_searches_one_query_at_a_time_and_jumps_to_older_matches() {
    let mut session = viewing_with(
        capabilities(),
        history()[3..].to_vec(),
        summary(THREAD, ThreadStatus::Idle),
        true,
    );
    session.find_text("ignored while closed");
    assert!(sent(&mut session).is_empty());
    session.open_find();
    session.find_text("Fir");
    session.find_text("First");
    let requests = sent(&mut session);
    assert_eq!(methods(&requests), ["threads.find"]);
    assert_eq!(requests[0].2, json!({"threadId": THREAD, "query": "Fir"}));
    let found = |item_id: &str, ordinal: u64| ThreadFindMatch {
        item_id: item_id.into(),
        ordinal,
        count: 1,
    };
    reply(
        &mut session,
        requests[0].0,
        Ok(Reply::Find(ThreadFindResult {
            matches: vec![found("u1", 1)],
        })),
    );
    // The text typed meanwhile is searched next; the answer for "Fir" is not shown for it.
    let (id, params) = request(&sent(&mut session), "threads.find");
    assert_eq!(params["query"], "First");
    let find = ops(&session).find.as_ref().unwrap();
    assert!(find.shown().is_empty() && find.matches.is_empty());
    assert!(find.searching());
    reply(
        &mut session,
        id,
        Ok(Reply::Find(ThreadFindResult {
            matches: vec![found("u1", 1)],
        })),
    );
    let find = ops(&session).find.as_ref().unwrap();
    assert!(!find.searching());
    assert_eq!((find.matched.as_str(), find.shown().len()), ("First", 1));
    assert!(session.is_shown_match("u1"));

    // A match on a page that is not loaded loads the pages up to it first.
    session.jump_to("u1", 1);
    let (id, params) = request(&sent(&mut session), "threads.items");
    assert_eq!(params["before"], 4);
    assert_eq!(session.take_jump(), None);
    reply(
        &mut session,
        id,
        Ok(Reply::ThreadItems(ThreadItemsResult {
            items: history()[..3].to_vec(),
            has_more: false,
            seq: None,
        })),
    );
    assert_eq!(session.take_jump().as_deref(), Some("u1"));
    // A loaded match is there at once.
    session.jump_to("u2", 4);
    assert_eq!(session.take_jump().as_deref(), Some("u2"));
    // A match that left the conversation says so.
    session.jump_to("removed", 2);
    assert_eq!(session.take_jump(), None);
    assert!(!notices(&mut session).is_empty());
    session.close_find();
    assert!(ops(&session).find.is_none());
}

#[test]
fn find_shows_only_answers_to_the_query_in_the_field() {
    let found = |item_id: &str| {
        Ok(Reply::Find(ThreadFindResult {
            matches: vec![ThreadFindMatch {
                item_id: item_id.into(),
                ordinal: 1,
                count: 1,
            }],
        }))
    };
    // abc, cleared before its answer: the late answer lists nothing and cannot be tapped.
    let mut session = viewing(history());
    session.open_find();
    session.find_text("abc");
    let (id, _) = request(&sent(&mut session), "threads.find");
    session.find_text("");
    reply(&mut session, id, found("u1"));
    let find = ops(&session).find.as_ref().unwrap();
    assert!(find.matches.is_empty() && find.shown().is_empty());
    assert!(!session.is_shown_match("u1"));
    assert!(sent(&mut session).is_empty());

    // A, then B, and B fails: A's matches never show under B, only B's error does.
    session.find_text("A");
    let (first, _) = request(&sent(&mut session), "threads.find");
    session.find_text("B");
    reply(&mut session, first, found("u1"));
    assert!(ops(&session).find.as_ref().unwrap().shown().is_empty());
    let (second, params) = request(&sent(&mut session), "threads.find");
    assert_eq!(params["query"], "B");
    reply(&mut session, second, Err(rpc_error(ErrorCode::Internal)));
    let find = ops(&session).find.as_ref().unwrap();
    assert!(find.error.is_some());
    assert!(find.shown().is_empty());
    assert!(!session.is_shown_match("u1"));
    // Typing again drops the old error and searches the new text.
    session.find_text("Bc");
    assert!(ops(&session).find.as_ref().unwrap().error.is_none());
    assert_eq!(methods(&sent(&mut session)), ["threads.find"]);
}

#[test]
fn a_jump_stops_when_an_older_page_does_not_come() {
    let mut session = viewing_with(
        capabilities(),
        history()[3..].to_vec(),
        summary(THREAD, ThreadStatus::Idle),
        true,
    );
    session.jump_to("u1", 1);
    let (id, _) = request(&sent(&mut session), "threads.items");
    reply(&mut session, id, Err(rpc_error(ErrorCode::Internal)));
    assert!(sent(&mut session).is_empty(), "no endless paging");
    assert_eq!(session.take_jump(), None);
}

fn queued(id: &str, content: Vec<ContentBlock>) -> QueuedMessage {
    QueuedMessage {
        id: id.into(),
        content: content.into(),
    }
}

fn with_queue(session: &mut Session, queue: Vec<QueuedMessage>) {
    session.on_net(NetEvent::Event(Box::new(ServerEvent::Thread {
        thread_id: THREAD.into(),
        seq: 2,
        event: ThreadEvent::Queue { messages: queue },
    })));
    sent(session);
}

#[test]
fn a_queued_message_goes_back_into_the_composer() {
    let mut session = viewing(history());
    with_queue(
        &mut session,
        vec![
            queued("q1", text("Queued")),
            queued(
                "q2",
                vec![ContentBlock::Image {
                    mime_type: "image/png".into(),
                    data: None,
                    uri: Some("https://example.test/a.png".into()),
                }],
            ),
            queued("q3", text("Elsewhere")),
        ],
    );
    assert_eq!(session.edit_queued("q2"), Err(Refusal::ImageLost));
    assert_eq!(session.edit_queued("q9"), Err(Refusal::NotQueued));
    session.set_draft_text(THREAD, "draft");
    session.edit_queued("q1").unwrap();
    assert_eq!(session.edit_queued("q1"), Err(Refusal::Busy));
    let (id, params) = request(&sent(&mut session), "threads.editQueued");
    assert_eq!(params, json!({"threadId": THREAD, "queueId": "q1"}));
    assert_eq!(session.send_as(SendMode::Queue), Err(Refusal::Busy));
    reply(&mut session, id, Ok(Reply::Empty));
    assert_eq!(session.draft(THREAD).unwrap().text, "Queued\n\ndraft");
    assert!(ops(&session).editing.is_empty());
    // Back in the draft, it can be sent; its queue row stays locked until the queue drops it.
    assert!(!ops(&session).restoring());
    assert_eq!(session.edit_queued("q1"), Err(Refusal::Busy));
    thread_event(
        &mut session,
        3,
        ThreadEvent::Queue {
            messages: vec![queued("q3", text("Elsewhere"))],
        },
    );
    assert!(!session.thread.as_ref().unwrap().is_queue_busy("q1"));

    // Gone from the queue already: nothing comes back, and the row unlocks at once.
    session.set_draft_text(THREAD, "");
    session.edit_queued("q3").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.editQueued");
    reply(&mut session, id, Err(rpc_error(ErrorCode::NotFound)));
    assert_eq!(session.draft(THREAD).unwrap().text, "");
    assert_eq!(
        notices(&mut session).last().unwrap().1,
        Refusal::NotQueued.to_string()
    );
    assert!(!session.thread.as_ref().unwrap().is_queue_busy("q3"));
    // A lost answer keeps the text in the composer and says to check; the row stays usable.
    session.edit_queued("q3").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.editQueued");
    reply(&mut session, id, Err(Failure::Disconnected));
    assert_eq!(session.draft(THREAD).unwrap().text, "Elsewhere");
    assert_eq!(notices(&mut session).last().unwrap().0, NoticeKind::Info);
    assert!(!session.thread.as_ref().unwrap().is_queue_busy("q3"));
}

#[test]
fn a_queue_entry_taken_back_stays_locked_until_the_queue_drops_it() {
    let running = || {
        let mut session = viewing_with(
            capabilities(),
            history(),
            summary(THREAD, ThreadStatus::Running),
            false,
        );
        session.agents[0].capabilities.mid_turn_input = true;
        with_queue(
            &mut session,
            vec![queued("q1", text("One")), queued("q2", text("Two"))],
        );
        session
    };
    // Repeated taps and the other two operations wait for the take-back on its way.
    let mut session = running();
    session.edit_queued("q1").unwrap();
    assert_eq!(session.edit_queued("q1"), Err(Refusal::Busy));
    assert_eq!(session.cancel_queued("q1"), Err(Refusal::Busy));
    assert_eq!(session.steer_queued("q1"), Err(Refusal::Busy));
    assert_eq!(methods(&sent(&mut session)), ["threads.editQueued"]);
    // ...and a take-back waits for a cancel or a steer on its way.
    session.cancel_queued("q2").unwrap();
    assert_eq!(session.edit_queued("q2"), Err(Refusal::Busy));

    // The answer first: the row stays locked until the queue update drops it.
    let mut session = running();
    session.edit_queued("q1").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.editQueued");
    reply(&mut session, id, Ok(Reply::Empty));
    for refused in [
        session.edit_queued("q1"),
        session.cancel_queued("q1"),
        session.steer_queued("q1"),
    ] {
        assert_eq!(refused, Err(Refusal::Busy));
    }
    assert!(sent(&mut session).is_empty());
    thread_event(
        &mut session,
        3,
        ThreadEvent::Queue {
            messages: vec![queued("q2", text("Two"))],
        },
    );
    assert!(!session.thread.as_ref().unwrap().is_queue_busy("q1"));
    assert_eq!(session.edit_queued("q1"), Err(Refusal::NotQueued));
    assert_eq!(session.draft(THREAD).unwrap().text, "One");

    // The queue update first: nothing is left to lock when the answer arrives.
    let mut session = running();
    session.edit_queued("q1").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.editQueued");
    thread_event(
        &mut session,
        3,
        ThreadEvent::Queue {
            messages: vec![queued("q2", text("Two"))],
        },
    );
    assert!(ops(&session).restoring(), "still on its way");
    reply(&mut session, id, Ok(Reply::Empty));
    assert!(!session.thread.as_ref().unwrap().is_queue_busy("q1"));
    assert!(!ops(&session).restoring());
    assert_eq!(session.draft(THREAD).unwrap().text, "One");
}

/// The history with images in `u2`: one the page left out, a small one it has, and one more it left
/// out.
fn left_out_history() -> Vec<Item> {
    let mut content = with_images("Second", 3);
    for place in [1, 3] {
        content[place] = ContentBlock::Image {
            mime_type: "image/png".into(),
            data: Some(String::new()),
            uri: None,
        };
    }
    let mut items = history();
    items[3] = item("u2", 4, "t2", ItemKind::UserMessage { content, from: None });
    items
}

fn original(data: &str) -> Result<Reply, Failure> {
    let content = arco_proto::rpc::FilePreviewContent::Image {
        mime_type: "image/jpeg".into(),
        base64: data.into(),
        full_size: None,
    };
    Ok(Reply::Image(Box::new(content)))
}

#[test]
fn an_edit_reads_the_images_its_page_left_out_before_it_leaves() {
    let mut session = viewing(left_out_history());
    edit_now(&mut session, "u2").unwrap();
    let reads = sent(&mut session);
    assert_eq!(methods(&reads), ["threads.readImage"; 2]);
    // The originals, not copies.
    assert_eq!(
        reads[0].2,
        json!({"threadId": THREAD, "ordinal": 4, "index": 1, "edge": null})
    );
    assert_eq!(reads[1].2["index"], 3);
    assert!(ops(&session).restoring());
    assert_eq!(session.ask_edit("u1"), Err(Refusal::Busy));
    reply(&mut session, reads[1].0, original("Mw=="));
    assert!(sent(&mut session).is_empty());
    reply(&mut session, reads[0].0, original("MQ=="));
    let (id, params) = request(&sent(&mut session), "threads.rollback");
    assert_eq!(params["beforeTurnId"], "t2");
    reply(&mut session, id, Ok(Reply::Empty));
    let draft = session.draft(THREAD).unwrap();
    let images: Vec<_> = draft.images.iter().map(|image| &*image.data).collect();
    assert_eq!(
        (draft.text.as_str(), images),
        ("Second", vec!["MQ==", "iVBORw==", "Mw=="])
    );
    assert!(notices(&mut session).is_empty());
}

#[test]
fn an_edit_whose_images_cannot_be_read_changes_nothing() {
    let mut session = viewing(left_out_history());
    let start = |session: &mut Session| {
        edit_now(session, "u2").unwrap();
        let reads = sent(session);
        (reads[0].0, reads[1].0)
    };
    let (first, second) = start(&mut session);
    reply(&mut session, first, Err(Failure::Disconnected));
    reply(&mut session, second, original("Mw=="));
    assert!(sent(&mut session).is_empty());
    assert!(!ops(&session).restoring());
    assert_eq!(notices(&mut session).len(), 1);

    // A turn that started meanwhile keeps its message.
    let (first, second) = start(&mut session);
    let running = summary(THREAD, ThreadStatus::Running);
    thread_event(&mut session, 2, ThreadEvent::Summary { thread: running });
    for read in [first, second] {
        reply(&mut session, read, original("Mw=="));
    }
    assert!(sent(&mut session).is_empty());
    assert_eq!(notices(&mut session)[0].1, Refusal::Running.to_string());

    // So does one the user leaves before the images are here.
    let mut session = viewing(left_out_history());
    let (first, second) = start(&mut session);
    reopen(&mut session, summary(THREAD, ThreadStatus::Idle));
    for read in [first, second] {
        reply(&mut session, read, original("Mw=="));
    }
    assert!(sent(&mut session).is_empty());
    assert!(!ops(&session).restoring());
}

#[test]
fn an_edit_needs_room_in_the_draft_for_the_message_pictures() {
    let pictured = |images: usize| {
        let mut items = history();
        items[3] = item(
            "u2",
            4,
            "t2",
            ItemKind::UserMessage {
                content: with_images("Second", images),
                from: None,
            },
        );
        viewing(items)
    };
    // Three in the draft and two coming back do not fit: nothing leaves the conversation.
    let mut session = pictured(2);
    for _ in 0..3 {
        session.attach_image(THREAD, "image/png", b"draft").unwrap();
    }
    assert_eq!(session.ask_edit("u2"), Err(Refusal::NoImageRoom));
    assert!(sent(&mut session).is_empty());
    // Room made in the draft, both come back.
    for _ in 0..2 {
        let first = session.draft(THREAD).unwrap().images[0].id.clone();
        session.detach_image(THREAD, &first);
    }
    edit_now(&mut session, "u2").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.rollback");
    reply(&mut session, id, Ok(Reply::Empty));
    assert_eq!(session.draft(THREAD).unwrap().images.len(), 3);
    assert!(notices(&mut session).is_empty(), "no picture was lost");

    // A confirmation taken when there was room is checked again on confirming.
    let mut session = pictured(2);
    let edit = session.ask_edit("u2").unwrap();
    for _ in 0..3 {
        session.attach_image(THREAD, "image/png", b"draft").unwrap();
    }
    assert_eq!(session.edit_from(&edit), Err(Refusal::NoImageRoom));
    assert!(sent(&mut session).is_empty());

    // Pictures the host only links to are counted for the confirmation.
    let mut items = history();
    items[3] = item(
        "u2",
        4,
        "t2",
        ItemKind::UserMessage {
            content: vec![
                ContentBlock::Text {
                    text: "Linked".into(),
                },
                ContentBlock::Image {
                    mime_type: "image/png".into(),
                    data: None,
                    uri: Some("https://example.invalid/a.png".into()),
                },
            ],
            from: None,
        },
    );
    let session = viewing(items);
    assert_eq!(session.ask_edit("u2").unwrap().linked_images, 1);
}

#[test]
fn messages_taken_back_keep_room_for_their_images() {
    let session_with = |queue: Vec<QueuedMessage>| {
        let mut session = viewing(history());
        with_queue(&mut session, queue);
        session
    };
    // 3 + 3: the second does not fit beside the first and stays queued.
    let mut session = session_with(vec![
        queued("q1", with_images("One", 3)),
        queued("q2", with_images("Two", 3)),
    ]);
    session.edit_queued("q1").unwrap();
    let (first, _) = request(&sent(&mut session), "threads.editQueued");
    assert_eq!(session.edit_queued("q2"), Err(Refusal::ImageLost));
    assert!(sent(&mut session).is_empty(), "q2 stays in the queue");
    reply(&mut session, first, Ok(Reply::Empty));
    assert_eq!(session.draft(THREAD).unwrap().images.len(), 3);
    assert!(notices(&mut session).is_empty(), "no image was lost");

    // 3 + 1: both fit, and all four come back.
    let mut session = session_with(vec![
        queued("q1", with_images("One", 3)),
        queued("q2", with_images("Two", 1)),
    ]);
    session.edit_queued("q1").unwrap();
    session.edit_queued("q2").unwrap();
    let requests = sent(&mut session);
    assert_eq!(
        methods(&requests),
        ["threads.editQueued", "threads.editQueued"]
    );
    // Their room is taken until they arrive.
    assert_eq!(
        session.attach_image(THREAD, "image/png", b"new"),
        Err(Refusal::TooManyImages)
    );
    reply(&mut session, requests[1].0, Ok(Reply::Empty));
    reply(&mut session, requests[0].0, Ok(Reply::Empty));
    let draft = session.draft(THREAD).unwrap();
    assert_eq!(draft.images.len(), 4);
    assert_eq!(draft.text, "One\n\nTwo");
    assert!(notices(&mut session).is_empty(), "no image was lost");

    // An image added while one with three is on its way takes the last free place only.
    let mut session = session_with(vec![queued("q1", with_images("One", 3))]);
    session.edit_queued("q1").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.editQueued");
    session.attach_image(THREAD, "image/png", b"new").unwrap();
    assert_eq!(
        session.attach_image(THREAD, "image/png", b"more"),
        Err(Refusal::TooManyImages)
    );
    // Typing is not limited meanwhile.
    session.set_draft_text(THREAD, "typed");
    reply(&mut session, id, Ok(Reply::Empty));
    let draft = session.draft(THREAD).unwrap();
    assert_eq!(draft.images.len(), 4);
    assert_eq!(draft.text, "One\n\ntyped");
    assert!(notices(&mut session).is_empty(), "no image was lost");
}

#[test]
fn mentions_load_the_agent_entries_once_and_search_files_one_at_a_time() {
    let mut session = viewing(history());
    session.mention_query(Some("re"));
    let requests = sent(&mut session);
    let (targets, params) = request(&requests, "agents.mentions");
    assert_eq!(params, json!({"agentId": "fake", "cwd": "/work"}));
    let (files, params) = request(&requests, "fs.find");
    assert_eq!(params["query"], "re");
    assert_eq!(params["limit"], MENTION_FILES);
    session.mention_query(Some("rea"));
    assert!(sent(&mut session).is_empty(), "one file search at a time");
    let target = |name: &str| MentionTarget {
        kind: MentionKind::Skill,
        name: name.into(),
        description: None,
        insert: format!("${name}"),
    };
    reply(
        &mut session,
        targets,
        Ok(Reply::Mentions(AgentMentionsResult {
            targets: vec![target("unread"), target("plugin:read"), target("reader")],
        })),
    );
    reply(
        &mut session,
        files,
        Ok(Reply::FileMatches(FsFindResult {
            paths: vec!["README.md".into(), "src/main.rs".into()],
        })),
    );
    let (_, params) = request(&sent(&mut session), "fs.find");
    assert_eq!(params["query"], "rea");
    let suggestions = session.mention_suggestions();
    let labels: Vec<&str> = suggestions.iter().map(|s| s.label.as_str()).collect();
    // Names starting with the query, or after a `:`, come first; files that no longer match
    // the query drop out.
    assert_eq!(labels, ["plugin:read", "reader", "unread", "README.md"]);
    assert_eq!(suggestions[0].insert, "$plugin:read ");
    assert_eq!(suggestions[3].insert, "@README.md ");
    assert_eq!(suggestions[3].path.as_deref(), Some("README.md"));
    session.mention_query(None);
    assert!(session.mention_suggestions().is_empty());
    session.mention_query(Some("x"));
    assert!(
        !methods(&sent(&mut session)).contains(&"agents.mentions"),
        "the agent entries load once"
    );
}

#[test]
fn the_mention_word_is_found_at_the_caret_and_replaced() {
    assert_eq!(mention_at("@", 1), Some((0, "")));
    assert_eq!(mention_at("see @src/ma", 11), Some((4, "src/ma")));
    assert_eq!(mention_at("see @src/ma", 6), Some((4, "s")));
    assert_eq!(mention_at("mail a@b", 8), None);
    assert_eq!(mention_at("@a b", 4), None);
    assert_eq!(
        mention_at("@a\n@中文", "@a\n@中文".len()),
        Some((3, "中文"))
    );
    assert_eq!(mention_at("ab", 9), None);
    let (text, caret) = accept_mention("see @ma now", 4, 7, "@src/main.rs ");
    assert_eq!(text, "see @src/main.rs  now");
    assert_eq!(caret, 17);
}

#[test]
fn sub_conversations_are_listed_by_their_parent() {
    let mut session = viewing(history());
    session.show_children();
    assert!(ops(&session).children.as_ref().unwrap().loading);
    let (id, params) = request(&sent(&mut session), "threads.list");
    assert_eq!(params["parentId"], THREAD);
    let mut child = summary("fake:child", ThreadStatus::Idle);
    child.parent = Some(arco_proto::ThreadParent {
        thread_id: THREAD.into(),
        call_id: None,
        confidence: arco_proto::LinkConfidence::Exact,
        delegated: false,
    });
    reply(
        &mut session,
        id,
        Ok(Reply::ThreadsList(ThreadsListResult {
            threads: vec![child],
            next_cursor: None,
        })),
    );
    let children = ops(&session).children.as_ref().unwrap();
    assert!(!children.loading);
    assert_eq!(children.threads[0].id, "fake:child");
    assert_eq!(children.next_cursor, None);
}

fn child(index: usize) -> ThreadSummary {
    let mut child = summary(&format!("fake:child{index}"), ThreadStatus::Idle);
    child.parent = Some(arco_proto::ThreadParent {
        thread_id: THREAD.into(),
        call_id: None,
        confidence: arco_proto::LinkConfidence::Exact,
        delegated: false,
    });
    child
}

fn children_page(indexes: std::ops::Range<usize>, next: Option<&str>) -> Result<Reply, Failure> {
    Ok(Reply::ThreadsList(ThreadsListResult {
        threads: indexes.map(child).collect(),
        next_cursor: next.map(str::to_owned),
    }))
}

#[test]
fn a_removed_sub_conversation_leaves_the_loaded_list() {
    let mut session = viewing(history());
    session.show_children();
    let (id, _) = request(&sent(&mut session), "threads.list");
    reply(&mut session, id, children_page(0..3, Some("page-2")));
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsRemoved {
        thread_ids: vec!["fake:child1".into()],
    })));
    let children = ops(&session).children.as_ref().unwrap();
    let ids: Vec<_> = children.threads.iter().map(|child| child.id.as_str()).collect();
    assert_eq!(ids, ["fake:child0", "fake:child2"]);
    // The next page still follows.
    assert_eq!(children.next_cursor.as_deref(), Some("page-2"));
}

#[test]
fn sub_conversations_load_page_by_page() {
    let mut session = viewing(history());
    session.more_children();
    assert!(sent(&mut session).is_empty(), "nothing listed yet");
    session.show_children();
    let (id, _) = request(&sent(&mut session), "threads.list");
    reply(&mut session, id, children_page(0..50, Some("page-2")));
    let children = ops(&session).children.as_ref().unwrap();
    assert_eq!(children.threads.len(), 50);
    assert_eq!(children.next_cursor.as_deref(), Some("page-2"));

    // The 51st arrives with the next page; one listed again is not listed twice.
    session.more_children();
    session.more_children();
    let requests = sent(&mut session);
    assert_eq!(methods(&requests), ["threads.list"], "one page at a time");
    assert_eq!(requests[0].2["parentId"], THREAD);
    assert_eq!(requests[0].2["cursor"], "page-2");
    reply(&mut session, requests[0].0, children_page(49..51, None));
    let children = ops(&session).children.as_ref().unwrap();
    assert_eq!(children.threads.len(), 51);
    assert_eq!(children.threads[50].id, "fake:child50");
    assert_eq!(children.next_cursor, None);
    session.more_children();
    assert!(sent(&mut session).is_empty(), "no more pages");

    // A page that arrives after the parent changed, or after it opened again, is dropped.
    let mut session = viewing(history());
    session.show_children();
    let (id, _) = request(&sent(&mut session), "threads.list");
    reply(&mut session, id, children_page(0..50, Some("page-2")));
    session.more_children();
    let (late, _) = request(&sent(&mut session), "threads.list");
    reopen(&mut session, summary(THREAD, ThreadStatus::Idle));
    session.show_children();
    let (fresh, _) = request(&sent(&mut session), "threads.list");
    reply(&mut session, late, children_page(50..51, None));
    let children = ops(&session).children.as_ref().unwrap();
    assert!(children.loading && children.threads.is_empty());
    reply(&mut session, fresh, children_page(0..2, None));
    assert_eq!(ops(&session).children.as_ref().unwrap().threads.len(), 2);
}

/// A connected, visible session showing `THREAD` after its turn failed.
fn viewing_failure() -> (Session, ThreadSummary) {
    let mut failed = summary(THREAD, ThreadStatus::Error);
    failed.unseen_failure_id = Some("failure-1".into());
    let session = viewing_with(capabilities(), history(), failed.clone(), false);
    (session, failed)
}

#[test]
fn a_failure_on_screen_is_acknowledged_once() {
    let (mut session, failed) = viewing_failure();
    // Events alone do not tell the host: only the chat screen knows the failure is in view.
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
        threads: vec![failed.clone()],
    })));
    assert!(sent(&mut session).is_empty());
    assert_eq!(session.unacknowledged_failure(), Some("failure-1"));
    session.acknowledge_seen_failure();
    let (id, params) = request(&sent(&mut session), "threads.acknowledgeFailure");
    assert_eq!(
        params,
        json!({"threadId": THREAD, "failureId": "failure-1"})
    );
    // Drawing again, or opening the conversation again while the answer is on its way, does
    // not ask again.
    session.acknowledge_seen_failure();
    assert!(sent(&mut session).is_empty());
    session.close_thread();
    session.open_thread(THREAD);
    let (open, _) = request(&sent(&mut session), "threads.open");
    reply(
        &mut session,
        open,
        Ok(Reply::ThreadOpen(Box::new(snapshot(
            history(),
            failed.clone(),
            false,
        )))),
    );
    assert_eq!(session.unacknowledged_failure(), None);
    session.acknowledge_seen_failure();
    assert!(sent(&mut session).is_empty());
    let mut seen = failed.clone();
    seen.unseen_failure_id = None;
    reply(
        &mut session,
        id,
        Ok(Reply::Thread(ThreadResult { thread: seen })),
    );
    let shown = session.thread.as_ref().unwrap().summary.as_ref().unwrap();
    assert_eq!(shown.unseen_failure_id, None);

    // In the background the user sees nothing; a lost request is asked again later.
    let (mut hidden, failed) = viewing_failure();
    hidden.set_visible(false);
    sent(&mut hidden);
    assert_eq!(hidden.unacknowledged_failure(), None);
    hidden.acknowledge_seen_failure();
    assert!(!methods(&sent(&mut hidden)).contains(&"threads.acknowledgeFailure"));
    hidden.set_visible(true);
    hidden.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
        threads: vec![failed.clone()],
    })));
    assert!(
        !methods(&sent(&mut hidden)).contains(&"threads.acknowledgeFailure"),
        "not until the screen shows it"
    );
    hidden.acknowledge_seen_failure();
    let (id, _) = request(&sent(&mut hidden), "threads.acknowledgeFailure");
    reply(&mut hidden, id, Err(Failure::NotSent));
    hidden.acknowledge_seen_failure();
    assert!(methods(&sent(&mut hidden)).contains(&"threads.acknowledgeFailure"));
}

#[test]
fn drafts_stay_untouched_when_nothing_comes_back() {
    let mut session = viewing(history());
    session.set_draft_text(THREAD, "mine");
    assert_eq!(
        session
            .draft(THREAD)
            .map(|draft: &Draft| draft.text.as_str()),
        Some("mine")
    );
    edit_now(&mut session, "u2").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.rollback");
    reply(&mut session, id, Err(rpc_error(ErrorCode::Busy)));
    assert_eq!(session.draft(THREAD).unwrap().text, "mine");
}

#[test]
fn a_conversation_opened_again_ignores_answers_to_the_earlier_opening() {
    let idle = || summary(THREAD, ThreadStatus::Idle);
    let checked = |file: &str| {
        let mut result = preview(true);
        result.files_changed = vec![file.into()];
        Ok(Reply::RewindFiles(result))
    };
    // The earlier check answers first, then the new one; and the other way round.
    for earlier_first in [true, false] {
        let mut session = viewing(history());
        session.begin_rewind("u1").unwrap();
        let (earlier, _) = request(&sent(&mut session), "threads.rewindFiles");
        reopen(&mut session, idle());
        session.begin_rewind("u2").unwrap();
        let (later, _) = request(&sent(&mut session), "threads.rewindFiles");
        if earlier_first {
            reply(&mut session, earlier, checked("for-u1.rs"));
            assert_eq!(rewind_phase(&session), Some(RewindPhase::Checking));
            reply(&mut session, later, checked("for-u2.rs"));
        } else {
            reply(&mut session, later, checked("for-u2.rs"));
            reply(&mut session, earlier, checked("for-u1.rs"));
        }
        let Some(RewindPhase::Ready(Some(shown))) = rewind_phase(&session) else {
            panic!("{:?}", rewind_phase(&session));
        };
        assert_eq!(shown.files_changed, ["for-u2.rs"]);
        // Confirming rewinds what the dialog shows, to u2.
        session.confirm_rewind().unwrap();
        let (_, params) = request(&sent(&mut session), "threads.rewindFiles");
        assert_eq!(params["userMessageId"], "u2");
    }

    // A side question, a find and a fork of the earlier opening stay with it.
    let mut session = viewing(history());
    session.ask_side("Earlier?").unwrap();
    session.open_find();
    session.find_text("First");
    session.fork(None).unwrap();
    let requests = sent(&mut session);
    reopen(&mut session, idle());
    session.ask_side("Later?").unwrap();
    session.open_find();
    session.find_text("First");
    let (find, _) = request(&sent(&mut session), "threads.find");
    let (side, _) = request(&requests, "threads.sideChat");
    reply(
        &mut session,
        side,
        Ok(Reply::SideAnswer(ThreadSideQuestionResult {
            answer: "For the earlier one.".into(),
        })),
    );
    assert_eq!(ops(&session).side.entries[0].answer, None);
    let (old_find, _) = request(&requests, "threads.find");
    reply(
        &mut session,
        old_find,
        Ok(Reply::Find(ThreadFindResult {
            matches: vec![ThreadFindMatch {
                item_id: "u1".into(),
                ordinal: 1,
                count: 1,
            }],
        })),
    );
    let find_now = ops(&session).find.as_ref().unwrap();
    assert!(find_now.searching() && find_now.matches.is_empty());
    reply(
        &mut session,
        find,
        Ok(Reply::Find(ThreadFindResult {
            matches: Vec::new(),
        })),
    );
    let (fork, _) = request(&requests, "threads.fork");
    reply(
        &mut session,
        fork,
        Ok(Reply::Thread(ThreadResult {
            thread: summary("fake:fork", ThreadStatus::Idle),
        })),
    );
    assert_eq!(session.take_forked(), None, "the screen does not move");
    let (_, params) = request(&sent(&mut session), "threads.close");
    assert_eq!(params["threadId"], "fake:fork");
}

#[test]
fn edits_of_an_earlier_opening_still_settle_and_lock_sending() {
    let mut session = viewing(history());
    with_queue(&mut session, vec![queued("q1", text("Queued"))]);
    session.edit_queued("q1").unwrap();
    let (taken, _) = request(&sent(&mut session), "threads.editQueued");
    reopen(&mut session, summary(THREAD, ThreadStatus::Idle));
    // The new opening waits for it too.
    session.set_draft_text(THREAD, "typed");
    assert!(ops(&session).restoring());
    assert_eq!(session.send(), Err(Refusal::Busy));
    reply(&mut session, taken, Ok(Reply::Empty));
    assert!(!ops(&session).restoring());
    assert_eq!(session.draft(THREAD).unwrap().text, "Queued\n\ntyped");

    // An edit from a message settles in the draft even if the user left meanwhile.
    edit_now(&mut session, "u2").unwrap();
    let (edit, _) = request(&sent(&mut session), "threads.rollback");
    session.close_thread();
    sent(&mut session);
    reply(&mut session, edit, Ok(Reply::Empty));
    assert_eq!(
        session.draft(THREAD).unwrap().text,
        "Second\n\nQueued\n\ntyped"
    );
    assert!(sent(&mut session).is_empty(), "nothing reloads off screen");
}

#[test]
fn settling_before_a_disconnect_puts_unanswered_edits_back_into_the_drafts() {
    // The host carried out the edit, but its answer never reached the phone.
    let mut session = viewing(history());
    session.set_draft_text(THREAD, "typed");
    edit_now(&mut session, "u2").unwrap();
    request(&sent(&mut session), "threads.rollback");
    session.settle_unanswered();
    assert!(sent(&mut session).is_empty(), "nothing is sent again");
    assert_eq!(session.draft(THREAD).unwrap().text, "Second\n\ntyped");
    assert_eq!(notices(&mut session)[0].0, NoticeKind::Info);
    assert!(!ops(&session).restoring());
    // A reconnect starts a new session from the drafts saved then, without resending.
    let saved = session.export_drafts();
    let mut again = Session::new("device-1");
    again.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    again.import_drafts(saved);
    assert_eq!(again.draft(THREAD).unwrap().text, "Second\n\ntyped");
    let methods_now = methods(&sent(&mut again))
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    assert!(
        !methods_now.iter().any(|method| [
            "threads.send",
            "threads.rollback",
            "threads.editQueued"
        ]
        .contains(&method.as_str())),
        "{methods_now:?}"
    );

    // The same for a queued message taken back.
    let mut session = viewing(history());
    with_queue(&mut session, vec![queued("q1", with_images("Queued", 1))]);
    session.edit_queued("q1").unwrap();
    request(&sent(&mut session), "threads.editQueued");
    session.settle_unanswered();
    let draft = session.draft(THREAD).unwrap();
    assert_eq!((draft.text.as_str(), draft.images.len()), ("Queued", 1));
    assert!(session.export_drafts().contains_key(THREAD));
    assert_eq!(notices(&mut session)[0].0, NoticeKind::Info);
}

/// Nothing is taken out of the conversation while the saved drafts cannot be read: the
/// message could not be put back next to them.
#[test]
fn no_message_is_taken_back_while_the_drafts_are_held() {
    let mut session = viewing(history());
    with_queue(&mut session, vec![queued("q1", text("Queued"))]);
    session.hold_drafts();
    assert_eq!(session.edit_queued("q1"), Err(Refusal::DraftsUnread));
    assert_eq!(session.ask_edit("u2"), Err(Refusal::DraftsUnread));
    assert!(sent(&mut session).is_empty());
}

/// The request that takes a message out of the conversation waits until the message is saved
/// on its way back; when that save fails it is never sent and the message stays where it was.
#[test]
fn a_message_is_saved_on_its_way_back_before_the_host_takes_it_out() {
    let mut session = viewing(history());
    session.set_draft_text(THREAD, "typed");
    edit_now(&mut session, "u2").unwrap();
    assert!(session.has_new_takebacks());
    assert!(!session.has_new_submits());
    // The drafts to save hold the message beside what was typed.
    let saved = session.export_drafts();
    let draft = &saved[THREAD];
    assert_eq!(draft.text, "typed");
    assert_eq!(draft.returning.len(), 1);
    assert_eq!(draft.returning[0].text, "Second");
    // The save failed: nothing leaves, nothing waits, and the message stays in the conversation.
    assert_eq!(session.withdraw_new_takebacks("the disk is full"), 1);
    assert!(!session.has_new_takebacks());
    assert!(sent(&mut session).is_empty());
    let draft = session.draft(THREAD).unwrap();
    assert_eq!(draft.text, "typed");
    assert!(draft.returning.is_empty());
    assert!(!ops(&session).restoring());
    let (kind, text) = notices(&mut session).pop().unwrap();
    assert_eq!(kind, NoticeKind::Error);
    assert!(text.contains("the disk is full"), "{text}");
    // Saved this time, it leaves, and its answer brings the message back once.
    edit_now(&mut session, "u2").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.rollback");
    assert!(!session.has_new_takebacks(), "it left the outbox");
    reply(&mut session, id, Ok(Reply::Empty));
    let draft = session.draft(THREAD).unwrap();
    assert_eq!(draft.text, "Second\n\ntyped");
    assert!(draft.returning.is_empty());

    // The same for a queued message taken back, whose queue row unlocks at once.
    let mut session = viewing(history());
    with_queue(&mut session, vec![queued("q1", with_images("Queued", 1))]);
    session.edit_queued("q1").unwrap();
    assert!(session.has_new_takebacks());
    assert_eq!(session.returning_images(THREAD), 1);
    assert_eq!(session.withdraw_new_takebacks("no room"), 1);
    assert!(sent(&mut session).is_empty());
    assert!(!session.thread.as_ref().unwrap().is_queue_busy("q1"));
    assert_eq!(session.returning_images(THREAD), 0);
    assert!(session.export_drafts().is_empty());
    // A refusal from the host keeps the message out of the draft too.
    session.edit_queued("q1").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.editQueued");
    reply(&mut session, id, Err(rpc_error(ErrorCode::NotFound)));
    assert!(session.export_drafts().is_empty());
}

/// The host took the message out, then the answer and the app were both lost: the drafts saved
/// before the request left put it back after the restart, once, and nothing is sent again.
#[test]
fn a_message_on_its_way_back_returns_after_a_restart_that_lost_its_answer() {
    let restart = |saved| {
        let mut again = Session::new("device-1");
        again.on_net(NetEvent::Ready {
            info: info(),
            device_id: None,
        });
        again.import_drafts(saved);
        again
    };
    let mut session = viewing(history());
    session.set_draft_text(THREAD, "typed");
    edit_now(&mut session, "u2").unwrap();
    let saved = session.export_drafts();
    request(&sent(&mut session), "threads.rollback");
    let check = |session: &mut Session| {
        notices(session)
            .into_iter()
            .filter(|(kind, text)| *kind == NoticeKind::Info && text.contains("查看会话"))
            .count()
    };
    let mut again = restart(saved);
    let draft = again.draft(THREAD).unwrap();
    assert_eq!(draft.text, "Second\n\ntyped");
    assert!(draft.returning.is_empty());
    assert_eq!(check(&mut again), 1);
    let methods_now = methods(&sent(&mut again))
        .into_iter()
        .map(str::to_owned)
        .collect::<Vec<_>>();
    assert!(
        !methods_now.iter().any(|method| [
            "threads.send",
            "threads.rollback",
            "threads.editQueued"
        ]
        .contains(&method.as_str())),
        "{methods_now:?}"
    );
    // Saved again, the message is part of the draft and comes back no second time.
    let mut third = restart(again.export_drafts());
    assert_eq!(third.draft(THREAD).unwrap().text, "Second\n\ntyped");
    assert_eq!(check(&mut third), 0);

    // A queued message comes back with its picture.
    let mut session = viewing(history());
    with_queue(&mut session, vec![queued("q1", with_images("Queued", 1))]);
    session.edit_queued("q1").unwrap();
    let saved = session.export_drafts();
    assert_eq!(saved[THREAD].returning[0].images.len(), 1);
    let mut again = restart(saved);
    let draft = again.draft(THREAD).unwrap();
    assert_eq!((draft.text.as_str(), draft.images.len()), ("Queued", 1));
    assert_eq!(check(&mut again), 1);
}
