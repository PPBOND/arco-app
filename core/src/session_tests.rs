//! State tests driven by the frames the host sends. Nothing here opens a socket.

use std::collections::BTreeMap;

use arco_proto::{
    AgentAuth, AgentCapabilities, AgentInfo, AgentKind, AuthState, ConfigCategory, ConfigChoice,
    ConfigOption, ContentBlock, InteractionRequest, Item, ItemKind, PermissionOption,
    PermissionOptionKind, Question, QuestionChoice, QueuedMessage, RequestBody, RequestResolution,
    ThreadEvent, ThreadSource, ThreadStatus, ThreadSummary, ThreadUsage,
    rpc::{
        AgentOptionsResult, AgentsResult, AppInfo, ErrorCode, OptionsResult, ServerEvent,
        ThreadItemsResult, ThreadOpenResult, ThreadResult, ThreadsListResult,
    },
};
use serde_json::Value;

use super::*;
use crate::{net::NetEvent, rpc::Failure, timeline::tests::message};

fn info() -> AppInfo {
    AppInfo {
        relay_actions_v1: false,
        version: "1.1.3".into(),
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

fn summary(id: &str, cwd: &str, status: ThreadStatus) -> ThreadSummary {
    ThreadSummary {
        id: id.into(),
        agent_id: "fake".into(),
        native_id: id.into(),
        title: id.into(),
        preview: None,
        cwd: Some(cwd.into()),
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

pub(super) fn snapshot(id: &str, items: Vec<Item>, seq: u64, has_more: bool) -> ThreadOpenResult {
    ThreadOpenResult {
        thread: summary(id, "/work", ThreadStatus::Idle),
        items,
        pending_requests: Vec::new(),
        has_more,
        seq,
        options: vec![model_option("native", false)],
        commands: Vec::new(),
        usage: ThreadUsage::default(),
        queue: Vec::new(),
    }
}

fn model_option(current: &str, danger_choice: bool) -> ConfigOption {
    ConfigOption {
        id: "model".into(),
        name: "Model".into(),
        description: None,
        category: ConfigCategory::Model,
        current_value: current.into(),
        choices: ["native", "chosen", "bypass"]
            .into_iter()
            .map(|value| ConfigChoice {
                value: value.into(),
                name: value.into(),
                description: None,
                group: None,
                danger: danger_choice && value == "bypass",
            })
            .collect(),
    }
}

fn agent(id: &str, auth: AuthState) -> AgentInfo {
    AgentInfo {
        id: id.into(),
        name: id.into(),
        kind: AgentKind::Acp,
        installed: true,
        path: None,
        folder: None,
        version: None,
        auth: AgentAuth {
            state: auth,
            methods: Vec::new(),
            account: None,
            provider: None,
            endpoint: None,
            can_sign_out: false,
            email: None,
            services: Vec::new(),
        },
        capabilities: AgentCapabilities::default(),
        error: None,
        rate_limits: Vec::new(),
        rate_limits_updated_at: None,
        rate_limits_source: None,
        rate_limits_external: false,
    }
}

fn permission(id: &str, ordinal: u64) -> Item {
    Item {
        id: format!("item-{id}"),
        ordinal,
        ts: None,
        turn_id: None,
        kind: ItemKind::Request(InteractionRequest {
            request_id: id.into(),
            call_id: None,
            title: "Run tests?".into(),
            detail: None,
            body: RequestBody::Permission {
                options: vec![
                    PermissionOption {
                        id: "allow".into(),
                        label: "Allow once".into(),
                        kind: PermissionOptionKind::AllowOnce,
                    },
                    PermissionOption {
                        id: "deny".into(),
                        label: "Deny".into(),
                        kind: PermissionOptionKind::RejectOnce,
                    },
                ],
            },
            resolution: None,
        }),
    }
}

/// Parsed requests: (id, method, params).
pub(super) fn sent(session: &mut Session) -> Vec<(u64, String, Value)> {
    session
        .take_outbox()
        .into_iter()
        .map(|outgoing| (outgoing.id, outgoing.method, outgoing.params))
        .collect()
}

pub(super) fn find(requests: &[(u64, String, Value)], method: &str) -> (u64, Value) {
    let (id, _, params) = requests
        .iter()
        .find(|(_, name, _)| name == method)
        .unwrap_or_else(|| panic!("{method} not sent in {requests:?}"));
    (*id, params.clone())
}

pub(super) fn reply(session: &mut Session, id: u64, result: Result<Reply, Failure>) {
    session.on_net(NetEvent::Reply { id, result });
}

pub(super) fn rpc_error(code: ErrorCode) -> Failure {
    Failure::Rpc {
        code,
        message: format!("{code:?}"),
    }
}

pub(super) fn event(session: &mut Session, thread_id: &str, seq: u64, event: ThreadEvent) {
    session.on_net(NetEvent::Event(Box::new(ServerEvent::Thread {
        thread_id: thread_id.into(),
        seq,
        event,
    })));
}

pub(super) fn ready() -> Session {
    let mut session = Session::new("device-1");
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    session
}

/// A connected session showing `thread_id` with `items` at `seq`.
pub(super) fn viewing(thread_id: &str, items: Vec<Item>, seq: u64) -> Session {
    let mut session = ready();
    sent(&mut session);
    session.open_thread(thread_id);
    let (id, _) = find(&sent(&mut session), "threads.open");
    reply(
        &mut session,
        id,
        Ok(Reply::ThreadOpen(Box::new(snapshot(
            thread_id, items, seq, false,
        )))),
    );
    session
}

#[test]
fn ready_reports_presence_and_loads_lists() {
    let mut session = ready();
    let requests = sent(&mut session);
    let methods: Vec<_> = requests
        .iter()
        .map(|(_, method, _)| method.as_str())
        .collect();
    assert_eq!(
        methods,
        [
            "app.presence",
            "agents.list",
            "projects.list",
            "threads.active",
            "threads.list",
            "threads.list"
        ]
    );
    // The second list is the home's: every project's newest conversations.
    assert!(requests[5].2["projectPath"].is_null());
    assert_eq!(requests[5].2["limit"], RECENT_PAGE);
    assert_eq!(requests[0].2, serde_json::json!({"visible": true}));
    assert_eq!(requests[4].2["includeChildren"], false);
    let (list, _) = find(&requests, "threads.list");
    reply(
        &mut session,
        list,
        Ok(Reply::ThreadsList(ThreadsListResult {
            threads: vec![summary("fake:a", "/work", ThreadStatus::Idle)],
            next_cursor: Some("next".into()),
        })),
    );
    assert_eq!(session.list.threads.len(), 1);
    session.more_threads();
    let (_, params) = find(&sent(&mut session), "threads.list");
    assert_eq!(params["cursor"], "next");
}

#[test]
fn actions_need_a_connection() {
    let mut session = Session::new("device-1");
    session.open_thread("fake:a");
    assert!(sent(&mut session).is_empty());
    assert_eq!(session.send(), Err(Refusal::Offline));
    assert_eq!(session.interrupt(), Err(Refusal::Offline));
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    let requests = sent(&mut session);
    assert_eq!(find(&requests, "threads.open").1["threadId"], "fake:a");
}

#[test]
fn late_snapshots_of_a_thread_left_behind_are_dropped_and_unsubscribed() {
    let mut session = ready();
    sent(&mut session);
    session.open_thread("fake:a");
    let (first, _) = find(&sent(&mut session), "threads.open");
    session.open_thread("fake:b");
    let requests = sent(&mut session);
    assert_eq!(find(&requests, "threads.close").1["threadId"], "fake:a");
    let (second, _) = find(&requests, "threads.open");
    reply(
        &mut session,
        first,
        Ok(Reply::ThreadOpen(Box::new(snapshot(
            "fake:a",
            vec![message("x", 1, "A")],
            3,
            false,
        )))),
    );
    assert!(session.thread.as_ref().unwrap().timeline.is_none());
    assert_eq!(
        find(&sent(&mut session), "threads.close").1["threadId"],
        "fake:a"
    );
    reply(
        &mut session,
        second,
        Ok(Reply::ThreadOpen(Box::new(snapshot(
            "fake:b",
            vec![message("y", 1, "B")],
            7,
            false,
        )))),
    );
    let thread = session.thread.as_ref().unwrap();
    assert_eq!(thread.id, "fake:b");
    assert_eq!(thread.timeline.as_ref().unwrap().seq(), 7);
}

#[test]
fn a_seq_gap_reopens_and_the_new_snapshot_replaces_the_copy() {
    let mut session = viewing("fake:a", vec![message("m", 1, "Hello")], 5);
    let delta = |text: &str| ThreadEvent::TextDelta {
        item_id: "m".into(),
        delta: text.into(),
    };
    event(&mut session, "fake:a", 6, delta(" there"));
    event(&mut session, "fake:other", 9, delta(" ignored"));
    assert!(sent(&mut session).is_empty());
    event(&mut session, "fake:a", 8, delta(" lost"));
    let (reopen, params) = find(&sent(&mut session), "threads.open");
    assert_eq!(params["deferTerminalOutput"], true);
    assert!(session.thread.as_ref().unwrap().loading);
    // A second gap while the reopen is in flight does not open again.
    event(&mut session, "fake:a", 10, delta(" more"));
    assert!(sent(&mut session).is_empty());
    reply(
        &mut session,
        reopen,
        Ok(Reply::ThreadOpen(Box::new(snapshot(
            "fake:a",
            vec![message("m", 1, "Hello there, all")],
            10,
            false,
        )))),
    );
    event(&mut session, "fake:a", 10, delta(" duplicate"));
    event(&mut session, "fake:a", 11, delta("!"));
    let timeline = session.thread.as_ref().unwrap().timeline.as_ref().unwrap();
    let ItemKind::AgentMessage { text, .. } = &timeline.items()[0].kind else {
        panic!("message expected");
    };
    assert_eq!(text, "Hello there, all!");
}

#[test]
fn older_pages_carry_the_snapshot_seq_and_history_changes_reopen() {
    let mut session = ready();
    sent(&mut session);
    session.open_thread("fake:a");
    let (open, _) = find(&sent(&mut session), "threads.open");
    reply(
        &mut session,
        open,
        Ok(Reply::ThreadOpen(Box::new(snapshot(
            "fake:a",
            vec![message("c", 30, ""), message("d", 40, "")],
            12,
            true,
        )))),
    );
    session.load_older();
    let (older, params) = find(&sent(&mut session), "threads.items");
    assert_eq!(params["before"], 30);
    assert_eq!(params["snapshotSeq"], 12);
    session.load_older();
    assert!(sent(&mut session).is_empty(), "one older page at a time");
    reply(
        &mut session,
        older,
        Ok(Reply::ThreadItems(ThreadItemsResult {
            items: vec![message("a", 10, ""), message("b", 20, "")],
            has_more: true,
            seq: None,
        })),
    );
    let thread = session.thread.as_mut().unwrap();
    assert_eq!(thread.prepended, 2);
    assert_eq!(thread.timeline.as_ref().unwrap().items().len(), 4);
    session.load_older();
    let (older, params) = find(&sent(&mut session), "threads.items");
    assert_eq!(params["before"], 10);
    reply(
        &mut session,
        older,
        Err(rpc_error(ErrorCode::HistoryChanged)),
    );
    assert_eq!(
        find(&sent(&mut session), "threads.open").1["threadId"],
        "fake:a"
    );
}

#[test]
fn a_lost_send_is_checked_with_recover_only_and_never_resent() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    session.set_draft_text("fake:a", "Ship it");
    session.send().unwrap();
    let (id, params) = find(&sent(&mut session), "threads.send");
    let message_id = params["clientMessageId"].as_str().unwrap().to_owned();
    assert_eq!(message_id.len(), 32);
    assert!(params.get("recoverOnly").is_none());
    assert_eq!(
        params["content"],
        serde_json::json!([{"type": "text", "text": "Ship it"}])
    );
    // The connection thread fails the in-flight request before reporting the drop.
    reply(&mut session, id, Err(Failure::Disconnected));
    session.on_net(NetEvent::Offline {
        reason: "gone".into(),
        retry_in: std::time::Duration::from_secs(1),
    });
    let attempt = session.draft("fake:a").unwrap().attempt.as_ref().unwrap();
    assert_eq!(
        (attempt.text.as_str(), attempt.delivery),
        ("Ship it", Delivery::Unconfirmed)
    );
    session.set_draft_text("fake:a", "written while unconfirmed");
    assert_eq!(session.send(), Err(Refusal::Offline));

    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    let requests = sent(&mut session);
    let sends: Vec<_> = requests
        .iter()
        .filter(|(_, method, _)| method == "threads.send")
        .collect();
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0].2["recoverOnly"], true);
    assert_eq!(sends[0].2["clientMessageId"], message_id.as_str());
    assert_eq!(sends[0].2["content"], serde_json::json!([]), "a check carries nothing");
    find(&requests, "threads.open");
    reply(&mut session, sends[0].0, Ok(Reply::Empty));
    let draft = session.draft("fake:a").unwrap();
    assert_eq!(
        (draft.text.as_str(), draft.attempt.is_none()),
        ("written while unconfirmed", true)
    );
}

/// A message leaves the composer when it is sent. However long the host takes to confirm it, and
/// whatever comes of it, the next one can be written: a picture over a slow link once locked the
/// composer for good.
#[test]
fn the_composer_is_free_while_a_message_is_on_its_way() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    let writes = |session: &mut Session, text: &str| {
        let shown = session.draft("fake:a").map_or(String::new(), |draft| draft.text.clone());
        assert!(session.edit_draft_text("fake:a", &shown, text), "{text}");
        session.attach_image("fake:a", "image/png", b"two").unwrap();
        let draft = session.draft("fake:a").unwrap().clone();
        assert_eq!((draft.text.as_str(), draft.images.len()), (text, 1));
        session.detach_image("fake:a", &draft.images[0].id);
        let sent = draft.attempt.unwrap();
        assert_eq!((sent.text.as_str(), sent.images.len()), ("Look", 1));
        sent.delivery
    };
    session.set_draft_text("fake:a", "Look");
    session.attach_image("fake:a", "image/png", b"one").unwrap();
    session.send().unwrap();
    assert!(session.draft("fake:a").unwrap().is_blank());
    let (id, params) = find(&sent(&mut session), "threads.send");
    assert_eq!(params["content"][1]["data"], BASE64_STANDARD.encode("one"));
    assert_eq!(writes(&mut session, "a"), Delivery::Sending);
    assert_eq!(session.send(), Err(Refusal::Busy), "one after the other");
    reply(&mut session, id, Err(Failure::Disconnected));
    assert_eq!(writes(&mut session, "ab"), Delivery::Unconfirmed);
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    assert_eq!(writes(&mut session, "abc"), Delivery::Checking);
    let requests = sent(&mut session);
    let (open, _) = find(&requests, "threads.open");
    let fresh = snapshot("fake:a", Vec::new(), 1, false);
    reply(&mut session, open, Ok(Reply::ThreadOpen(Box::new(fresh))));
    let (check, params) = find(&requests, "threads.send");
    assert_eq!(params["content"], serde_json::json!([]), "the picture does not go up again");
    reply(&mut session, check, Err(rpc_error(ErrorCode::DeliveryUnknown)));
    assert_eq!(writes(&mut session, "abcd"), Delivery::Unknown);
    assert_eq!(session.send(), Err(Refusal::Unsettled));
    // The next one goes once the user has seen to the first.
    session.forget_sent("fake:a").unwrap();
    session.send().unwrap();
    let (id, params) = find(&sent(&mut session), "threads.send");
    assert_eq!(params["content"], serde_json::json!([{"type": "text", "text": "abcd"}]));
    reply(&mut session, id, Ok(Reply::Empty));
    assert_eq!(session.draft("fake:a"), None);
}

