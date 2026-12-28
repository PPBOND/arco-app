//! Session tests of the workflow runs and templates, driven by recorded replies.

use serde_json::{Value, json};

use super::*;
use crate::{rpc::decode, workflows::progress};

fn ready() -> Session {
    let mut session = Session::new("device-1");
    session.on_net(NetEvent::Ready {
        info: serde_json::from_value(json!({
            "version": "1.1.9", "protocolVersion": 1, "platform": "windows", "hostname": "desk",
            "homeDir": "C:/Users/me", "dataDir": "C:/Users/me/.arco", "remoteClient": true
        }))
        .unwrap(),
        device_id: None,
    });
    session.take_outbox();
    session
}

fn only(session: &mut Session, method: &str) -> (u64, Value) {
    let mut requests = session.take_outbox();
    assert_eq!(requests.len(), 1, "{requests:?}");
    let request = requests.remove(0);
    assert_eq!(request.method, method);
    (request.id, request.params)
}

fn answer(session: &mut Session, id: u64, kind: WorkKind, body: Value) {
    let raw = serde_json::value::to_raw_value(&body).unwrap();
    let result = decode(ReplyKind::Work(kind), Some(&raw));
    session.on_net(NetEvent::Reply { id, result });
}

fn run(id: &str, cwd: &str, status: &str, created_at: i64) -> Value {
    json!({
        "id": id, "cwd": cwd, "task": null, "status": status, "archived": false,
        "createdAt": created_at, "updatedAt": created_at, "sendBacks": {},
        "template": {
            "id": "t", "name": "Review", "updatedAt": 5,
            "steps": [
                { "id": "build", "title": "Build", "kind": "agent", "prompt": "Do it", "agentId": "codex", "next": ["accept"] },
                { "id": "accept", "title": "Accept", "kind": "human", "prompt": "Good?", "sendBack": ["build"], "sendBackLimit": 3 }
            ]
        },
        "steps": [
            { "stepId": "build", "status": "done", "threadId": "codex:1", "cwd": null, "rounds": 1, "sentBack": 0,
              "sendBackUsed": 0, "feedback": [], "result": "done" },
            { "stepId": "accept", "status": "awaiting_decision", "threadId": null, "cwd": null, "rounds": 0,
              "sentBack": 0, "sendBackUsed": 0, "feedback": [], "result": null }
        ],
        "attention": [{ "stepId": "accept", "reason": "Waits for you", "remedy": "decide" }]
    })
}

fn ids(session: &Session) -> Vec<&str> {
    session
        .workflows
        .runs
        .iter()
        .map(|run| run.id.as_str())
        .collect()
}

#[test]
fn the_list_pages_and_leaves_out_what_it_cannot_read() {
    let mut session = ready();
    session.show_workflows(None);
    let (first, params) = only(&mut session, "workflows.list");
    assert!(params.get("projectPath").is_none_or(Value::is_null));
    let mut unknown = run("future", "/a", "running", 8);
    unknown["status"] = json!("levitating");
    answer(
        &mut session,
        first,
        WorkKind::Workflows,
        json!({ "runs": [run("b", "/b", "running", 9), unknown, run("a", "/a", "done", 7)], "nextBefore": "a" }),
    );
    assert_eq!(ids(&session), ["b", "a"]);
    assert!(session.workflows.has_more() && session.workflows.loaded);
    assert_eq!(progress(&session.workflows.runs[0]), (1, 2));

    session.more_workflows();
    let (second, params) = only(&mut session, "workflows.list");
    assert_eq!(params["beforeId"], "a");
    // The same cursor again would page forever.
    answer(
        &mut session,
        second,
        WorkKind::Workflows,
        json!({ "runs": [run("a", "/a", "done", 7), run("old", "/a", "done", 1)], "nextBefore": "a" }),
    );
    assert_eq!(ids(&session), ["b", "a", "old"]);
    assert!(!session.workflows.has_more());

    // Another project's list starts empty, and a late answer of the old one stays out.
    session.refresh_workflows();
    let (late, _) = only(&mut session, "workflows.list");
    session.show_workflows(Some("/a".into()));
    let (scoped, params) = only(&mut session, "workflows.list");
    assert_eq!(params["projectPath"], "/a");
    answer(
        &mut session,
        late,
        WorkKind::Workflows,
        json!({ "runs": [run("b", "/b", "running", 9)] }),
    );
    assert!(session.workflows.runs.is_empty() && session.workflows.loading);
    answer(
        &mut session,
        scoped,
        WorkKind::Workflows,
        json!({ "runs": [run("a", "/a", "done", 7)] }),
    );
    assert_eq!(ids(&session), ["a"]);
}

