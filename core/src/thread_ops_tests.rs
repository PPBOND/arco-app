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
    session::{Draft, NoticeKind, Refusal, SendMode, Session},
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
        version: None,
        auth: AgentAuth {
            state: AuthState::Ok,
            methods: Vec::new(),
            account: None,
            provider: None,
            endpoint: None,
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
        .map(|outgoing| {
            let frame: Value = serde_json::from_str(&outgoing.text).unwrap();
            (
                outgoing.id,
                frame["method"].as_str().unwrap().to_owned(),
                frame["params"].clone(),
            )
        })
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
    assert_eq!(session.edit_from("u3"), Err(Refusal::Unsupported));
    session.edit_from("u2").unwrap();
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
    session.edit_from("u1").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.rollback");
    reply(&mut session, id, Err(rpc_error(ErrorCode::BadRequest)));
    assert!(
        session
            .draft(THREAD)
            .is_none_or(|draft| draft.text.is_empty())
    );
    assert_eq!(notices(&mut session)[0].0, NoticeKind::Error);
    session.edit_from("u1").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.rollback");
    reply(&mut session, id, Err(Failure::Disconnected));
    assert_eq!(session.draft(THREAD).unwrap().text, "First");

    let running = &mut viewing_with(
        capabilities(),
        history(),
        summary(THREAD, ThreadStatus::Running),
        false,
    );
    assert_eq!(running.edit_from("u2"), Err(Refusal::Running));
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
            },
        ),
        end("e1", 2, "t1"),
    ]);
    session.edit_from("u1").unwrap();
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

fn preview(can_rewind: bool, skipped_links: u64) -> RewindFilesResult {
    RewindFilesResult {
        can_rewind,
        dry_run: true,
        error: (!can_rewind).then(|| "No checkpoint".into()),
        files_changed: vec!["src/a.rs".into()],
        insertions: Some(3),
        deletions: Some(1),
        skipped_links,
    }
}