/// A message the host did not take never pushes into what the user is writing. It waits until
/// the user sends it again, takes it back or drops it.
#[test]
fn a_refused_message_waits_beside_the_one_being_written() {
    let refused = |typed: &str| {
        let mut session = viewing("fake:a", Vec::new(), 1);
        session.set_draft_text("fake:a", "First @a.rs ");
        session.attach_file("fake:a", "a.rs");
        session.attach_image("fake:a", "image/png", b"one").unwrap();
        session.send().unwrap();
        let (id, _) = find(&sent(&mut session), "threads.send");
        assert_eq!(session.take_back_sent("fake:a"), Err(Refusal::Busy));
        assert_eq!(session.forget_sent("fake:a"), Err(Refusal::Busy));
        session.set_draft_text("fake:a", typed);
        reply(&mut session, id, Err(rpc_error(ErrorCode::BadRequest)));
        session
    };
    // Nothing written since: it is back as it was.
    let session = refused("");
    let draft = session.draft("fake:a").unwrap();
    assert_eq!(
        (draft.text.as_str(), draft.files.len(), draft.images.len(), draft.attempt.is_none()),
        ("First @a.rs ", 1, 1, true)
    );

    let mut session = refused("Second");
    let draft = session.draft("fake:a").unwrap();
    let waiting = draft.attempt.as_ref().unwrap();
    assert_eq!(
        (draft.text.as_str(), waiting.text.as_str(), waiting.delivery),
        ("Second", "First @a.rs ", Delivery::NotSent)
    );
    assert_eq!(session.send(), Err(Refusal::Unsettled));
    // It has no way back while its picture has no room, and loses nothing.
    for _ in 0..MAX_IMAGES {
        session.attach_image("fake:a", "image/png", b"more").unwrap();
    }
    assert_eq!(session.take_back_sent("fake:a"), Err(Refusal::NoImageRoom));
    let extra = session.draft("fake:a").unwrap().images[0].id.clone();
    session.detach_image("fake:a", &extra);
    session.take_back_sent("fake:a").unwrap();
    let draft = session.draft("fake:a").unwrap();
    assert_eq!(
        (draft.text.as_str(), draft.files.len(), draft.images.len(), draft.attempt.is_none()),
        ("First @a.rs \n\nSecond", 1, MAX_IMAGES, true)
    );
    assert_eq!(session.take_back_sent("fake:a"), Err(Refusal::Empty));

    // Sent again it is a new message with the same content.
    let mut session = refused("Second");
    session.resend("fake:a").unwrap();
    let (id, params) = find(&sent(&mut session), "threads.send");
    assert_eq!(params["content"][0]["text"], "First @a.rs ");
    assert_eq!(params["content"].as_array().unwrap().len(), 3);
    assert!(params.get("recoverOnly").is_none());
    reply(&mut session, id, Ok(Reply::Empty));
    assert_eq!(session.draft("fake:a").unwrap().text, "Second");
}

#[test]
fn unknown_delivery_keeps_the_text_until_the_user_sends_it_as_new() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    session.set_draft_text("fake:a", "Retry me");
    session.send().unwrap();
    let (first, params) = find(&sent(&mut session), "threads.send");
    let message_id = params["clientMessageId"].clone();
    reply(
        &mut session,
        first,
        Err(rpc_error(ErrorCode::DeliveryUnknown)),
    );
    let (check, params) = find(&sent(&mut session), "threads.send");
    assert_eq!(params["recoverOnly"], true);
    assert_eq!(params["clientMessageId"], message_id);
    reply(
        &mut session,
        check,
        Err(rpc_error(ErrorCode::DeliveryUnknown)),
    );
    let attempt = session.draft("fake:a").unwrap().attempt.clone().unwrap();
    assert_eq!(attempt.delivery, Delivery::Unknown);
    assert!(
        session
            .take_notices()
            .iter()
            .any(|notice| notice.kind == NoticeKind::Error)
    );
    assert_eq!(session.send(), Err(Refusal::Unsettled));
    assert!(sent(&mut session).is_empty());

    session.resend("fake:a").unwrap();
    let attempt = session.draft("fake:a").unwrap().attempt.as_ref().unwrap();
    assert_eq!((attempt.text.as_str(), attempt.delivery), ("Retry me", Delivery::Sending));
    let (_, params) = find(&sent(&mut session), "threads.send");
    assert_ne!(params["clientMessageId"], message_id);
    assert!(params.get("recoverOnly").is_none());
    assert_eq!(params["threadId"], "fake:a");
    assert_eq!(
        params["content"],
        serde_json::json!([{"type": "text", "text": "Retry me"}])
    );
}

#[test]
fn a_definite_refusal_releases_the_draft() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    session.set_draft_text("fake:a", "Hello");
    session.send().unwrap();
    let (id, _) = find(&sent(&mut session), "threads.send");
    reply(&mut session, id, Err(rpc_error(ErrorCode::NotResumable)));
    let draft = session.draft("fake:a").unwrap();
    assert_eq!(
        (draft.text.as_str(), draft.attempt.is_none()),
        ("Hello", true)
    );
    session.set_draft_text("fake:a", "");
    assert_eq!(session.send(), Err(Refusal::Empty));
}

#[test]
fn approvals_only_answer_pending_requests_with_their_own_options() {
    let mut session = viewing("fake:a", vec![permission("perm", 1)], 1);
    let selected = |option: &str| RequestResolution::Selected {
        option_id: option.into(),
    };
    assert_eq!(
        session.respond("perm", selected("rm-rf")),
        Err(Refusal::UnknownOption)
    );
    assert_eq!(
        session.respond("other", selected("allow")),
        Err(Refusal::NotPending)
    );
    session.respond("perm", selected("allow")).unwrap();
    let (id, params) = find(&sent(&mut session), "threads.respond");
    assert_eq!(
        params,
        serde_json::json!({
            "threadId": "fake:a",
            "requestId": "perm",
            "resolution": {"type": "selected", "optionId": "allow"}
        })
    );
    assert_eq!(
        session.respond("perm", selected("deny")),
        Err(Refusal::Busy)
    );
    reply(&mut session, id, Err(Failure::Disconnected));
    assert!(session.thread.as_ref().unwrap().responding.is_empty());

    let mut resolved = permission("perm", 1);
    if let ItemKind::Request(request) = &mut resolved.kind {
        request.resolution = Some(selected("allow"));
    }
    event(
        &mut session,
        "fake:a",
        2,
        ThreadEvent::ItemUpdated { item: resolved },
    );
    assert_eq!(
        session.respond("perm", selected("allow")),
        Err(Refusal::NotPending)
    );
}

#[test]
fn questions_need_every_answer_from_the_offered_choices() {
    let question = |id: &str, multi: bool, free: bool| Question {
        optional: id == "note",
        id: id.into(),
        header: None,
        text: "Pick".into(),
        choices: vec![
            QuestionChoice {
                label: "Red".into(),
                description: None,
            },
            QuestionChoice {
                label: "Blue".into(),
                description: None,
            },
        ],
        multi_select: multi,
        allow_free_text: free,
    };
    let item = Item {
        id: "q".into(),
        ordinal: 1,
        ts: None,
        turn_id: None,
        kind: ItemKind::Request(InteractionRequest {
            request_id: "ask".into(),
            call_id: None,
            title: "Questions".into(),
            detail: None,
            body: RequestBody::Questions {
                questions: vec![
                    question("single", false, false),
                    question("multi", true, true),
                    question("note", false, true),
                ],
            },
            resolution: None,
        }),
    };
    let mut session = viewing("fake:a", vec![item], 1);
    let answers = |pairs: &[(&str, &[&str])]| RequestResolution::Answered {
        answers: pairs
            .iter()
            .map(|(id, values)| {
                (
                    (*id).to_owned(),
                    values.iter().map(|v| (*v).to_owned()).collect(),
                )
            })
            .collect::<BTreeMap<_, _>>(),
    };
    assert_eq!(
        session.respond("ask", answers(&[("single", &["Red"])])),
        Err(Refusal::Incomplete)
    );
    assert_eq!(
        session.respond(
            "ask",
            answers(&[("single", &["Red", "Blue"]), ("multi", &["Red"])])
        ),
        Err(Refusal::UnknownOption)
    );
    assert_eq!(
        session.respond(
            "ask",
            answers(&[("single", &["Green"]), ("multi", &["Red"])])
        ),
        Err(Refusal::UnknownOption)
    );
    assert_eq!(
        session.respond(
            "ask",
            answers(&[
                ("single", &["Red"]),
                ("ghost", &["Red"]),
                ("multi", &["Red"])
            ])
        ),
        Err(Refusal::UnknownOption)
    );
    session
        .respond(
            "ask",
            answers(&[("single", &["Blue"]), ("multi", &["Red", "Blue", "teal"])]),
        )
        .unwrap();
    let (_, params) = find(&sent(&mut session), "threads.respond");
    assert_eq!(params["resolution"]["type"], "answered");
    assert_eq!(
        params["resolution"]["answers"],
        serde_json::json!({"single": ["Blue"], "multi": ["Red", "Blue", "teal"]})
    );
}

#[test]
fn a_request_behind_the_first_page_is_loaded_with_its_page() {
    let mut session = ready();
    sent(&mut session);
    session.open_thread("fake:a");
    let (id, _) = find(&sent(&mut session), "threads.open");
    let mut opened = snapshot("fake:a", vec![message("m90", 90, "new")], 7, true);
    opened.pending_requests = vec![permission("req", 20)];
    reply(&mut session, id, Ok(Reply::ThreadOpen(Box::new(opened))));
    // It has no card until its page is here, and the pages follow the items alone.
    let shown = |session: &Session| {
        let timeline = session.thread.as_ref().unwrap().timeline.as_ref().unwrap();
        timeline.pending_request("req").is_some()
    };
    assert!(!shown(&session));
    let (id, params) = find(&sent(&mut session), "threads.items");
    assert_eq!(params["before"], 90);
    let page = |items, has_more| {
        Ok(Reply::ThreadItems(arco_proto::rpc::ThreadItemsResult {
            items,
            has_more,
            seq: None,
        }))
    };
    reply(&mut session, id, page(vec![message("m50", 50, "older")], true));
    let (id, params) = find(&sent(&mut session), "threads.items");
    assert_eq!(params["before"], 50);
    let older = vec![message("m10", 10, "oldest"), permission("req", 20)];
    reply(&mut session, id, page(older, true));
    assert!(shown(&session));
    assert!(sent(&mut session).is_empty());
}

#[test]
fn option_changes_confirm_danger_and_roll_back_on_failure() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    session.thread.as_mut().unwrap().options = vec![model_option("native", true)];
    assert_eq!(
        session.set_option("model", "bypass", false),
        Err(Refusal::NeedsConfirmation)
    );
    assert_eq!(
        session.set_option("model", "missing", true),
        Err(Refusal::UnknownOption)
    );
    session.set_option("model", "chosen", false).unwrap();
    assert_eq!(
        session.thread.as_ref().unwrap().options[0].current_value,
        "native"
    );
    assert_eq!(
        session.set_option("model", "native", false),
        Err(Refusal::Busy)
    );
    let (id, params) = find(&sent(&mut session), "threads.setOption");
    assert_eq!(params["value"], "chosen");
    reply(&mut session, id, Err(rpc_error(ErrorCode::Busy)));
    assert_eq!(
        session.thread.as_ref().unwrap().options[0].current_value,
        "native"
    );
    assert!(session.thread.as_ref().unwrap().option_change.is_none());

    session.set_option("model", "bypass", true).unwrap();
    let (id, _) = find(&sent(&mut session), "threads.setOption");
    reply(
        &mut session,
        id,
        Ok(Reply::Options(OptionsResult {
            options: vec![model_option("bypass", true)],
        })),
    );
    assert_eq!(
        session.thread.as_ref().unwrap().options[0].current_value,
        "bypass"
    );
}

#[test]
fn a_new_conversation_starts_once_and_opens() {
    let mut session = ready();
    let (agents, _) = find(&sent(&mut session), "agents.list");
    reply(
        &mut session,
        agents,
        Ok(Reply::Agents(AgentsResult {
            agents: vec![
                agent("signed-out", AuthState::Required),
                agent("fake", AuthState::Ok),
            ],
            sign_ins: Vec::new(),
        })),
    );
    session.begin_new_thread("/work");
    let (options, params) = find(&sent(&mut session), "agents.options");
    assert_eq!(params["agentId"], "fake");
    assert_eq!(params["cwd"], "/work");
    reply(
        &mut session,
        options,
        Ok(Reply::AgentOptions(AgentOptionsResult {
            options: vec![model_option("native", true)],
            commands: Vec::new(),
            needs_session: false,
        })),
    );
    assert_eq!(
        session.set_new_option("model", "bypass", false),
        Err(Refusal::NeedsConfirmation)
    );
    session.set_new_option("model", "chosen", false).unwrap();
    let (change, params) = find(&sent(&mut session), "agents.options");
    assert_eq!(session.start_thread(), Err(Refusal::Busy));
    reply(
        &mut session,
        change,
        Ok(Reply::AgentOptions(AgentOptionsResult {
            options: vec![model_option("chosen", true)],
            commands: Vec::new(),
            needs_session: false,
        })),
    );
    assert_eq!(params["selected"], serde_json::json!({"model": "chosen"}));
    assert_eq!(session.start_thread(), Err(Refusal::Empty));
    let key = new_thread_key("/work");
    assert_eq!(
        session.new_thread_draft_key().as_deref(),
        Some(key.as_str())
    );
    session.set_draft_text(&key, "Fix the bug");
    session.attach_file(&key, "src/lib.rs");
    assert_eq!(
        session.draft(&key).unwrap().text,
        "Fix the bug @src/lib.rs "
    );
    session.start_thread().unwrap();
    assert_eq!(session.start_thread(), Err(Refusal::Busy));
    let (start, params) = find(&sent(&mut session), "threads.start");
    assert_eq!(params["agentId"], "fake");
    assert_eq!(params["options"], serde_json::json!({"model": "chosen"}));
    assert_eq!(
        params["content"],
        serde_json::json!([
            {"type": "text", "text": "Fix the bug @src/lib.rs "},
            {"type": "file", "path": "src/lib.rs", "name": "lib.rs"}
        ])
    );
    reply(
        &mut session,
        start,
        Ok(Reply::Thread(ThreadResult {
            thread: summary("fake:live", "/work", ThreadStatus::Running),
        })),
    );
    assert_eq!(session.draft(&key), None);
    let started = session.take_started().unwrap();
    assert_eq!(
        (started.thread_id.as_str(), &started.key),
        ("fake:live", &key)
    );
    // Settling the receipt does not navigate; the form that started it opens it.
    assert!(session.thread.is_none());
    session.open_started(&started);
    assert_eq!(
        find(&sent(&mut session), "threads.open").1["threadId"],
        "fake:live"
    );
    assert!(session.thread.as_ref().unwrap().is_active());
}

