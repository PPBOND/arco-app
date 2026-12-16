//! State tests driven by the frames the host sends. Nothing here opens a socket.

use std::collections::BTreeMap;

use arco_proto::{
    AgentAuth, AgentCapabilities, AgentInfo, AgentKind, AuthState, ConfigCategory, ConfigChoice,
    ConfigOption, ContentBlock, InteractionRequest, Item, ItemKind, PermissionOption,
    PermissionOptionKind, Question, QuestionChoice, RequestBody, RequestResolution, ThreadEvent,
    ThreadSource, ThreadStatus, ThreadSummary, ThreadUsage,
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
        version: "1.1.3".into(),
        protocol_version: 1,
        platform: "windows".into(),
        hostname: "desk".into(),
        home_dir: "C:/Users/me".into(),
        data_dir: "C:/Users/me/.arco".into(),
        remote_client: true,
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
    }
}

fn snapshot(id: &str, items: Vec<Item>, seq: u64, has_more: bool) -> ThreadOpenResult {
    ThreadOpenResult {
        thread: summary(id, "/work", ThreadStatus::Idle),
        items,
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
        version: None,
        auth: AgentAuth {
            state: auth,
            methods: Vec::new(),
            account: None,
            provider: None,
            endpoint: None,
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
fn sent(session: &mut Session) -> Vec<(u64, String, Value)> {
    session
        .take_outbox()
        .into_iter()
        .map(|outgoing| {
            let frame: Value = serde_json::from_str(&outgoing.text).unwrap();
            assert_eq!(frame["id"].as_u64(), Some(outgoing.id));
            (
                outgoing.id,
                frame["method"].as_str().unwrap().to_owned(),
                frame["params"].clone(),
            )
        })
        .collect()
}

fn find(requests: &[(u64, String, Value)], method: &str) -> (u64, Value) {
    let (id, _, params) = requests
        .iter()
        .find(|(_, name, _)| name == method)
        .unwrap_or_else(|| panic!("{method} not sent in {requests:?}"));
    (*id, params.clone())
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

fn event(session: &mut Session, thread_id: &str, seq: u64, event: ThreadEvent) {
    session.on_net(NetEvent::Event(Box::new(ServerEvent::Thread {
        thread_id: thread_id.into(),
        seq,
        event,
    })));
}

fn ready() -> Session {
    let mut session = Session::new("device-1");
    session.on_net(NetEvent::Ready { info: info() });
    session
}

/// A connected session showing `thread_id` with `items` at `seq`.
fn viewing(thread_id: &str, items: Vec<Item>, seq: u64) -> Session {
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
            "threads.list"
        ]
    );
    assert_eq!(requests[0].2, serde_json::json!({"visible": true}));
    assert_eq!(requests[3].2["includeChildren"], false);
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
    session.on_net(NetEvent::Ready { info: info() });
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
    let draft = session.draft("fake:a").unwrap();
    assert_eq!(
        draft.attempt.as_ref().unwrap().delivery,
        Delivery::Unconfirmed
    );
    assert_eq!(draft.text, "Ship it");
    session.set_draft_text("fake:a", "edited while unconfirmed");
    assert_eq!(session.draft("fake:a").unwrap().text, "Ship it");
    assert_eq!(session.send(), Err(Refusal::Offline));

    session.on_net(NetEvent::Ready { info: info() });
    let requests = sent(&mut session);
    let sends: Vec<_> = requests
        .iter()
        .filter(|(_, method, _)| method == "threads.send")
        .collect();
    assert_eq!(sends.len(), 1);
    assert_eq!(sends[0].2["recoverOnly"], true);
    assert_eq!(sends[0].2["clientMessageId"], message_id.as_str());
    find(&requests, "threads.open");
    reply(&mut session, sends[0].0, Ok(Reply::Empty));
    assert_eq!(session.draft("fake:a"), None);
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
    assert_eq!(session.send(), Err(Refusal::Busy));
    assert!(sent(&mut session).is_empty());

    session.release_unknown("fake:a");
    assert_eq!(session.draft("fake:a").unwrap().text, "Retry me");
    session.send().unwrap();
    let (_, params) = find(&sent(&mut session), "threads.send");
    assert_ne!(params["clientMessageId"], message_id);
    assert!(params.get("recoverOnly").is_none());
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
        params["resolution"]["answers"]["multi"],
        serde_json::json!(["Red", "Blue", "teal"])
    );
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
        "chosen"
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
    let (_, params) = find(&sent(&mut session), "agents.options");
    assert_eq!(params["selected"], serde_json::json!({"model": "chosen"}));
    assert_eq!(session.start_thread(), Err(Refusal::Empty));
    session.set_draft_text(NEW_THREAD, "Fix the bug");
    session.attach_file(NEW_THREAD, "src/lib.rs");
    assert_eq!(
        session.draft(NEW_THREAD).unwrap().text,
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
    assert_eq!(session.draft(NEW_THREAD), None);
    assert_eq!(session.take_started().as_deref(), Some("fake:live"));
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
    restarted.on_net(NetEvent::Ready { info: info() });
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
    assert_eq!(params, serde_json::json!({"cwd": "/work", "path": ""}));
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
    session.interrupt().unwrap();
    assert_eq!(session.interrupt(), Err(Refusal::Busy));
    let (id, params) = find(&sent(&mut session), "threads.interrupt");
    assert_eq!(params, serde_json::json!({"threadId": "fake:a"}));
    reply(&mut session, id, Ok(Reply::Empty));
    session.interrupt().unwrap();
}

#[test]
fn file_blocks_follow_the_mention_text() {
    let mut session = viewing("fake:a", Vec::new(), 1);
    session.attach_file("fake:a", "README.md");
    session.attach_file("fake:a", "README.md");
    let draft = session.draft("fake:a").unwrap();
    assert_eq!(draft.files, ["README.md"]);
    assert_eq!(
        draft.content(),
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