#[test]
fn file_rewind_checks_first_and_reports_how_it_ended() {
    let mut session = viewing(history());
    session.begin_rewind("u2").unwrap();
    assert_eq!(
        ops(&session).rewind.as_ref().unwrap().phase,
        RewindPhase::Checking
    );
    assert_eq!(session.confirm_rewind(), Err(Refusal::Busy));
    let (id, params) = request(&sent(&mut session), "threads.rewindFiles");
    assert_eq!(
        params,
        json!({"threadId": THREAD, "userMessageId": "u2", "dryRun": true, "displaysSkippedLinks": true})
    );
    reply(&mut session, id, Ok(Reply::RewindFiles(preview(true, 0))));
    assert_eq!(
        ops(&session).rewind.as_ref().unwrap().phase,
        RewindPhase::Ready(Some(preview(true, 0)))
    );
    session.confirm_rewind().unwrap();
    let (id, params) = request(&sent(&mut session), "threads.rewindFiles");
    assert_eq!(params["dryRun"], false);
    reply(&mut session, id, Ok(Reply::RewindFiles(preview(true, 2))));
    assert_eq!(
        ops(&session).rewind.as_ref().unwrap().phase,
        RewindPhase::Skipped(2)
    );

    // Done: the dialog closes and says so.
    session.begin_rewind("u1").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.rewindFiles");
    reply(&mut session, id, Ok(Reply::RewindFiles(preview(true, 0))));
    session.confirm_rewind().unwrap();
    let (id, _) = request(&sent(&mut session), "threads.rewindFiles");
    reply(&mut session, id, Ok(Reply::RewindFiles(preview(true, 0))));
    assert!(ops(&session).rewind.is_none());
    assert!(
        notices(&mut session)
            .iter()
            .any(|(_, text)| text == "文件已恢复")
    );

    // No checkpoint: nothing to confirm.
    session.begin_rewind("u1").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.rewindFiles");
    reply(&mut session, id, Ok(Reply::RewindFiles(preview(false, 0))));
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
fn side_questions_keep_their_answers_beside_the_conversation() {
    let mut session = viewing_with(
        capabilities(),
        history(),
        summary(THREAD, ThreadStatus::Running),
        false,
    );
    // A running turn is no obstacle.
    assert_eq!(session.ask_side("  "), Err(Refusal::Empty));
    session.ask_side(" Why? ").unwrap();
    session.ask_side("And?").unwrap();
    let requests = sent(&mut session);
    assert_eq!(
        requests[0].2,
        json!({"threadId": THREAD, "question": "Why?"})
    );
    reply(
        &mut session,
        requests[1].0,
        Err(rpc_error(ErrorCode::BadRequest)),
    );
    reply(
        &mut session,
        requests[0].0,
        Ok(Reply::SideAnswer(ThreadSideQuestionResult {
            answer: "Because.".into(),
        })),
    );
    let entries = &ops(&session).side.entries;
    assert_eq!(entries[0].question, "Why?");
    assert_eq!(entries[0].answer, Some(Ok("Because.".into())));
    assert!(matches!(entries[1].answer, Some(Err(_))));

    // A cleared panel drops a late answer.
    session.ask_side("Late?").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.sideQuestion");
    session.clear_side();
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
    // The text typed meanwhile is searched next.
    let (id, params) = request(&sent(&mut session), "threads.find");
    assert_eq!(params["query"], "First");
    let find = ops(&session).find.as_ref().unwrap();
    assert_eq!((find.matched.as_str(), find.matches.len()), ("Fir", 1));
    assert!(find.searching());
    reply(
        &mut session,
        id,
        Ok(Reply::Find(ThreadFindResult {
            matches: vec![found("u1", 1)],
        })),
    );
    assert!(!ops(&session).find.as_ref().unwrap().searching());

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
        content,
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
    let text = |text: &str| vec![ContentBlock::Text { text: text.into() }];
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

    // Gone from the queue already: nothing comes back.
    session.set_draft_text(THREAD, "");
    session.edit_queued("q1").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.editQueued");
    reply(&mut session, id, Err(rpc_error(ErrorCode::NotFound)));
    assert_eq!(session.draft(THREAD).unwrap().text, "");
    assert_eq!(
        notices(&mut session).last().unwrap().1,
        Refusal::NotQueued.to_string()
    );
    // A lost answer keeps the text in the composer and says to check.
    session.edit_queued("q1").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.editQueued");
    reply(&mut session, id, Err(Failure::Disconnected));
    assert_eq!(session.draft(THREAD).unwrap().text, "Queued");
    assert_eq!(notices(&mut session).last().unwrap().0, NoticeKind::Info);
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
}

#[test]
fn a_failure_on_screen_is_acknowledged_once() {
    let mut failed = summary(THREAD, ThreadStatus::Error);
    failed.unseen_failure_id = Some("failure-1".into());
    let mut session = Session::new("device-1");
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    session.agents = vec![agent(capabilities())];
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
    let (id, params) = request(&sent(&mut session), "threads.acknowledgeFailure");
    assert_eq!(
        params,
        json!({"threadId": THREAD, "failureId": "failure-1"})
    );
    // Further events do not ask again.
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
        threads: vec![failed.clone()],
    })));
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
    let mut hidden = Session::new("device-1");
    hidden.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    hidden.set_visible(false);
    hidden.open_thread(THREAD);
    let (open, _) = request(&sent(&mut hidden), "threads.open");
    reply(
        &mut hidden,
        open,
        Ok(Reply::ThreadOpen(Box::new(snapshot(
            history(),
            failed.clone(),
            false,
        )))),
    );
    assert!(!methods(&sent(&mut hidden)).contains(&"threads.acknowledgeFailure"));
    hidden.set_visible(true);
    let upsert = |session: &mut Session| {
        session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
            threads: vec![failed.clone()],
        })));
    };
    upsert(&mut hidden);
    let (id, _) = request(&sent(&mut hidden), "threads.acknowledgeFailure");
    reply(&mut hidden, id, Err(Failure::NotSent));
    upsert(&mut hidden);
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
    session.edit_from("u2").unwrap();
    let (id, _) = request(&sent(&mut session), "threads.rollback");
    reply(&mut session, id, Err(rpc_error(ErrorCode::Busy)));
    assert_eq!(session.draft(THREAD).unwrap().text, "mine");
}