#[test]
fn drafts_survive_a_restart_and_unresolved_receipts_are_checked() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    session.set_draft_text("fake:a", "Persist me");
    session.send().unwrap();
    session.set_draft_text("fake:b", "Just typed");
    let saved = serde_json::to_string(&session.export_drafts()).unwrap();
    assert!(saved.contains("\"delivery\":\"unconfirmed\""));

    let mut restarted = Session::new("device-1");
    restarted.import_drafts(serde_json::from_str(&saved).unwrap());
    assert!(sent(&mut restarted).is_empty());
    restarted.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    let requests = sent(&mut restarted);
    let (_, params) = find(&requests, "threads.send");
    assert_eq!(params["recoverOnly"], true);
    assert_eq!(restarted.draft("fake:b").unwrap().text, "Just typed");
}

#[test]
fn removed_threads_close_and_upserts_update_the_list() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    session.list = ThreadList {
        project: Some("/work".into()),
        loaded: true,
        ..Default::default()
    };
    let mut running = summary("fake:a", "/work", ThreadStatus::Running);
    running.updated_at = 9;
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
        threads: vec![
            running,
            summary("fake:elsewhere", "/other", ThreadStatus::Idle),
        ],
    })));
    assert_eq!(session.list.threads.len(), 1);
    assert!(session.thread.as_ref().unwrap().is_active());
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsRemoved {
        thread_ids: vec!["fake:a".into()],
    })));
    assert!(session.thread.is_none());
    assert!(session.list.threads.is_empty());
}

#[test]
fn the_round_trip_shows_in_whole_milliseconds_while_connected() {
    let mut session = Session::new("device-1");
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    assert_eq!(session.latency_ms(), None);
    let ready = session.controls_revision();
    session.on_net(NetEvent::Latency {
        round_trip: Duration::from_micros(41_600),
    });
    assert_eq!(session.latency_ms(), Some(42));
    assert!(session.controls_revision() > ready);
    // The same whole milliseconds change nothing on screen.
    let shown = session.revision();
    session.on_net(NetEvent::Latency {
        round_trip: Duration::from_micros(42_400),
    });
    assert_eq!(session.revision(), shown);
    session.on_net(NetEvent::Latency {
        round_trip: Duration::from_micros(300),
    });
    assert_eq!(session.latency_ms(), Some(0));
    session.on_net(NetEvent::Offline {
        reason: "gone".into(),
        retry_in: Duration::from_secs(1),
    });
    assert_eq!(session.latency_ms(), None);
    session.on_net(NetEvent::Latency {
        round_trip: Duration::from_millis(9),
    });
    session.on_net(NetEvent::Connecting { attempt: 1 });
    assert_eq!(session.latency_ms(), None);
    session.on_net(NetEvent::Latency {
        round_trip: Duration::from_millis(9),
    });
    session.on_net(NetEvent::CredentialRejected);
    assert_eq!(session.latency_ms(), None);
}

#[test]
fn a_rejected_credential_fails_everything_in_flight() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    session.load_older();
    session.set_draft_text("fake:a", "Hi");
    session.send().unwrap();
    sent(&mut session);
    session.on_net(NetEvent::CredentialRejected);
    assert_eq!(session.link(), &Link::Rejected);
    assert_eq!(session.pending_requests(), 0);
    assert_eq!(
        session
            .draft("fake:a")
            .unwrap()
            .attempt
            .as_ref()
            .unwrap()
            .delivery,
        Delivery::Unconfirmed
    );
}

#[test]
fn revoking_waits_for_the_host() {
    let mut session = ready();
    sent(&mut session);
    session.revoke().unwrap();
    let (id, params) = find(&sent(&mut session), "remote.revokeDevice");
    assert_eq!(params["deviceId"], "device-1");
    assert!(!session.is_revoked());
    reply(&mut session, id, Err(rpc_error(ErrorCode::BadRequest)));
    assert!(!session.is_revoked());
    session.revoke().unwrap();
    let (id, _) = find(&sent(&mut session), "remote.revokeDevice");
    let status = serde_json::from_value(serde_json::json!({
        "enabled": true, "port": 1, "tailscale": {"installed": false, "running": false, "dnsName": null, "httpsReady": false, "serveUrl": null},
        "devices": []
    }))
    .unwrap();
    reply(&mut session, id, Ok(Reply::Remote(status)));
    assert!(session.is_revoked());
}

#[test]
fn workspace_previews_ignore_answers_for_an_earlier_project() {
    let mut session = ready();
    sent(&mut session);
    session.browse("/work", "");
    let requests = sent(&mut session);
    let (first_list, params) = find(&requests, "workspace.listFiles");
    assert_eq!(params, serde_json::json!({"cwd": "/work", "path": "", "edge": null}));
    find(&requests, "workspace.gitStatus");
    session.preview_diff("src/main.rs");
    let (diff, params) = find(&sent(&mut session), "workspace.gitDiff");
    assert_eq!(params["path"], "src/main.rs");
    session.browse("/other", "docs");
    reply(&mut session, first_list, Ok(Reply::Files(Vec::new())));
    reply(&mut session, diff, Ok(Reply::GitDiff(Box::default())));
    assert!(session.files.loading);
    assert!(session.files.preview.is_none());
    assert_eq!(session.files.dir, "docs");
}

#[test]
fn stop_is_sent_once_at_a_time() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    session
        .thread
        .as_mut()
        .unwrap()
        .summary
        .as_mut()
        .unwrap()
        .status = ThreadStatus::Running;
    session.interrupt().unwrap();
    assert_eq!(session.interrupt(), Err(Refusal::Busy));
    let (id, params) = find(&sent(&mut session), "threads.interrupt");
    assert_eq!(params, serde_json::json!({"threadId": "fake:a"}));
    reply(&mut session, id, Ok(Reply::Empty));
    session.interrupt().unwrap();
}

#[test]
fn a_late_stop_reply_does_not_release_the_next_turns_stop() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    let status = |session: &mut Session, seq, status| {
        event(
            session,
            "fake:a",
            seq,
            ThreadEvent::Summary {
                thread: summary("fake:a", "/work", status),
            },
        );
    };
    status(&mut session, 2, ThreadStatus::Running);
    session.interrupt().unwrap();
    status(&mut session, 3, ThreadStatus::Idle);
    assert!(!session.thread.as_ref().unwrap().interrupting());
    assert!(
        sent(&mut session)
            .iter()
            .all(|(_, method, _)| *method != "threads.interrupt")
    );

    status(&mut session, 4, ThreadStatus::Running);
    session.interrupt().unwrap();
    let (previous, _) = find(&sent(&mut session), "threads.interrupt");
    status(&mut session, 5, ThreadStatus::Idle);
    status(&mut session, 6, ThreadStatus::Running);
    session.interrupt().unwrap();
    let (current, _) = find(&sent(&mut session), "threads.interrupt");
    reply(&mut session, previous, Err(rpc_error(ErrorCode::Busy)));
    assert_eq!(session.interrupt(), Err(Refusal::Busy));
    assert!(session.take_notices().is_empty());
    reply(&mut session, current, Ok(Reply::Empty));
    assert!(!session.thread.as_ref().unwrap().interrupting());
}

/// What the draft sends.
fn content(draft: &Draft) -> Vec<ContentBlock> {
    let target = Target::Send {
        thread_id: "fake:a".into(),
    };
    draft.clone().hand_over(target).content()
}

#[test]
fn file_blocks_follow_the_mention_text() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    session.attach_file("fake:a", "README.md");
    session.attach_file("fake:a", "README.md");
    let draft = session.draft("fake:a").unwrap();
    assert_eq!(draft.files, ["README.md"]);
    assert_eq!(
        content(draft),
        vec![
            ContentBlock::Text {
                text: "@README.md ".into()
            },
            ContentBlock::File {
                path: "README.md".into(),
                name: Some("README.md".into())
            }
        ]
    );
    session.detach_file("fake:a", "README.md");
    assert!(session.draft("fake:a").unwrap().files.is_empty());
}

/// A connected session with the fake agent signed in and the new-conversation form of `cwd`.
fn form_ready(cwd: &str) -> Session {
    let mut session = ready();
    let (agents, _) = find(&sent(&mut session), "agents.list");
    reply(
        &mut session,
        agents,
        Ok(Reply::Agents(AgentsResult {
            agents: vec![agent("fake", AuthState::Ok)],
            sign_ins: Vec::new(),
        })),
    );
    session.begin_new_thread(cwd);
    let (options, _) = find(&sent(&mut session), "agents.options");
    reply(
        &mut session,
        options,
        Ok(Reply::AgentOptions(AgentOptionsResult {
            options: Vec::new(),
            commands: Vec::new(),
            needs_session: false,
        })),
    );
    session
}

fn queued(id: &str) -> QueuedMessage {
    QueuedMessage {
        id: id.into(),
        content: vec![ContentBlock::Text { text: id.into() }].into(),
    }
}

#[test]
fn a_late_start_answer_never_switches_away_from_the_open_thread() {
    let mut session = form_ready("/work");
    let key = new_thread_key("/work");
    session.set_draft_text(&key, "Start B");
    session.start_thread().unwrap();
    let (start, _) = find(&sent(&mut session), "threads.start");
    // The user leaves the form, opens A and types there before B's answer arrives.
    session.open_thread("fake:a");
    let (open, _) = find(&sent(&mut session), "threads.open");
    reply(
        &mut session,
        open,
        Ok(Reply::ThreadOpen(Box::new(snapshot(
            "fake:a",
            Vec::new(),
            3,
            false,
        )))),
    );
    session.set_draft_text("fake:a", "Reply in A");
    reply(
        &mut session,
        start,
        Ok(Reply::Thread(ThreadResult {
            thread: summary("fake:b", "/work", ThreadStatus::Running),
        })),
    );
    assert_eq!(session.thread.as_ref().unwrap().id, "fake:a");
    assert!(sent(&mut session).is_empty(), "A stays open and subscribed");
    assert_eq!(session.draft("fake:a").unwrap().text, "Reply in A");
    assert_eq!(session.draft(&key), None);
    let started = session.take_started().unwrap();
    assert_eq!((started.thread_id.as_str(), &started.key), ("fake:b", &key));
    // The screen does not show it, so the subscription threads.start made is dropped.
    session.release_started(&started);
    assert_eq!(
        find(&sent(&mut session), "threads.close").1["threadId"],
        "fake:b"
    );
    assert_eq!(session.thread.as_ref().unwrap().id, "fake:a");
}

#[test]
fn a_recovered_start_settles_without_navigating() {
    let mut session = form_ready("/work");
    let key = new_thread_key("/work");
    session.set_draft_text(&key, "Start B");
    session.start_thread().unwrap();
    let (start, params) = find(&sent(&mut session), "threads.start");
    let message_id = params["clientMessageId"].clone();
    reply(&mut session, start, Err(Failure::Disconnected));
    session.on_net(NetEvent::Offline {
        reason: "gone".into(),
        retry_in: std::time::Duration::from_secs(1),
    });
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    let (check, params) = find(&sent(&mut session), "threads.start");
    assert_eq!(params["recoverOnly"], true);
    assert_eq!(params["clientMessageId"], message_id);
    session.open_thread("fake:a");
    sent(&mut session);
    reply(
        &mut session,
        check,
        Ok(Reply::Thread(ThreadResult {
            thread: summary("fake:b", "/work", ThreadStatus::Idle),
        })),
    );
    assert_eq!(session.thread.as_ref().unwrap().id, "fake:a");
    assert_eq!(session.take_started().unwrap().thread_id, "fake:b");
    assert_eq!(session.draft(&key), None);
}

#[test]
fn an_unreadable_start_answer_still_settles_the_receipt() {
    let mut session = form_ready("/work");
    let key = new_thread_key("/work");
    session.set_draft_text(&key, "Hello");
    session.start_thread().unwrap();
    let (start, _) = find(&sent(&mut session), "threads.start");
    reply(
        &mut session,
        start,
        Err(Failure::Malformed("missing field `thread`".into())),
    );
    // The host only sends a result on success: the message was taken, never "not sent".
    assert_eq!(session.draft(&key), None);
    let notices = session.take_notices();
    assert!(notices.iter().all(|notice| notice.kind == NoticeKind::Info));
    assert!(notices[0].text.contains("电脑已收到消息"));
    find(&sent(&mut session), "threads.list");
}

#[test]
fn new_conversation_drafts_belong_to_their_project() {
    let mut session = form_ready("/one");
    let one = new_thread_key("/one");
    session.set_draft_text(&one, "For one");
    session.attach_file(&one, "same.rs");
    session.begin_new_thread("/two");
    sent(&mut session);
    let two = new_thread_key("/two");
    assert_eq!(session.new_thread_draft_key(), Some(two.clone()));
    assert_eq!(session.draft(&two), None);
    session.set_draft_text(&two, "For two");
    session.attach_file(&two, "same.rs");
    session.start_thread().unwrap();
    let (start, params) = find(&sent(&mut session), "threads.start");
    assert_eq!(params["cwd"], "/two");
    assert_eq!(params["content"][0]["text"], "For two @same.rs ");
    assert_eq!(session.draft(&one).unwrap().text, "For one @same.rs ");

    // A start the host cannot confirm goes again to its own project, agent and options, even
    // after the form moved on.
    reply(
        &mut session,
        start,
        Err(rpc_error(ErrorCode::DeliveryUnknown)),
    );
    let (check, _) = find(&sent(&mut session), "threads.start");
    reply(
        &mut session,
        check,
        Err(rpc_error(ErrorCode::DeliveryUnknown)),
    );
    session.begin_new_thread("/one");
    sent(&mut session);
    assert_eq!(session.start_thread(), Ok(()));
    let (_, params) = find(&sent(&mut session), "threads.start");
    assert_eq!(params["cwd"], "/one");
    session.resend(&two).unwrap();
    let (_, params) = find(&sent(&mut session), "threads.start");
    assert_eq!(params["cwd"], "/two");
    assert_eq!(params["agentId"], "fake");
    assert_eq!(params["content"][0]["text"], "For two @same.rs ");
    assert!(params.get("recoverOnly").is_none());
}