#[test]
fn events_keep_the_list_current() {
    let mut session = ready();
    session.show_workflows(Some("/a".into()));
    let (first, _) = only(&mut session, "workflows.list");
    answer(
        &mut session,
        first,
        WorkKind::Workflows,
        json!({ "runs": [run("old", "/a", "running", 3)] }),
    );
    let mut event = |value: Value| {
        let run = serde_json::from_value(value).unwrap();
        session.on_net(NetEvent::Event(Box::new(ServerEvent::WorkflowUpdated {
            run,
        })));
    };
    event(run("new", "/a", "needs_attention", 5));
    event(run("elsewhere", "/b", "running", 6));
    let mut done = run("old", "/a", "done", 3);
    done["updatedAt"] = json!(9);
    event(done.clone());
    // An event made before the last one must not undo it.
    event(run("old", "/a", "running", 3));
    assert_eq!(ids(&session), ["new", "old"]);
    assert_eq!(session.workflows.waiting(), 1);
    assert_eq!(
        session.workflows.runs[1].status,
        arco_proto::rpc::WorkflowRunStatus::Done
    );
    let mut archived = done;
    archived["archived"] = json!(true);
    let run = serde_json::from_value(archived).unwrap();
    session.on_net(NetEvent::Event(Box::new(ServerEvent::WorkflowUpdated {
        run,
    })));
    assert_eq!(ids(&session), ["new"]);
}

#[test]
fn a_decision_names_the_step_and_a_second_one_waits() {
    let mut session = ready();
    session.show_workflows(None);
    let (first, _) = only(&mut session, "workflows.list");
    answer(
        &mut session,
        first,
        WorkKind::Workflows,
        json!({ "runs": [run("a", "/a", "needs_attention", 3)] }),
    );

    assert_eq!(
        session.act_on_step("a", "accept", StepAction::SendBack("  ".into())),
        Err(Refusal::Empty)
    );
    assert_eq!(
        session.act_on_step("a", "gone", StepAction::Approve),
        Err(Refusal::NotPending)
    );
    session
        .act_on_step("a", "accept", StepAction::SendBack(" 标题太短 ".into()))
        .unwrap();
    let (sent, params) = only(&mut session, "workflows.decide");
    assert_eq!(
        params,
        json!({ "runId": "a", "stepId": "accept", "decision": "send_back", "note": "标题太短" })
    );
    assert_eq!(
        session.act_on_step("a", "accept", StepAction::Approve),
        Err(Refusal::Busy)
    );
    let mut after = run("a", "/a", "running", 3);
    after["updatedAt"] = json!(4);
    answer(
        &mut session,
        sent,
        WorkKind::Workflow,
        json!({ "run": after }),
    );
    assert_eq!(session.workflows.waiting(), 0);

    session
        .act_on_step("a", "accept", StepAction::AllowAnotherRound)
        .unwrap();
    let (sent, params) = only(&mut session, "workflows.setLimit");
    assert_eq!(params["limit"], 4);
    // Refused by the host: the user is told and the list is read again.
    session.on_net(NetEvent::Reply {
        id: sent,
        result: Err(Failure::Rpc {
            code: ErrorCode::BadRequest,
            message: "already decided".into(),
        }),
    });
    assert!(session.take_notices()[0].text.contains("already decided"));
    only(&mut session, "workflows.list");
}

#[test]
fn a_run_starts_from_a_template_once() {
    let mut session = ready();
    assert_eq!(
        session.start_workflow("t", "/a", "x"),
        Err(Refusal::UnknownOption)
    );
    session.load_workflow_templates();
    let (asked, _) = only(&mut session, "workflows.templates");
    let template = run("a", "/a", "done", 1)["template"].clone();
    answer(
        &mut session,
        asked,
        WorkKind::WorkflowTemplates,
        json!({ "templates": [template] }),
    );
    session.start_workflow("t", "/a", " 修好它 ").unwrap();
    assert_eq!(session.start_workflow("t", "/a", ""), Err(Refusal::Busy));
    let (sent, params) = only(&mut session, "workflows.start");
    assert_eq!(params["templateUpdatedAt"], 5);
    assert_eq!(params["task"], "修好它");
    answer(
        &mut session,
        sent,
        WorkKind::Workflow,
        json!({ "run": run("fresh", "/a", "running", 9) }),
    );
    assert_eq!(session.take_started_workflow().as_deref(), Some("fresh"));
    assert_eq!(session.take_started_workflow(), None);
    assert_eq!(ids(&session), ["fresh"]);
    assert!(!session.workflows.starting);
}

#[test]
fn a_host_without_workflows_says_so() {
    let mut session = ready();
    session.show_workflows(None);
    let (asked, _) = only(&mut session, "workflows.list");
    session.on_net(NetEvent::Reply {
        id: asked,
        result: Err(Failure::Rpc {
            code: ErrorCode::NotFound,
            message: "Unknown RPC method: workflows.list".into(),
        }),
    });
    assert!(session.workflows.error.as_deref().unwrap().contains("更新"));
    assert!(!session.workflows.loading && session.take_notices().is_empty());
}