/// What the user writes while a conversation starts goes along into it; written for a project the
/// form has left, it stays there.
#[test]
fn what_is_written_while_a_conversation_starts_goes_along() {
    let start = |session: &mut Session| {
        let key = session.new_thread_draft_key().unwrap();
        session.set_draft_text(&key, "Begin");
        session.start_thread().unwrap();
        session.set_draft_text(&key, "and then");
        assert_eq!(session.start_thread(), Err(Refusal::Busy));
        let (id, _) = find(&sent(session), "threads.start");
        let thread = summary("fake:new", "/one", ThreadStatus::Running);
        reply(session, id, Ok(Reply::Thread(ThreadResult { thread })));
        (key, session.take_started().unwrap())
    };
    let mut session = form_ready("/one");
    let (key, started) = start(&mut session);
    session.open_started(&started);
    assert_eq!(session.draft(&key), None);
    let draft = session.draft("fake:new").unwrap();
    assert_eq!((draft.text.as_str(), draft.attempt.is_none()), ("and then", true));

    let mut session = form_ready("/one");
    let (key, started) = start(&mut session);
    session.set_draft_text("fake:new", "Already here");
    session.open_started(&started);
    assert_eq!(session.draft("fake:new").unwrap().text, "Already here");
    assert_eq!(session.draft(&key).unwrap().text, "and then");

    let mut session = form_ready("/one");
    let (key, started) = start(&mut session);
    session.release_started(&started);
    assert_eq!(session.draft("fake:new"), None);
    assert_eq!(session.draft(&key).unwrap().text, "and then");
}

#[test]
fn answers_wait_while_the_conversation_reloads() {
    let mut session = viewing(
        "fake:a",
        vec![permission("one", 1), permission("two", 2)],
        5,
    );
    let allow = RequestResolution::Selected {
        option_id: "allow".into(),
    };
    // A missed event starts a reload; until it arrives the requests on screen may be settled.
    event(
        &mut session,
        "fake:a",
        7,
        ThreadEvent::Usage {
            usage: ThreadUsage::default(),
        },
    );
    let (reopen, _) = find(&sent(&mut session), "threads.open");
    assert!(session.thread.as_ref().unwrap().is_syncing());
    assert_eq!(session.respond("two", allow.clone()), Err(Refusal::Syncing));
    assert!(sent(&mut session).is_empty());
    // Meanwhile another device answered "one".
    let mut answered = permission("one", 1);
    if let ItemKind::Request(request) = &mut answered.kind {
        request.resolution = Some(allow.clone());
    }
    reply(
        &mut session,
        reopen,
        Ok(Reply::ThreadOpen(Box::new(snapshot(
            "fake:a",
            vec![answered, permission("two", 2)],
            9,
            false,
        )))),
    );
    assert_eq!(
        session.respond("one", allow.clone()),
        Err(Refusal::NotPending)
    );
    session.respond("two", allow).unwrap();
    assert_eq!(
        find(&sent(&mut session), "threads.respond").1["requestId"],
        "two"
    );
}

#[test]
fn an_update_to_an_old_item_does_not_skip_unread_history() {
    let newest: Vec<Item> = (901..=1000)
        .map(|ordinal| message(&format!("m{ordinal}"), ordinal, ""))
        .collect();
    let mut session = ready();
    sent(&mut session);
    session.open_thread("fake:a");
    let (open, _) = find(&sent(&mut session), "threads.open");
    reply(
        &mut session,
        open,
        Ok(Reply::ThreadOpen(Box::new(snapshot(
            "fake:a", newest, 40, true,
        )))),
    );
    // Another device answers the request at ordinal 200.
    let mut old = permission("old", 200);
    if let ItemKind::Request(request) = &mut old.kind {
        request.resolution = Some(RequestResolution::Cancelled);
    }
    event(
        &mut session,
        "fake:a",
        41,
        ThreadEvent::ItemUpdated { item: old },
    );
    assert_eq!(
        session
            .thread
            .as_ref()
            .unwrap()
            .timeline
            .as_ref()
            .unwrap()
            .items()
            .len(),
        100
    );
    session.load_older();
    let (_, params) = find(&sent(&mut session), "threads.items");
    assert_eq!(params["before"], 901);
    assert_eq!(params["snapshotSeq"], 40);
}

#[test]
fn queued_messages_cancel_one_at_a_time_and_refusals_are_explained() {
    let mut session = ready();
    sent(&mut session);
    session.open_thread("fake:a");
    let (open, _) = find(&sent(&mut session), "threads.open");
    let mut running = snapshot("fake:a", Vec::new(), 2, false);
    running.thread.status = ThreadStatus::Running;
    running.queue = vec![queued("q1"), queued("q2")];
    reply(&mut session, open, Ok(Reply::ThreadOpen(Box::new(running))));

    assert_eq!(session.cancel_queued("gone"), Err(Refusal::NotQueued));
    session.cancel_queued("q1").unwrap();
    assert_eq!(session.cancel_queued("q1"), Err(Refusal::Busy));
    let (first, params) = find(&sent(&mut session), "threads.cancelQueued");
    assert_eq!(
        params,
        serde_json::json!({"threadId": "fake:a", "queueId": "q1"})
    );
    // A managed thread's entry belongs to the device that queued it.
    reply(&mut session, first, Err(rpc_error(ErrorCode::Unauthorized)));
    assert!(
        session
            .take_notices()
            .iter()
            .any(|notice| notice.text.contains("另一台设备"))
    );
    session.cancel_queued("q2").unwrap();
    let (second, _) = find(&sent(&mut session), "threads.cancelQueued");
    reply(&mut session, second, Err(rpc_error(ErrorCode::Busy)));
    assert!(
        session
            .take_notices()
            .iter()
            .any(|notice| notice.text.contains("正在发送"))
    );
    session.cancel_queued("q2").unwrap();
    let (third, _) = find(&sent(&mut session), "threads.cancelQueued");
    reply(&mut session, third, Ok(Reply::Empty));
    event(
        &mut session,
        "fake:a",
        3,
        ThreadEvent::Queue {
            messages: vec![queued("q1")],
        },
    );
    let thread = session.thread.as_ref().unwrap();
    assert_eq!(thread.queue, vec![queued("q1")]);
    assert!(thread.cancelling.is_empty());

    // Typing does not take Stop away.
    session.set_draft_text("fake:a", "typed while it runs");
    session
        .thread
        .as_mut()
        .unwrap()
        .summary
        .as_mut()
        .unwrap()
        .status = ThreadStatus::Running;
    session.interrupt().unwrap();
    find(&sent(&mut session), "threads.interrupt");
}

#[test]
fn active_conversations_of_every_project_follow_list_events() {
    let mut session = ready();
    let (active, _) = find(&sent(&mut session), "threads.active");
    let mut child = summary("fake:child", "/one", ThreadStatus::Running);
    child.parent = Some(arco_proto::ThreadParent {
        thread_id: "fake:run".into(),
        call_id: None,
        confidence: arco_proto::LinkConfidence::Exact,
        delegated: false,
    });
    let mut old = summary("fake:run", "/one", ThreadStatus::Running);
    old.updated_at = 5;
    reply(
        &mut session,
        active,
        Ok(Reply::ThreadsList(ThreadsListResult {
            threads: vec![
                old,
                summary("fake:wait", "/two", ThreadStatus::AwaitingInput),
                child,
            ],
            next_cursor: None,
        })),
    );
    let ids = |session: &Session| -> Vec<String> {
        session
            .active
            .iter()
            .map(|summary| summary.id.clone())
            .collect()
    };
    // Waiting first; a linked child stays inside its parent.
    assert_eq!(ids(&session), ["fake:wait", "fake:run"]);
    let mut newer = summary("fake:new", "/two", ThreadStatus::Running);
    newer.updated_at = 9;
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
        threads: vec![summary("fake:wait", "/two", ThreadStatus::Idle), newer],
    })));
    assert_eq!(ids(&session), ["fake:new", "fake:run"]);
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsRemoved {
        thread_ids: vec!["fake:run".into()],
    })));
    assert_eq!(ids(&session), ["fake:new"]);
}

#[test]
fn the_home_tree_keeps_every_projects_newest_conversations() {
    let mut session = ready();
    let requests = sent(&mut session);
    let recent = requests
        .iter()
        .filter(|(_, method, _)| method == "threads.list")
        .map(|(id, _, _)| *id)
        .next_back()
        .unwrap();
    let mut child = summary("fake:child", "/one", ThreadStatus::Idle);
    child.parent = Some(arco_proto::ThreadParent {
        thread_id: "fake:a".into(),
        call_id: None,
        confidence: arco_proto::LinkConfidence::Exact,
        delegated: false,
    });
    let mut older = summary("fake:a", "/one", ThreadStatus::Idle);
    older.updated_at = 2;
    let mut newer = summary("fake:b", "/two", ThreadStatus::Idle);
    newer.updated_at = 5;
    reply(
        &mut session,
        recent,
        Ok(Reply::ThreadsList(ThreadsListResult {
            threads: vec![older, newer, child],
            next_cursor: None,
        })),
    );
    let ids = |session: &Session| -> Vec<String> {
        session
            .recent
            .iter()
            .map(|summary| summary.id.clone())
            .collect()
    };
    assert_eq!(ids(&session), ["fake:b", "fake:a"]);
    let mut moved = summary("fake:a", "/one", ThreadStatus::Running);
    moved.updated_at = 9;
    let mut archived = summary("fake:b", "/two", ThreadStatus::Idle);
    archived.archived = true;
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
        threads: vec![
            moved,
            archived,
            summary("fake:c", "/three", ThreadStatus::Idle),
        ],
    })));
    assert_eq!(ids(&session), ["fake:a", "fake:c"]);
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsRemoved {
        thread_ids: vec!["fake:c".into()],
    })));
    assert_eq!(ids(&session), ["fake:a"]);
}

/// A thread of `fake`, running, with the agent listed as taking input mid-turn or not.
fn running_thread(mid_turn_input: bool, queue: Vec<QueuedMessage>) -> Session {
    let mut session = ready();
    let mut fake = agent("fake", AuthState::Ok);
    fake.capabilities.mid_turn_input = mid_turn_input;
    session.agents = vec![fake];
    sent(&mut session);
    session.open_thread("fake:a");
    let (open, _) = find(&sent(&mut session), "threads.open");
    let mut running = snapshot("fake:a", Vec::new(), 2, false);
    running.thread.status = ThreadStatus::Running;
    running.queue = queue;
    reply(&mut session, open, Ok(Reply::ThreadOpen(Box::new(running))));
    session
}

#[test]
fn a_send_during_a_turn_steers_or_queues_and_its_check_carries_no_mode() {
    let mut session = running_thread(true, Vec::new());
    assert!(session.can_steer());
    session.set_draft_text("fake:a", "Use the other file");
    session.send_as(SendMode::Steer).unwrap();
    let (id, params) = find(&sent(&mut session), "threads.send");
    assert_eq!(params["mode"], "steer");
    let message_id = params["clientMessageId"].clone();
    // A lost answer is only checked, under the same ID and without a mode.
    reply(&mut session, id, Err(Failure::Disconnected));
    session.on_net(NetEvent::Offline {
        reason: "gone".into(),
        retry_in: std::time::Duration::from_secs(1),
    });
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    let requests = sent(&mut session);
    let (open, _) = find(&requests, "threads.open");
    let (check, params) = find(&requests, "threads.send");
    assert_eq!(params["recoverOnly"], true);
    assert_eq!(params["clientMessageId"], message_id);
    assert!(params.get("mode").is_none());
    reply(&mut session, check, Ok(Reply::Empty));
    assert_eq!(session.draft("fake:a"), None);

    session.set_draft_text("fake:a", "Then run the tests");
    assert_eq!(session.send_as(SendMode::Queue), Err(Refusal::Syncing));
    let mut running = snapshot("fake:a", Vec::new(), 3, false);
    running.thread.status = ThreadStatus::Running;
    reply(&mut session, open, Ok(Reply::ThreadOpen(Box::new(running))));
    session.send_as(SendMode::Queue).unwrap();
    let (_, params) = find(&sent(&mut session), "threads.send");
    assert_eq!(params["mode"], "queue");
    let other = running_thread(false, Vec::new());
    assert!(
        !other.can_steer(),
        "without midTurnInput a send waits for the turn"
    );
}

#[test]
fn a_queued_message_can_go_into_the_running_turn_once() {
    let mut session = running_thread(true, vec![queued("q1"), queued("q2")]);
    assert_eq!(session.steer_queued("gone"), Err(Refusal::NotQueued));
    session.steer_queued("q1").unwrap();
    assert_eq!(session.steer_queued("q1"), Err(Refusal::Busy));
    assert_eq!(session.cancel_queued("q1"), Err(Refusal::Busy));
    let (id, params) = find(&sent(&mut session), "threads.steerQueued");
    assert_eq!(
        params,
        serde_json::json!({"threadId": "fake:a", "queueId": "q1"})
    );
    // A refusal keeps the message queued and says why.
    reply(&mut session, id, Err(rpc_error(ErrorCode::Busy)));
    assert!(
        session
            .take_notices()
            .iter()
            .any(|notice| notice.text.contains("仍在队列"))
    );
    session.cancel_queued("q2").unwrap();
    assert_eq!(session.steer_queued("q2"), Err(Refusal::Busy));
    session.steer_queued("q1").unwrap();
    let (id, _) = find(&sent(&mut session), "threads.steerQueued");
    reply(&mut session, id, Ok(Reply::Empty));
    assert_eq!(session.cancel_queued("q1"), Err(Refusal::Busy));
    assert_eq!(session.steer_queued("q1"), Err(Refusal::Busy));
    event(
        &mut session,
        "fake:a",
        3,
        ThreadEvent::Queue {
            messages: vec![queued("q2")],
        },
    );
    let thread = session.thread.as_ref().unwrap();
    assert!(thread.steering.is_empty());
    assert!(session.take_notices().is_empty());
}

#[test]
fn one_phone_image_can_be_taken_off_a_draft() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    session.attach_image("fake:a", "image/png", b"one").unwrap();
    session.attach_image("fake:a", "image/png", b"two").unwrap();
    let first = session.draft("fake:a").unwrap().images[0].id.clone();
    let revision = session.drafts_revision();
    session.detach_image("fake:a", "unknown");
    assert_eq!(session.drafts_revision(), revision);
    session.detach_image("fake:a", &first);
    let images = &session.draft("fake:a").unwrap().images;
    assert_eq!(images.len(), 1);
    assert_ne!(images[0].id, first);
    assert!(session.drafts_revision() > revision);
}

#[test]
fn a_submit_whose_receipt_cannot_be_saved_is_taken_back() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    session.set_draft_text("fake:a", "Keep me");
    let pending = session.pending_requests();
    let revision = session.drafts_revision();
    session.send().unwrap();
    assert!(session.has_new_submits());
    assert!(session.drafts_revision() > revision);
    assert_eq!(session.withdraw_new_submits("the disk is full"), 1);
    assert!(!session.has_new_submits());
    assert!(
        sent(&mut session)
            .iter()
            .all(|(_, method, _)| method != "threads.send")
    );
    assert_eq!(session.pending_requests(), pending);
    let draft = session.draft("fake:a").unwrap();
    assert_eq!(
        (draft.text.as_str(), draft.attempt.is_none()),
        ("Keep me", true)
    );
    assert!(session.take_notices().iter().any(|notice| {
        notice.kind == NoticeKind::Error && notice.text.contains("the disk is full")
    }));
    // Checks of receipts that are already saved are never taken back.
    session.send().unwrap();
    let (id, _) = find(&sent(&mut session), "threads.send");
    reply(&mut session, id, Err(rpc_error(ErrorCode::DeliveryUnknown)));
    assert!(!session.has_new_submits());
    assert_eq!(session.withdraw_new_submits("unused"), 0);
    let (_, params) = find(&sent(&mut session), "threads.send");
    assert_eq!(params["recoverOnly"], true);
}

#[test]
fn a_delta_batch_skips_the_snapshot_prefix_and_reopens_on_a_gap() {
    let mut session = viewing("fake:a", vec![message("m", 1, "Hi中")], 5);
    let delta = |seq, text: &str| {
        NetEvent::Event(Box::new(ServerEvent::Thread {
            thread_id: "fake:a".into(),
            seq,
            event: ThreadEvent::TextDelta {
                item_id: "m".into(),
                delta: text.into(),
            },
        }))
    };
    let controls = session.controls_revision();
    let revision = session.revision();
    session.on_net_batch(vec![
        delta(4, "Hi"),
        delta(5, "中"),
        delta(6, ""),
        delta(7, "🙂"),
    ]);
    let timeline = session.thread.as_ref().unwrap().timeline.as_ref().unwrap();
    assert_eq!(timeline.seq(), 7);
    assert!(
        matches!(&timeline.items()[0].kind, ItemKind::AgentMessage { text, .. } if text == "Hi中🙂")
    );
    assert_eq!(session.controls_revision(), controls);
    assert_eq!(session.revision(), revision + 1);

    session.on_net_batch(vec![delta(9, "gap"), delta(10, "!")]);
    let thread = session.thread.as_ref().unwrap();
    assert_eq!(thread.timeline.as_ref().unwrap().seq(), 7);
    assert!(thread.is_syncing());
    let (lost_open, _) = find(&sent(&mut session), "threads.open");
    session.on_net_batch(vec![
        NetEvent::Offline {
            reason: "disconnected".into(),
            retry_in: std::time::Duration::ZERO,
        },
        NetEvent::Ready {
            info: info(),
            device_id: None,
        },
    ]);
    let (open, _) = find(&sent(&mut session), "threads.open");
    assert_ne!(open, lost_open);
    session.on_net_batch(vec![
        NetEvent::Reply {
            id: open,
            result: Ok(Reply::ThreadOpen(Box::new(snapshot(
                "fake:a",
                vec![message("m", 1, "Host")],
                10,
                false,
            )))),
        },
        delta(10, "stale"),
        delta(11, " text"),
        NetEvent::SkippedThreadEvent {
            thread_id: "fake:a".into(),
            seq: 12,
        },
        delta(13, "!"),
    ]);
    let timeline = session.thread.as_ref().unwrap().timeline.as_ref().unwrap();
    assert_eq!(timeline.seq(), 13);
    assert!(
        matches!(&timeline.items()[0].kind, ItemKind::AgentMessage { text, .. } if text == "Host text!")
    );
    assert!(sent(&mut session).is_empty());
}

#[test]
fn a_backlog_past_the_limit_reloads_the_thread_and_keeps_replies() {
    let mut session = viewing("fake:a", vec![message("m", 1, "Hi")], 5);
    session
        .thread
        .as_mut()
        .unwrap()
        .summary
        .as_mut()
        .unwrap()
        .status = ThreadStatus::Running;
    session.interrupt().unwrap();
    let (stop, _) = find(&sent(&mut session), "threads.interrupt");
    let delta = |seq: u64| {
        NetEvent::Event(Box::new(ServerEvent::Thread {
            thread_id: "fake:a".into(),
            seq,
            event: ThreadEvent::TextDelta {
                item_id: "m".into(),
                delta: "x".into(),
            },
        }))
    };
    // A short batch applies in order.
    let controls = session.controls_revision();
    let revision = session.revision();
    session.on_net_batch(vec![delta(6), delta(7)]);
    assert_eq!(session.controls_revision(), controls);
    assert!(session.revision() > revision);
    let text = |session: &Session| match &session
        .thread
        .as_ref()
        .unwrap()
        .timeline
        .as_ref()
        .unwrap()
        .items()[0]
        .kind
    {
        ItemKind::AgentMessage { text, .. } => text.clone(),
        other => panic!("unexpected {other:?}"),
    };
    assert_eq!(text(&session), "Hixx");
    let mut events: Vec<NetEvent> = Vec::new();
    for seq in 8..9 + BACKLOG_LIMIT as u64 {
        if seq == 18 {
            events.push(NetEvent::Reply {
                id: stop,
                result: Ok(Reply::Empty),
            });
        }
        let event = delta(seq);
        if !events
            .last_mut()
            .is_some_and(|last| last.merge_text_delta(&event))
        {
            events.push(event);
        }
    }
    assert!(events.len() < BACKLOG_LIMIT);
    session.on_net_batch(events);
    let thread = session.thread.as_ref().unwrap();
    assert!(
        !thread.interrupting(),
        "the reply in the backlog still applies"
    );
    assert!(thread.is_syncing());
    assert_eq!(text(&session), "Hixx");
    find(&sent(&mut session), "threads.open");
}

#[test]
fn detaching_takes_out_only_the_mention_attaching_added() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    session.set_draft_text("fake:a", "See @typed.rs and");
    session.attach_file("fake:a", "typed.rs");
    session.attach_file("fake:a", "new.rs");
    assert_eq!(
        session.draft("fake:a").unwrap().text,
        "See @typed.rs and @new.rs "
    );
    session.set_draft_text("fake:a", "See @typed.rs and @new.rs please");
    session.detach_file("fake:a", "new.rs");
    session.detach_file("fake:a", "typed.rs");
    let draft = session.draft("fake:a").unwrap();
    assert_eq!(draft.text, "See @typed.rs and please");
    assert!(draft.files.is_empty() && draft.inserted.is_empty());
    assert_eq!(without_mention("Fix @a.rs", "@a.rs"), "Fix");
    assert_eq!(without_mention("@a.rs.bak @a.rs x", "@a.rs"), "@a.rs.bak x");
}

#[test]
fn phone_images_follow_the_agent_and_the_limits() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    let png = [0x89u8, b'P', b'N', b'G', 1, 2, 3];
    assert_eq!(
        session.attach_image("fake:a", "text/plain", &png),
        Err(Refusal::BadImage)
    );
    assert_eq!(
        session.attach_image("fake:a", "image/png", &[]),
        Err(Refusal::BadImage)
    );
    assert_eq!(
        session.attach_image("fake:a", "image/png", &vec![0; MAX_IMAGE_BYTES + 1]),
        Err(Refusal::BadImage)
    );
    for _ in 0..MAX_IMAGES {
        session.attach_image("fake:a", "image/png", &png).unwrap();
    }
    assert_eq!(
        session.attach_image("fake:a", "image/png", &png),
        Err(Refusal::TooManyImages)
    );
    session.clear_attachments("fake:a");
    session.attach_file("fake:a", "notes.md");
    session.attach_image("fake:a", "image/jpeg", &png).unwrap();
    session.set_draft_text("fake:a", "What is this? @notes.md ");
    let draft = session.draft("fake:a").unwrap().clone();
    assert_eq!(
        content(&draft).last(),
        Some(&ContentBlock::Image {
            mime_type: "image/jpeg".into(),
            data: Some("iVBORwECAw==".into()),
            uri: None,
        })
    );
    // Images are saved beside the drafts and come back after a restart.
    let dir = tempfile::tempdir().unwrap();
    let mut store = crate::drafts::DraftStore::new(dir.path(), "host");
    store.save(&session.export_drafts(), false).unwrap();
    let (drafts, problem) = crate::drafts::DraftStore::new(dir.path(), "host").load();
    assert_eq!(problem, None);
    let mut restarted = Session::new("device-1");
    restarted.import_drafts(drafts);
    assert_eq!(restarted.draft("fake:a"), Some(&draft));

    // An agent that does not take images refuses before anything is sent.
    session.agents = vec![agent("fake", AuthState::Ok)];
    assert!(!session.accepts_images("fake"));
    assert_eq!(session.send(), Err(Refusal::NoImageInput));
    assert!(sent(&mut session).is_empty());
    session.agents[0].capabilities.image_input = true;
    assert!(session.accepts_images("fake"));
    session.send().unwrap();
    let (_, params) = find(&sent(&mut session), "threads.send");
    assert_eq!(params["content"][2]["type"], "image");
    assert_eq!(params["content"][2]["mimeType"], "image/jpeg");
    assert_eq!(params["content"][2]["data"], "iVBORwECAw==");
    // Clearing the composer leaves the message on its way alone.
    session.clear_attachments("fake:a");
    let sent = session.draft("fake:a").unwrap().attempt.as_ref().unwrap();
    assert_eq!((sent.files.len(), sent.images.len()), (1, 1));
}

#[test]
fn clearing_attachments_takes_out_inserted_mentions() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    session.set_draft_text("fake:a", "Read");
    session.attach_file("fake:a", "a.rs");
    session.attach_file("fake:a", "b.rs");
    session
        .attach_image("fake:a", "image/png", &[1, 2, 3])
        .unwrap();
    session.clear_attachments("fake:a");
    let draft = session.draft("fake:a").unwrap();
    assert_eq!(draft.text, "Read ");
    assert!(draft.files.is_empty() && draft.images.is_empty() && draft.inserted.is_empty());
}

// --- relay ---------------------------------------------------------------------------------

#[test]
fn binary_open_keeps_the_snapshot_and_approval_guards() {
    use arco_relay_client::packet;
    let page = arco_proto::rpc::RelayThreadOpenResult {
        snapshot: snapshot("fake:a", vec![], 97, true),
        actions: arco_proto::rpc::RelayActions {
            incarnation: Some("session-2".into()),
            turn_id: Some("turn-8".into()),
            pending_actions: vec![],
        },
    };
    let mut bytes = Vec::new();
    packet::write(&mut bytes, &page).unwrap();
    let Reply::RelayOpen(snapshot, actions) = crate::rpc::Body::Relay(packet::Kind::Reply, bytes)
        .decode(crate::rpc::ReplyKind::RelayOpen).unwrap() else {
        panic!("missing relay page");
    };
    assert_eq!(snapshot.thread.id, "fake:a");
    assert_eq!(snapshot.seq, 97);
    assert!(snapshot.has_more);
    assert_eq!(actions.incarnation.as_deref(), Some("session-2"));
    assert_eq!(actions.turn_id.as_deref(), Some("turn-8"));
}

fn relay_ready() -> Session {
    let mut session = Session::new("");
    session.on_net(NetEvent::Ready {
        info: AppInfo {
            relay_actions_v1: true,
            ..info()
        },
        device_id: Some("relay:phone".into()),
    });
    session.take_outbox();
    session
}

fn guards(actions: &[(&str, &str, bool)], turn: Option<&str>) -> arco_proto::rpc::RelayActions {
    arco_proto::rpc::RelayActions {
        incarnation: Some("incarnation-1".into()),
        turn_id: turn.map(str::to_owned),
        pending_actions: actions
            .iter()
            .enumerate()
            .map(|(index, (request_id, action_id, uncertain))| {
                let ItemKind::Request(request) = permission(request_id, index as u64).kind else {
                    unreachable!()
                };
                arco_proto::rpc::RelayPendingAction {
                    action_id: (*action_id).into(),
                    request_id: (*request_id).into(),
                    request,
                    uncertain: *uncertain,
                }
            })
            .collect(),
    }
}

/// A relay session showing thread `t` with a pending request `req` at seq 4.
fn relay_viewing(actions: &[(&str, &str, bool)]) -> Session {
    let mut session = relay_ready();
    session.open_thread("t");
    let requests = sent(&mut session);
    let (open, _) = find(&requests, "threads.open");
    let mut running = snapshot(
        "t",
        vec![message("m1", 1, "Hi"), permission("req", 2)],
        4,
        false,
    );
    running.thread.status = ThreadStatus::AwaitingInput;
    reply(
        &mut session,
        open,
        Ok(Reply::RelayOpen(
            Box::new(running),
            Box::new(guards(actions, Some("turn-1"))),
        )),
    );
    session
}

#[test]
fn a_relay_connection_learns_its_device_and_opens_threads_with_guards() {
    let mut session = relay_ready();
    assert_eq!(session.device_id(), "relay:phone");
    assert!(session.on_relay());
    session.open_thread("t");
    let requests = sent(&mut session);
    let (open, _) = find(&requests, "threads.open");
    assert_eq!(session.answerable("req"), Answerable::Syncing);
    reply(
        &mut session,
        open,
        Ok(Reply::RelayOpen(
            Box::new(snapshot("t", vec![permission("req", 1)], 2, false)),
            Box::new(guards(&[("req", "action-1", false)], None)),
        )),
    );
    assert_eq!(session.answerable("req"), Answerable::Yes);
    // A direct connection answers without guards.
    assert_eq!(
        viewing("t", vec![permission("req", 1)], 2).answerable("req"),
        Answerable::Yes
    );
}

#[test]
fn relay_answers_and_stops_name_the_guards_they_were_shown_with() {
    let mut session = relay_viewing(&[("req", "action-1", false)]);
    session
        .respond(
            "req",
            RequestResolution::Selected {
                option_id: "allow".into(),
            },
        )
        .unwrap();
    let requests = sent(&mut session);
    let (_, params) = find(&requests, "threads.respond");
    assert_eq!(params["threadId"], "t");
    assert_eq!(params["requestId"], "req");
    assert_eq!(params["incarnation"], "incarnation-1");
    assert_eq!(params["actionId"], "action-1");
    assert_eq!(params["resolution"]["optionId"], "allow");
    // Until the host settles it, the same request is never answered twice.
    assert_eq!(session.answerable("req"), Answerable::Uncertain);
    assert_eq!(
        session.respond(
            "req",
            RequestResolution::Selected {
                option_id: "deny".into()
            }
        ),
        Err(Refusal::Busy)
    );

    session.interrupt().unwrap();
    let requests = sent(&mut session);
    let (_, params) = find(&requests, "threads.interrupt");
    assert_eq!(params["incarnation"], "incarnation-1");
    assert_eq!(params["turnId"], "turn-1");
}

#[test]
fn relay_requests_the_host_does_not_list_stay_on_the_computer() {
    let mut session = relay_viewing(&[]);
    assert_eq!(session.answerable("req"), Answerable::OnHost);
    assert_eq!(
        session.respond(
            "req",
            RequestResolution::Selected {
                option_id: "allow".into()
            }
        ),
        Err(Refusal::OnHost)
    );
    // It looks again in case the list was older than the request; nothing was answered.
    let requests = sent(&mut session);
    assert!(
        requests
            .iter()
            .all(|(_, method, _)| method != "threads.respond")
    );
    let (refresh, params) = find(&requests, "threads.relayActions");
    assert_eq!(params["threadId"], "t");
    assert_eq!(session.answerable("req"), Answerable::Syncing);
    reply(
        &mut session,
        refresh,
        Ok(Reply::RelayActions(Box::new(guards(
            &[("req", "action-2", false)],
            Some("turn-1"),
        )))),
    );
    assert_eq!(session.answerable("req"), Answerable::Yes);
}

#[test]
fn relay_guards_refresh_after_request_and_turn_events_one_at_a_time() {
    let mut session = relay_viewing(&[("req", "action-1", false)]);
    // Prose does not change the guards.
    event(
        &mut session,
        "t",
        5,
        ThreadEvent::ItemAdded {
            item: message("m2", 3, "Working"),
        },
    );
    assert!(sent(&mut session).is_empty());
    event(
        &mut session,
        "t",
        6,
        ThreadEvent::ItemAdded {
            item: permission("next", 4),
        },
    );
    let requests = sent(&mut session);
    let (first, _) = find(&requests, "threads.relayActions");
    // A second change while the first refresh runs asks for exactly one more afterwards.
    event(
        &mut session,
        "t",
        7,
        ThreadEvent::Summary {
            thread: summary("t", "/work", ThreadStatus::Running),
        },
    );
    event(
        &mut session,
        "t",
        8,
        ThreadEvent::Summary {
            thread: summary("t", "/work", ThreadStatus::AwaitingInput),
        },
    );
    assert!(sent(&mut session).is_empty());
    reply(
        &mut session,
        first,
        Ok(Reply::RelayActions(Box::new(guards(
            &[("req", "action-1", false), ("next", "action-9", false)],
            Some("turn-2"),
        )))),
    );
    assert_eq!(session.answerable("next"), Answerable::Yes);
    let requests = sent(&mut session);
    assert_eq!(
        requests
            .iter()
            .filter(|(_, method, _)| method == "threads.relayActions")
            .count(),
        1
    );
    session.interrupt().unwrap();
    let (_, params) = find(&sent(&mut session), "threads.interrupt");
    assert_eq!(params["turnId"], "turn-2");
}

#[test]
fn a_new_relay_turn_can_be_stopped_while_the_previous_reply_is_in_flight() {
    let mut session = relay_viewing(&[]);
    session.interrupt().unwrap();
    let (previous, _) = find(&sent(&mut session), "threads.interrupt");
    event(
        &mut session,
        "t",
        5,
        ThreadEvent::Summary {
            thread: summary("t", "/work", ThreadStatus::Running),
        },
    );
    let (refresh, _) = find(&sent(&mut session), "threads.relayActions");
    reply(
        &mut session,
        refresh,
        Ok(Reply::RelayActions(Box::new(guards(&[], Some("turn-2"))))),
    );
    session.interrupt().unwrap();
    let (_, params) = find(&sent(&mut session), "threads.interrupt");
    assert_eq!(params["turnId"], "turn-2");
    reply(&mut session, previous, Err(rpc_error(ErrorCode::Busy)));
    assert_eq!(session.interrupt(), Err(Refusal::Busy));
    assert!(session.take_notices().is_empty());
}

#[test]
fn relay_guards_from_an_older_open_are_dropped() {
    let mut session = relay_viewing(&[("req", "action-1", false)]);
    event(
        &mut session,
        "t",
        5,
        ThreadEvent::ItemAdded {
            item: permission("next", 3),
        },
    );
    let (stale, _) = find(&sent(&mut session), "threads.relayActions");
    // A reconnect reopens the thread; the refresh asked before it no longer applies.
    session.reopen_thread();
    let (open, _) = find(&sent(&mut session), "threads.open");
    reply(
        &mut session,
        stale,
        Ok(Reply::RelayActions(Box::new(guards(
            &[("next", "stale-action", false)],
            None,
        )))),
    );
    reply(
        &mut session,
        open,
        Ok(Reply::RelayOpen(
            Box::new(snapshot("t", vec![permission("next", 1)], 9, false)),
            Box::new(guards(&[("next", "fresh-action", false)], None)),
        )),
    );
    session
        .respond(
            "next",
            RequestResolution::Selected {
                option_id: "allow".into(),
            },
        )
        .unwrap();
    let (_, params) = find(&sent(&mut session), "threads.respond");
    assert_eq!(params["actionId"], "fresh-action");
    // Without a running turn there is nothing a relay stop could name.
    assert_eq!(session.interrupt(), Err(Refusal::Syncing));
}

#[test]
fn host_options_win_over_a_late_failure_or_success() {
    for result in [
        Err(rpc_error(ErrorCode::Busy)),
        Ok(Reply::Options(OptionsResult {
            options: vec![model_option("chosen", false)],
        })),
    ] {
        let mut session = viewing("fake:a", vec![], 1);
        session.set_option("model", "chosen", false).unwrap();
        let (id, _) = find(&sent(&mut session), "threads.setOption");
        event(
            &mut session,
            "fake:a",
            2,
            ThreadEvent::Options {
                options: vec![model_option("bypass", false)],
            },
        );
        reply(&mut session, id, result);
        assert_eq!(
            session.thread.as_ref().unwrap().options[0].current_value,
            "bypass"
        );
    }
}

#[test]
fn an_identical_options_event_keeps_an_in_flight_effort_change_current() {
    let mut session = viewing("fake:a", vec![], 1);
    let mut effort = model_option("native", false);
    effort.id = "effort".into();
    effort.category = ConfigCategory::ThoughtLevel;
    let mut options = vec![model_option("native", false), effort];
    session
        .thread
        .as_mut()
        .unwrap()
        .options
        .clone_from(&options);
    session.set_option("effort", "chosen", false).unwrap();
    let (id, _) = find(&sent(&mut session), "threads.setOption");
    event(
        &mut session,
        "fake:a",
        2,
        ThreadEvent::Options {
            options: options.clone(),
        },
    );
    options[1].current_value = "chosen".into();
    reply(
        &mut session,
        id,
        Ok(Reply::Options(OptionsResult { options })),
    );
    let thread = session.thread.as_ref().unwrap();
    assert!(thread.option_change.is_none());
    assert_eq!(thread.options[1].current_value, "chosen");
}

#[test]
fn stale_option_ack_cannot_consume_reopened_change() {
    let mut session = viewing("fake:a", vec![], 1);
    session.set_option("model", "chosen", false).unwrap();
    let (id, _) = find(&sent(&mut session), "threads.setOption");
    session.reopen_thread();
    let (open, _) = find(&sent(&mut session), "threads.open");
    reply(
        &mut session,
        open,
        Ok(Reply::ThreadOpen(Box::new(snapshot(
            "fake:a",
            vec![],
            2,
            false,
        )))),
    );
    session.set_option("model", "chosen", false).unwrap();
    reply(&mut session, id, Err(rpc_error(ErrorCode::Busy)));
    assert!(session.thread.unwrap().option_change.is_some());
}
#[test]
fn turn_and_permission_replacements_invalidate_the_shown_action() {
    let mut session = relay_viewing(&[("req", "one", false)]);
    let initial = session.action_context();
    session
        .thread
        .as_mut()
        .unwrap()
        .relay
        .as_mut()
        .unwrap()
        .replace(guards(&[("req", "two", false)], Some("turn-1")));
    let changed = session.action_context();
    assert_ne!(initial, changed);
    session
        .thread
        .as_mut()
        .unwrap()
        .relay
        .as_mut()
        .unwrap()
        .turn_id = Some("turn-2".into());
    assert_ne!(changed, session.action_context());
}
#[test]
fn idle_and_read_only_threads_reject_writes() {
    let mut session = viewing("fake:a", vec![], 1);
    assert_eq!(session.interrupt(), Err(Refusal::NotPending));
    session
        .thread
        .as_mut()
        .unwrap()
        .summary
        .as_mut()
        .unwrap()
        .resumable = false;
    session.set_draft_text("fake:a", "keep");
    assert_eq!(session.send(), Err(Refusal::OnHost));
    assert_eq!(
        session.set_option("model", "chosen", false),
        Err(Refusal::OnHost)
    );
}

#[test]
fn model_selection_revalidates_dependent_settings() {
    let mut session = ready();
    sent(&mut session);
    session.new_thread.agent_id = Some("fake".into());
    session.new_thread.cwd = Some("/work".into());
    let mut effort = model_option("xhigh", false);
    effort.id = "effort".into();
    effort.category = ConfigCategory::ThoughtLevel;
    session.new_thread.options = Some(AgentOptionsResult {
        options: vec![model_option("native", false), effort.clone()],
        commands: vec![],
        needs_session: false,
    });
    session
        .new_thread
        .selected
        .insert("effort".into(), "xhigh".into());
    session.set_new_option("model", "chosen", false).unwrap();
    let (id, params) = find(&sent(&mut session), "agents.options");
    assert!(params["selected"].get("effort").is_none());
    effort.current_value = "high".into();
    reply(
        &mut session,
        id,
        Ok(Reply::AgentOptions(AgentOptionsResult {
            options: vec![model_option("chosen", false), effort],
            commands: vec![],
            needs_session: false,
        })),
    );
    session.set_draft_text(&new_thread_key("/work"), "start");
    session.start_thread().unwrap();
    let (_, params) = find(&sent(&mut session), "threads.start");
    assert_eq!(params["options"], serde_json::json!({"model":"chosen"}));
}

/// The answer of an agent that reports its options per session, for a model without one.
fn needs_session() -> Reply {
    Reply::AgentOptions(AgentOptionsResult {
        options: Vec::new(),
        commands: Vec::new(),
        needs_session: true,
    })
}

fn with_options(options: Vec<ConfigOption>) -> Reply {
    Reply::AgentOptions(AgentOptionsResult {
        options,
        commands: Vec::new(),
        needs_session: false,
    })
}

/// An option of the new-conversation form with the values of [`model_option`].
fn other_option(id: &str, category: ConfigCategory, current: &str) -> ConfigOption {
    ConfigOption {
        id: id.into(),
        category,
        ..model_option(current, false)
    }
}

/// The form of an agent with a model, a thinking level and an access mode, all at "native".
fn form_with_options() -> Session {
    let mut session = form_ready("/work");
    session.new_thread.options = Some(AgentOptionsResult {
        options: vec![
            model_option("native", false),
            other_option("effort", ConfigCategory::ThoughtLevel, "native"),
            other_option("mode", ConfigCategory::Mode, "native"),
        ],
        commands: Vec::new(),
        needs_session: false,
    });
    session
}

fn form_value(session: &Session, id: &str) -> Option<String> {
    let options = session.new_thread.options.as_ref()?;
    let option = options.options.iter().find(|option| option.id == id)?;
    Some(option.current_value.clone())
}

/// What the form's conversation starts with.
fn start_options(session: &mut Session) -> Value {
    session.set_draft_text(&new_thread_key("/work"), "start");
    session.start_thread().unwrap();
    find(&sent(session), "threads.start").1["options"].clone()
}

#[test]
fn a_model_the_host_has_no_options_for_is_loaded_from_the_agent() {
    let mut session = form_with_options();
    session.set_new_option("model", "chosen", false).unwrap();
    let (stored, params) = find(&sent(&mut session), "agents.options");
    assert_eq!(params["selected"], serde_json::json!({"model": "chosen"}));
    assert_eq!(params["prepare"], Value::Null);

    reply(&mut session, stored, Ok(needs_session()));
    let (loaded, params) = find(&sent(&mut session), "agents.options");
    assert_eq!(params["selected"], serde_json::json!({"model": "chosen"}));
    assert_eq!(params["prepare"], true);
    // The form keeps the list it had, and nothing starts with the wrong model meanwhile.
    assert!(session.new_thread.loading);
    assert_eq!(form_value(&session, "model").as_deref(), Some("native"));
    assert_eq!(session.start_thread(), Err(Refusal::Busy));

    let options = vec![
        model_option("chosen", false),
        other_option("effort", ConfigCategory::ThoughtLevel, "native"),
    ];
    reply(&mut session, loaded, Ok(with_options(options)));
    assert!(!session.new_thread.loading);
    assert_eq!(session.new_thread.model_change, None);
    assert_eq!(form_value(&session, "model").as_deref(), Some("chosen"));
    assert!(session.take_notices().is_empty());
    assert_eq!(
        start_options(&mut session),
        serde_json::json!({"model": "chosen"})
    );
}

#[test]
fn a_model_the_agent_does_not_take_leaves_the_form_as_it_was() {
    let refused = || with_options(vec![model_option("native", false)]);
    for (last, notice) in [
        (Ok(refused()), "没有换用"),
        (Ok(needs_session()), "没有换用"),
        (Err(rpc_error(ErrorCode::AgentUnavailable)), "模型没有切换"),
    ] {
        let mut session = form_with_options();
        session.set_new_option("mode", "chosen", false).unwrap();
        session.set_new_option("model", "chosen", false).unwrap();
        let (stored, _) = find(&sent(&mut session), "agents.options");
        // Even a stored answer with another model is not the agent's word.
        reply(&mut session, stored, Ok(refused()));
        let (loaded, params) = find(&sent(&mut session), "agents.options");
        assert_eq!(params["prepare"], true);
        reply(&mut session, loaded, last);

        assert!(sent(&mut session).is_empty());
        assert!(!session.new_thread.loading);
        assert_eq!(session.new_thread.model_change, None);
        assert_eq!(form_value(&session, "model").as_deref(), Some("native"));
        assert_eq!(form_value(&session, "effort").as_deref(), Some("native"));
        let notices = session.take_notices();
        assert_eq!(notices.len(), 1);
        assert!(notices[0].text.contains(notice), "{}", notices[0].text);
        assert_eq!(
            start_options(&mut session),
            serde_json::json!({"mode": "chosen"})
        );
    }
}

#[test]
fn only_a_model_asks_the_agent_again() {
    let mut session = form_with_options();
    session.set_new_option("effort", "chosen", false).unwrap();
    session.set_new_option("mode", "chosen", false).unwrap();
    // The value in use needs no answer either.
    session.set_new_option("model", "native", false).unwrap();
    assert!(sent(&mut session).is_empty());
    assert_eq!(form_value(&session, "effort").as_deref(), Some("chosen"));
    assert_eq!(form_value(&session, "mode").as_deref(), Some("chosen"));

    // The mode stays with a new model that offers it. The level belonged to the old one.
    session.set_new_option("model", "chosen", false).unwrap();
    let (id, _) = find(&sent(&mut session), "agents.options");
    let options = vec![
        model_option("chosen", false),
        other_option("effort", ConfigCategory::ThoughtLevel, "native"),
        other_option("mode", ConfigCategory::Mode, "native"),
    ];
    reply(&mut session, id, Ok(with_options(options)));
    assert_eq!(form_value(&session, "effort").as_deref(), Some("native"));
    assert_eq!(form_value(&session, "mode").as_deref(), Some("chosen"));
    assert_eq!(
        start_options(&mut session),
        serde_json::json!({"mode": "chosen", "model": "chosen"})
    );
}

/// An open conversation that last used `model`. The host listed no options with it.
fn viewing_without_options(kind: AgentKind, model: Option<&str>) -> Session {
    let mut session = viewing("fake:a", Vec::new(), 0);
    let mut info = agent("fake", AuthState::Ok);
    info.kind = kind;
    session.agents = vec![info];
    let thread = session.thread.as_mut().unwrap();
    thread.options.clear();
    thread.summary.as_mut().unwrap().model = model.map(str::to_owned);
    sent(&mut session);
    session
}

fn thread_value(session: &Session, id: &str) -> Option<String> {
    let options = &session.thread.as_ref()?.options;
    let option = options.iter().find(|option| option.id == id)?;
    Some(option.current_value.clone())
}

#[test]
fn opening_the_models_of_a_stored_conversation_asks_the_host() {
    let mut session = viewing_without_options(AgentKind::Codex, Some("chosen"));
    session.list_models(false);
    let (id, params) = find(&sent(&mut session), "agents.options");
    assert_eq!(params["agentId"], "fake");
    assert_eq!(params["selected"], serde_json::json!({"model": "chosen"}));
    assert_eq!(params["prepare"], Value::Null);
    assert!(session.thread.as_ref().unwrap().options_loading);
    // Opening the list again waits for the same answer.
    session.list_models(false);
    assert!(sent(&mut session).is_empty());

    let options = vec![
        model_option("chosen", false),
        other_option("effort", ConfigCategory::ThoughtLevel, "native"),
        other_option("mode", ConfigCategory::Mode, "native"),
    ];
    reply(&mut session, id, Ok(with_options(options)));
    assert!(!session.thread.as_ref().unwrap().options_loading);
    // Only the model is known of this conversation, not the settings of a new one.
    assert_eq!(thread_value(&session, "model").as_deref(), Some("chosen"));
    assert_eq!(thread_value(&session, "effort").as_deref(), Some(""));
    assert_eq!(thread_value(&session, "mode").as_deref(), Some(""));

    session.set_option("model", "native", false).unwrap();
    let (change, params) = find(&sent(&mut session), "threads.setOption");
    assert_eq!(params["value"], "native");
    let confirmed = OptionsResult {
        options: vec![model_option("native", false)],
    };
    reply(&mut session, change, Ok(Reply::Options(confirmed)));
    assert_eq!(thread_value(&session, "model").as_deref(), Some("native"));
    session.list_models(false);
    assert!(sent(&mut session).is_empty());
}

#[test]
fn an_agent_behind_acp_is_asked_without_the_model_and_may_start_a_session() {
    // Pi's history leaves out the provider that its options name.
    let mut session = viewing_without_options(AgentKind::Acp, Some("chosen"));
    session.list_models(false);
    let (stored, params) = find(&sent(&mut session), "agents.options");
    assert_eq!(params["selected"], Value::Null);
    reply(&mut session, stored, Ok(needs_session()));
    let (loaded, params) = find(&sent(&mut session), "agents.options");
    assert_eq!(params["prepare"], true);
    let mut models = model_option("m/native", false);
    for choice in &mut models.choices {
        choice.value = format!("m/{}", choice.value);
    }
    let effort = other_option("effort", ConfigCategory::ThoughtLevel, "native");
    reply(&mut session, loaded, Ok(with_options(vec![models, effort])));
    // The levels are those of another model.
    assert_eq!(thread_value(&session, "model").as_deref(), Some("m/chosen"));
    assert_eq!(thread_value(&session, "effort"), None);
    // The conversation has not confirmed the marked model, so choosing it is sent as well.
    session.set_option("model", "m/chosen", false).unwrap();
    let (change, _) = find(&sent(&mut session), "threads.setOption");
    let confirmed = OptionsResult {
        options: vec![model_option("chosen", false)],
    };
    reply(&mut session, change, Ok(Reply::Options(confirmed)));
    session.set_option("model", "chosen", false).unwrap();
    assert!(sent(&mut session).is_empty());
}

#[test]
fn a_missing_model_list_leaves_the_conversation_as_it_was() {
    // Pi without a model service has no options. An agent asked itself is not asked twice.
    let mut session = viewing_without_options(AgentKind::Acp, None);
    session.list_models(false);
    let (id, _) = find(&sent(&mut session), "agents.options");
    // The host can have stored that from before it was connected to one.
    reply(&mut session, id, Ok(with_options(Vec::new())));
    let (id, params) = find(&sent(&mut session), "agents.options");
    assert_eq!(params["prepare"], true);
    reply(&mut session, id, Ok(with_options(Vec::new())));
    assert!(session.thread.as_ref().unwrap().options.is_empty());
    assert!(sent(&mut session).is_empty());
    session.list_models(false);
    let (id, _) = find(&sent(&mut session), "agents.options");
    let failure = Err(rpc_error(ErrorCode::AgentUnavailable));
    reply(&mut session, id, failure);
    let notice = &session.take_notices()[0].text;
    assert!(notice.contains("没能加载模型"), "{notice}");

    // The form for a new conversation asks again as well.
    let mut form = form_ready("/work");
    assert_eq!(form_value(&form, "model"), None);
    form.list_models(true);
    let (id, params) = find(&sent(&mut form), "agents.options");
    assert_eq!(params["prepare"], true);
    reply(&mut form, id, Ok(with_options(vec![model_option("native", false)])));
    assert_eq!(form_value(&form, "model").as_deref(), Some("native"));

    // What the conversation reports itself wins over the list.
    let mut session = viewing_without_options(AgentKind::Codex, Some("chosen"));
    session.list_models(false);
    let (id, _) = find(&sent(&mut session), "agents.options");
    let confirmed = vec![model_option("bypass", false)];
    event(
        &mut session,
        "fake:a",
        1,
        ThreadEvent::Options { options: confirmed },
    );
    let stored = with_options(vec![model_option("chosen", false)]);
    reply(&mut session, id, Ok(stored));
    assert_eq!(thread_value(&session, "model").as_deref(), Some("bypass"));

    // A conversation that can only be read is not asked about.
    let mut session = viewing_without_options(AgentKind::Codex, None);
    let summary = session.thread.as_mut().unwrap().summary.as_mut().unwrap();
    summary.resumable = false;
    session.list_models(false);
    assert!(sent(&mut session).is_empty());
}

#[test]
fn opening_the_models_of_the_form_loads_what_needs_a_session() {
    let mut session = form_with_options();
    session.list_models(true);
    assert!(sent(&mut session).is_empty());
    session.new_thread.options = Some(AgentOptionsResult {
        options: Vec::new(),
        commands: Vec::new(),
        needs_session: true,
    });
    session.list_models(true);
    let (_, params) = find(&sent(&mut session), "agents.options");
    assert_eq!(params["prepare"], true);
    session.list_models(true);
    assert!(sent(&mut session).is_empty());
}

#[test]
fn relay_action_body_must_match_the_visible_request() {
    let mut s = relay_viewing(&[("req", "old", false)]);
    let mut replacement = guards(&[("req", "new", false)], Some("turn-1"));
    replacement.pending_actions[0].request.title = "Different operation".to_owned();
    s.thread
        .as_mut()
        .unwrap()
        .relay
        .as_mut()
        .unwrap()
        .replace(replacement);
    assert_eq!(s.answerable("req"), Answerable::OnHost);
    assert_eq!(
        s.respond(
            "req",
            RequestResolution::Selected {
                option_id: "allow".into()
            }
        ),
        Err(Refusal::OnHost)
    );
    assert!(
        sent(&mut s)
            .iter()
            .all(|(_, method, _)| method != "threads.respond")
    );
}
#[test]
fn queued_send_needs_stop_confirmation_even_before_queue_event() {
    let mut s = running_thread(true, vec![]);
    assert!(!s.thread.as_ref().unwrap().confirm_stop());
    s.set_draft_text("fake:a", "later");
    s.send_as(SendMode::Queue).unwrap();
    assert!(s.thread.as_ref().unwrap().confirm_stop());
    let (id, _) = find(&sent(&mut s), "threads.send");
    reply(&mut s, id, Ok(Reply::Empty));
    assert!(s.thread.as_ref().unwrap().confirm_stop());
}
#[test]
fn reload_releases_locks_from_previous_generation() {
    let mut s = running_thread(true, vec![queued("q")]);
    s.cancel_queued("q").unwrap();
    let (id, _) = find(&sent(&mut s), "threads.cancelQueued");
    s.reopen_thread();
    let (open, _) = find(&sent(&mut s), "threads.open");
    let mut fresh = snapshot("fake:a", vec![], 4, false);
    fresh.queue = vec![queued("q")];
    reply(&mut s, open, Ok(Reply::ThreadOpen(Box::new(fresh))));
    s.cancel_queued("q").unwrap();
    reply(&mut s, id, Err(rpc_error(ErrorCode::Busy)));
    assert_eq!(s.cancel_queued("q"), Err(Refusal::Busy));
}

#[test]
fn stop_after_explicit_resend_waits_for_confirmation() {
    let mut s = viewing("fake:a", vec![], 1);
    s.set_draft_text("fake:a", "follow-up");
    s.send().unwrap();
    for _ in 0..2 {
        let (id, _) = find(&sent(&mut s), "threads.send");
        reply(&mut s, id, Err(rpc_error(ErrorCode::DeliveryUnknown)));
    }
    s.thread.as_mut().unwrap().summary.as_mut().unwrap().status = ThreadStatus::Running;
    assert!(!s.thread.as_ref().unwrap().confirm_stop());
    s.resend("fake:a").unwrap();
    assert!(s.thread.as_ref().unwrap().confirm_stop());
}

#[test]
fn duplicate_pending_request_ids_cannot_select_the_wrong_card() {
    let mut s = relay_viewing(&[("req", "new", false)]);
    let mut other = permission("req", 3);
    other.id = "other".into();
    event(&mut s, "t", 5, ThreadEvent::ItemAdded { item: other });
    assert_eq!(s.answerable("req"), Answerable::OnHost);
    assert_eq!(s.respond("req", RequestResolution::Cancelled), Err(Refusal::NotPending));
    assert!(sent(&mut s).iter().all(|(_, method, _)| method != "threads.respond"));
}

#[test]
fn reload_releases_answer_and_steer_without_unlocking_new_attempts() {
    let mut s = running_thread(true, vec![queued("q")]);
    event(&mut s, "fake:a", 3, ThreadEvent::ItemAdded { item: permission("req", 3) });
    let answer = RequestResolution::Selected { option_id: "allow".into() };
    s.respond("req", answer.clone()).unwrap();
    s.steer_queued("q").unwrap();
    let old = sent(&mut s);
    s.reopen_thread();
    let (open, _) = find(&sent(&mut s), "threads.open");
    let mut fresh = snapshot("fake:a", vec![permission("req", 3)], 4, false);
    fresh.thread.status = ThreadStatus::Running;
    fresh.queue = vec![queued("q")];
    reply(&mut s, open, Ok(Reply::ThreadOpen(Box::new(fresh))));
    s.respond("req", answer.clone()).unwrap();
    s.steer_queued("q").unwrap();
    for method in ["threads.respond", "threads.steerQueued"] {
        reply(&mut s, find(&old, method).0, Err(rpc_error(ErrorCode::Busy)));
    }
    assert_eq!(s.respond("req", answer), Err(Refusal::Busy));
    assert_eq!(s.steer_queued("q"), Err(Refusal::Busy));
}

#[test]
fn refreshing_the_agents_asks_once_and_replaces_them_with_the_answer() {
    let mut session = ready();
    let requests = sent(&mut session);
    assert!(session.loading_agents());
    let (list, _) = find(&requests, "agents.list");
    reply(
        &mut session,
        list,
        Ok(Reply::Agents(AgentsResult {
            agents: vec![agent("fake", AuthState::Required)],
            sign_ins: Vec::new(),
        })),
    );
    assert!(!session.loading_agents());

    let before = session.revision();
    session.refresh_agents().unwrap();
    assert!(
        session.revision() > before,
        "the screen shows the refresh at once"
    );
    let requests = sent(&mut session);
    let (refresh, params) = find(&requests, "agents.refresh");
    assert_eq!(params, serde_json::json!({}));
    assert!(session.refreshing_agents());
    // A second tap while the host detects sends nothing more.
    session.refresh_agents().unwrap();
    assert!(sent(&mut session).is_empty());

    let mut fresh = agent("fake", AuthState::Ok);
    fresh.rate_limits = vec![arco_proto::RateLimit {
        label: "five_hour".into(),
        used_percent: 42.0,
        resets_at: Some(1_800_000_000_000),
        detail: None,
    }];
    fresh.rate_limits_updated_at = Some(1_700_000_000_000);
    reply(
        &mut session,
        refresh,
        Ok(Reply::Agents(AgentsResult {
            agents: vec![fresh.clone()],
            sign_ins: Vec::new(),
        })),
    );
    assert!(!session.refreshing_agents());
    assert_eq!(session.agents, vec![fresh]);
    assert!(
        session
            .take_notices()
            .iter()
            .any(|notice| notice.kind == NoticeKind::Info)
    );
}

#[test]
fn an_agents_refresh_needs_a_connection_and_ends_when_it_drops() {
    let mut offline = Session::new("device-1");
    assert_eq!(offline.refresh_agents(), Err(Refusal::Offline));
    assert!(sent(&mut offline).is_empty());
    assert!(!offline.refreshing_agents());

    let mut session = ready();
    sent(&mut session);
    session.agents = vec![agent("fake", AuthState::Ok)];
    session.refresh_agents().unwrap();
    assert!(session.refreshing_agents());
    // The connection fails what is in flight: nothing keeps waiting, and what was known stays.
    session.on_net(NetEvent::Offline {
        reason: "gone".into(),
        retry_in: std::time::Duration::from_secs(1),
    });
    assert!(!session.refreshing_agents());
    assert!(!session.loading_agents());
    assert_eq!(session.agents.len(), 1);
    assert!(
        session
            .take_notices()
            .iter()
            .any(|notice| notice.kind == NoticeKind::Error)
    );
    assert_eq!(session.refresh_agents(), Err(Refusal::Offline));

    // A host that refuses keeps the agents as they were.
    let mut refused = ready();
    sent(&mut refused);
    refused.agents = vec![agent("fake", AuthState::Ok)];
    refused.refresh_agents().unwrap();
    let (id, _) = find(&sent(&mut refused), "agents.refresh");
    reply(&mut refused, id, Err(rpc_error(ErrorCode::Unauthorized)));
    assert!(!refused.refreshing_agents());
    assert_eq!(refused.agents, vec![agent("fake", AuthState::Ok)]);
}

#[test]
fn the_new_conversation_form_reads_its_folders_branch_and_changes() {
    let mut session = ready();
    sent(&mut session);
    session.begin_new_thread("/work");
    let (id, params) = find(&sent(&mut session), "workspace.gitStatus");
    assert_eq!(params["cwd"], "/work");
    // Another folder chosen meanwhile: the late answer is for a form no longer shown.
    session.begin_new_thread("/other");
    let (other, _) = find(&sent(&mut session), "workspace.gitStatus");
    let status = |branch: &str, files: usize| arco_proto::rpc::GitStatusResult {
        is_repo: true,
        root: Some("/repo".into()),
        branch: Some(branch.into()),
        dirty: files > 0,
        files: (0..files)
            .map(|index| arco_proto::rpc::GitFileChange {
                path: format!("f{index}"),
                status: "modified".into(),
                additions: None,
                deletions: None,
                old_path: None,
            })
            .collect(),
    };
    reply(&mut session, id, Ok(Reply::GitStatus(status("main", 3))));
    assert!(session.new_thread.git.is_none());
    reply(&mut session, other, Ok(Reply::GitStatus(status("dev", 2))));
    let git = session.new_thread.git.as_ref().unwrap();
    assert_eq!(git.branch.as_deref(), Some("dev"));
    assert_eq!(git.files.len(), 2);

    // A, B, then A again: the first answer for A comes last and is stale all the same.
    session.begin_new_thread("/a");
    let (first_a, _) = find(&sent(&mut session), "workspace.gitStatus");
    session.begin_new_thread("/b");
    sent(&mut session);
    session.begin_new_thread("/a");
    let (second_a, _) = find(&sent(&mut session), "workspace.gitStatus");
    assert!(session.new_thread.git.is_none(), "nothing shown until the answer");
    reply(&mut session, second_a, Ok(Reply::GitStatus(status("dev", 1))));
    reply(&mut session, first_a, Ok(Reply::GitStatus(status("main", 9))));
    let git = session.new_thread.git.as_ref().unwrap();
    assert_eq!((git.branch.as_deref(), git.files.len()), (Some("dev"), 1));
    // Opening the form again asks again; a failed answer shows no older state.
    session.begin_new_thread("/a");
    let (third_a, _) = find(&sent(&mut session), "workspace.gitStatus");
    reply(&mut session, third_a, Err(Failure::Disconnected));
    assert!(session.new_thread.git.is_none());
}

/// An edit the composer reports before it showed a changed draft lands in the part of the
/// draft it was made in, so text that came back into the draft meanwhile is kept.
#[test]
fn a_late_composer_edit_keeps_what_came_back_into_the_draft() {
    let mut session = Session::new("device-1");
    // A message came back ahead of "old" while the composer still showed "old".
    session.set_draft_text("t", "removed\n\nold");
    assert!(session.edit_draft_text("t", "old", "oldX"));
    assert_eq!(session.draft("t").unwrap().text, "removed\n\noldX");
    // An empty composer: what was typed follows what arrived.
    session.set_draft_text("u", "removed");
    assert!(session.edit_draft_text("u", "", "X"));
    assert_eq!(session.draft("u").unwrap().text, "removed\n\nX");
    session.set_draft_text("v", "/review ");
    assert!(session.edit_draft_text("v", "", "now"));
    assert_eq!(session.draft("v").unwrap().text, "/review now");
    // Up to date, the edit is the text.
    assert!(session.edit_draft_text("v", "/review now", "/review later"));
    assert_eq!(session.draft("v").unwrap().text, "/review later");
    // No single place for it: the draft stays as it is.
    session.set_draft_text("w", "ab ab");
    assert!(!session.edit_draft_text("w", "ab", "abc"));
    assert_eq!(session.draft("w").unwrap().text, "ab ab");
    session.set_draft_text("w", "");
    assert!(!session.edit_draft_text("w", "sent", "sentX"));
    assert_eq!(session.draft("w").unwrap().text, "");
}

/// While the saved drafts cannot be read, nothing goes into a draft or leaves from one; once
/// they are imported they are the drafts as saved, and typing works again.
#[test]
fn held_drafts_take_no_input_until_the_saved_ones_are_imported() {
    let mut session = ready();
    sent(&mut session);
    session.hold_drafts();
    assert!(session.drafts_held());
    session.set_draft_text("t", "typed");
    assert!(session.draft("t").is_none_or(|draft| draft.text.is_empty()));
    assert!(!session.edit_draft_text("t", "", "typed"));
    assert_eq!(
        session.attach_image("t", "image/png", b"png"),
        Err(Refusal::DraftsUnread)
    );
    assert_eq!(session.send(), Err(Refusal::DraftsUnread));
    assert_eq!(session.start_thread(), Err(Refusal::DraftsUnread));
    assert_eq!(session.resend("t"), Err(Refusal::DraftsUnread));
    assert!(sent(&mut session).is_empty());
    session.import_drafts(BTreeMap::from([(
        "t".to_owned(),
        Draft {
            text: "saved".into(),
            ..Default::default()
        },
    )]));
    assert!(!session.drafts_held());
    assert_eq!(session.draft("t").unwrap().text, "saved");
    assert!(session.edit_draft_text("t", "saved", "saved!"));
    assert_eq!(session.draft("t").unwrap().text, "saved!");
}

/// A message that came back without a sure answer and without some of its pictures says both
/// in one notice, so the note to check the conversation is never replaced by the other.
#[test]
fn the_note_to_check_and_the_lost_pictures_come_in_one_notice() {
    let mut session = Session::new("device-1");
    session.import_drafts(BTreeMap::from([(
        "t".to_owned(),
        Draft {
            returning: vec![crate::session::Returning {
                token: "x1".into(),
                text: "Look at this".into(),
                files: Vec::new(),
                images: Vec::new(),
                lost: 1,
            }],
            ..Default::default()
        },
    )]));
    let notices = session.take_notices();
    assert_eq!(notices.len(), 1);
    assert!(notices[0].text.contains("查看会话"), "{}", notices[0].text);
    assert!(notices[0].text.contains("图片"), "{}", notices[0].text);
    assert_eq!(session.draft("t").unwrap().text, "Look at this");
}

/// An `agents.refresh` answered after the host's newer agent events does not take the agents
/// back to older limits; without such events its answer is the list.
#[test]
fn a_late_refresh_answer_keeps_the_newer_limits_of_an_event() {
    let at = |id: &str, updated: i64| AgentInfo {
        rate_limits_updated_at: Some(updated),
        ..agent(id, AuthState::Ok)
    };
    let mut session = ready();
    let (list, _) = find(&sent(&mut session), "agents.list");
    reply(
        &mut session,
        list,
        Ok(Reply::Agents(arco_proto::rpc::AgentsResult {
            agents: vec![at("a", 50)],
            sign_ins: Vec::new(),
        })),
    );
    session.refresh_agents().unwrap();
    let (refresh, _) = find(&sent(&mut session), "agents.refresh");
    session.on_net(NetEvent::Event(Box::new(ServerEvent::AgentChanged {
        agent: at("a", 200),
    })));
    reply(
        &mut session,
        refresh,
        Ok(Reply::Agents(arco_proto::rpc::AgentsResult {
            agents: vec![at("a", 100), at("b", 100)],
            sign_ins: Vec::new(),
        })),
    );
    let updated = |session: &Session, id: &str| {
        session
            .agents
            .iter()
            .find(|agent| agent.id == id)
            .and_then(|agent| agent.rate_limits_updated_at)
    };
    assert_eq!(updated(&session, "a"), Some(200));
    assert_eq!(updated(&session, "b"), Some(100), "an agent only the answer knows");
    assert!(!session.refreshing_agents());
    // No event meanwhile: the answer is the list.
    session.refresh_agents().unwrap();
    let (refresh, _) = find(&sent(&mut session), "agents.refresh");
    reply(
        &mut session,
        refresh,
        Ok(Reply::Agents(arco_proto::rpc::AgentsResult {
            agents: vec![at("a", 300)],
            sign_ins: Vec::new(),
        })),
    );
    assert_eq!(session.agents.len(), 1);
    assert_eq!(updated(&session, "a"), Some(300));
}

/// A full list of agents sent while an answer was on its way decides which agents there are,
/// and an event about one agent leaves the answer's news about the others alone.
#[test]
fn a_late_agents_answer_keeps_what_events_settled_and_nothing_more() {
    let with = |id: &str, auth: AuthState| agent(id, auth);
    let mut session = ready();
    let (list, _) = find(&sent(&mut session), "agents.list");
    reply(
        &mut session,
        list,
        Ok(Reply::Agents(arco_proto::rpc::AgentsResult {
            agents: vec![with("a", AuthState::Required), with("b", AuthState::Required)],
            sign_ins: Vec::new(),
        })),
    );
    let ids = |session: &Session| -> Vec<String> {
        session.agents.iter().map(|agent| agent.id.clone()).collect()
    };
    let auth = |session: &Session, id: &str| {
        session
            .agents
            .iter()
            .find(|agent| agent.id == id)
            .map(|agent| agent.auth.state)
    };
    // The host lists only a while the refresh is on its way: b stays gone.
    session.refresh_agents().unwrap();
    let (refresh, _) = find(&sent(&mut session), "agents.refresh");
    session.on_net(NetEvent::Event(Box::new(ServerEvent::AgentsUpdated {
        agents: vec![with("a", AuthState::Required), with("c", AuthState::Required)],
    })));
    reply(
        &mut session,
        refresh,
        Ok(Reply::Agents(arco_proto::rpc::AgentsResult {
            agents: vec![with("a", AuthState::Ok), with("b", AuthState::Ok)],
            sign_ins: Vec::new(),
        })),
    );
    assert_eq!(ids(&session), ["a", "c"]);
    // Only c changed meanwhile: the answer's sign-in of a counts, c keeps what its event said.
    session.refresh_agents().unwrap();
    let (refresh, _) = find(&sent(&mut session), "agents.refresh");
    session.on_net(NetEvent::Event(Box::new(ServerEvent::AgentChanged {
        agent: with("c", AuthState::Ok),
    })));
    reply(
        &mut session,
        refresh,
        Ok(Reply::Agents(arco_proto::rpc::AgentsResult {
            agents: vec![with("a", AuthState::Ok), with("c", AuthState::Required)],
            sign_ins: Vec::new(),
        })),
    );
    assert_eq!(auth(&session, "a"), Some(AuthState::Ok));
    assert_eq!(auth(&session, "c"), Some(AuthState::Ok));
}

/// Opening the form again while offline shows no branch from before, and the connection asks
/// for it once it is ready again.
#[test]
fn the_form_asks_for_its_branch_again_after_a_reconnect() {
    let status = |branch: &str| arco_proto::rpc::GitStatusResult {
        is_repo: true,
        root: Some("/a".into()),
        branch: Some(branch.into()),
        dirty: false,
        files: Vec::new(),
    };
    let mut session = ready();
    sent(&mut session);
    session.begin_new_thread("/a");
    let (asked, _) = find(&sent(&mut session), "workspace.gitStatus");
    reply(&mut session, asked, Ok(Reply::GitStatus(status("main"))));
    assert!(session.new_thread.git.is_some());
    session.on_net(NetEvent::Connecting { attempt: 1 });
    session.begin_new_thread("/a");
    assert!(session.new_thread.git.is_none(), "nothing from before the drop");
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    let (asked, params) = find(&sent(&mut session), "workspace.gitStatus");
    assert_eq!(params["cwd"], "/a");
    reply(&mut session, asked, Ok(Reply::GitStatus(status("dev"))));
    assert_eq!(
        session.new_thread.git.as_ref().unwrap().branch.as_deref(),
        Some("dev")
    );
}

/// The changes tab asks each listed project for its Git state; an answer to an older asking
/// counts no more, and a reconnect asks again once the tab was used.
#[test]
fn the_changes_tab_reads_each_projects_git_state() {
    let project = |path: &str, activity: i64| -> arco_proto::Project {
        serde_json::from_value(serde_json::json!({
            "path": path, "name": path.trim_start_matches('/'), "exists": true, "pinned": false,
            "hidden": false, "threadCount": 1, "lastActivityAt": activity,
            "rootThreadCount": 1, "lastRootActivityAt": activity
        }))
        .unwrap()
    };
    let status = |branch: &str| arco_proto::rpc::GitStatusResult {
        is_repo: true,
        root: Some("/a".into()),
        branch: Some(branch.into()),
        dirty: false,
        files: Vec::new(),
    };
    let mut session = ready();
    sent(&mut session);
    session.projects = vec![project("/a", 1), project("/b", 2)];
    session.ask_changes();
    let first = sent(&mut session);
    let asked: Vec<String> = first
        .iter()
        .filter(|(_, method, _)| method == "workspace.gitStatus")
        .map(|(_, _, params)| params["cwd"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(asked, ["/b", "/a"], "the newest first");
    assert!(matches!(
        session.changes.by_project.get("/a"),
        Some(crate::session::ProjectChanges::Loading)
    ));
    // Asked again before the answers: the first ones are stale.
    session.ask_changes();
    let second = sent(&mut session);
    for (id, _, _) in first {
        reply(&mut session, id, Ok(Reply::GitStatus(status("old"))));
    }
    assert!(matches!(
        session.changes.by_project.get("/a"),
        Some(crate::session::ProjectChanges::Loading)
    ));
    for (id, _, _) in second {
        reply(&mut session, id, Ok(Reply::GitStatus(status("main"))));
    }
    assert!(matches!(
        session.changes.by_project.get("/a"),
        Some(crate::session::ProjectChanges::Ready(git)) if git.branch.as_deref() == Some("main")
    ));
    session.on_net(NetEvent::Connecting { attempt: 1 });
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    assert_eq!(
        sent(&mut session)
            .iter()
            .filter(|(_, method, _)| method == "workspace.gitStatus")
            .count(),
        2
    );
}

#[test]
fn the_changes_tab_opened_offline_asks_once_connected_and_about_late_projects() {
    let project = |path: &str, activity: i64| -> arco_proto::Project {
        serde_json::from_value(serde_json::json!({
            "path": path, "name": path.trim_start_matches('/'), "exists": true, "pinned": false,
            "hidden": false, "threadCount": 1, "lastActivityAt": activity,
            "rootThreadCount": 1, "lastRootActivityAt": activity
        }))
        .unwrap()
    };
    let asked = |session: &mut Session| -> Vec<String> {
        sent(session)
            .iter()
            .filter(|(_, method, _)| method == "workspace.gitStatus")
            .map(|(_, _, params)| params["cwd"].as_str().unwrap().to_owned())
            .collect()
    };
    let mut session = ready();
    sent(&mut session);
    session.on_net(NetEvent::Connecting { attempt: 1 });
    // Opened while reconnecting: nothing can be asked yet.
    session.ask_changes();
    assert!(asked(&mut session).is_empty());
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    // Connected before the projects arrived: nothing to ask about yet.
    assert!(asked(&mut session).is_empty());
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ProjectsUpdated {
        projects: vec![project("/a", 1), project("/b", 2)],
    })));
    assert_eq!(asked(&mut session), ["/b", "/a"]);
    // A later update asks only about projects without an answer on its way.
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ProjectsUpdated {
        projects: vec![project("/a", 1), project("/b", 3), project("/c", 4)],
    })));
    assert_eq!(asked(&mut session), ["/c"]);
}

#[test]
fn project_loading_failure_and_retry_are_distinct_from_an_empty_list() {
    let mut session = ready();
    let (first, _) = find(&sent(&mut session), "projects.list");
    assert!(session.loading_projects());
    reply(&mut session, first, Err(rpc_error(ErrorCode::Busy)));
    assert!(!session.loading_projects());
    assert!(session.projects_failed());
    session.refresh();
    let (next, _) = find(&sent(&mut session), "projects.list");
    assert!(session.loading_projects());
    reply(&mut session, next, Ok(Reply::Projects(arco_proto::rpc::ProjectsResult {
        projects: Vec::new(),
    })));
    assert!(!session.loading_projects());
    assert!(!session.projects_failed());
}
