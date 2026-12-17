//! Session tests of search, conversation and project changes, folders, Git history and the
//! device view, driven by recorded replies. Nothing here opens a socket.

use arco_proto::{
    ThreadSource, ThreadStatus,
    rpc::{
        AppInfo, GitCommitResult, GitLogResult, SearchHit, ThreadResult, ThreadsListResult,
        WorktreesResult,
    },
};
use serde_json::{Value, json};

use super::*;
use crate::workbench::WorkReply;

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

fn ready() -> Session {
    let mut session = Session::new("device-1");
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    sent(&mut session);
    session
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

/// The one request sent since the last look.
fn only(session: &mut Session, method: &str) -> (u64, Value) {
    let requests = sent(session);
    assert_eq!(requests.len(), 1, "{requests:?}");
    let (id, name, params) = requests.into_iter().next().unwrap();
    assert_eq!(name, method);
    (id, params)
}

fn reply(session: &mut Session, id: u64, result: Result<Reply, Failure>) {
    session.on_net(NetEvent::Reply { id, result });
}

fn work(reply: WorkReply) -> Result<Reply, Failure> {
    Ok(Reply::Work(Box::new(reply)))
}

fn summary(id: &str, cwd: &str) -> ThreadSummary {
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
        status: ThreadStatus::Idle,
        live: false,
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

fn project(path: &str, hidden: bool) -> Project {
    serde_json::from_value(json!({
        "path": path, "name": path.trim_start_matches('/'), "exists": true, "pinned": false,
        "hidden": hidden, "threadCount": 1, "lastActivityAt": 1
    }))
    .unwrap()
}

fn hit(id: &str, cwd: &str) -> SearchHit {
    SearchHit {
        thread: summary(id, cwd),
        item_id: None,
        snippet: format!("<mark>{id}</mark>"),
    }
}

fn errors(session: &mut Session) -> Vec<String> {
    session
        .take_notices()
        .into_iter()
        .filter(|notice| notice.kind == NoticeKind::Error)
        .map(|notice| notice.text)
        .collect()
}

#[test]
fn typing_supersedes_the_search_and_late_answers_are_dropped() {
    let mut session = ready();
    session.search_threads("  bug ", None);
    let (first, params) = only(&mut session, "search.threads");
    assert_eq!(
        params,
        json!({"query": "bug", "limit": SEARCH_LIMIT, "includeHidden": null,
            "includeInternal": null, "interactive": true})
    );
    // The same text again sends nothing.
    session.search_threads("bug", None);
    assert!(sent(&mut session).is_empty());
    session.search_threads("bugs", None);
    let (second, _) = only(&mut session, "search.threads");
    reply(
        &mut session,
        first,
        work(WorkReply::Search(vec![hit("old", "/w")])),
    );
    assert!(
        session.workbench.search.loading,
        "the first answer is stale"
    );
    assert!(session.workbench.search.hits.is_empty());
    reply(
        &mut session,
        second,
        work(WorkReply::Search(vec![hit("new", "/w")])),
    );
    assert!(!session.workbench.search.loading);
    assert_eq!(session.workbench.search.hits[0].thread.id, "new");

    // Clearing the field after an answer drops the hits; nothing runs on the host.
    session.search_threads("", None);
    assert!(sent(&mut session).is_empty());
    assert!(session.workbench.search.hits.is_empty());
    // Clearing it while a search runs cancels that one on the host.
    session.search_threads("x", None);
    sent(&mut session);
    session.search_threads(" ", None);
    let (cancel, params) = only(&mut session, "search.threads");
    assert_eq!(params["query"], "");
    assert_eq!(params["interactive"], true);
    reply(
        &mut session,
        cancel,
        work(WorkReply::Search(vec![hit("x", "/w")])),
    );
    assert!(session.workbench.search.hits.is_empty());
}

#[test]
fn a_project_search_asks_for_more_and_keeps_its_own_hits() {
    let mut session = ready();
    session.search_threads("fix", Some("/one".into()));
    let (id, params) = only(&mut session, "search.threads");
    assert_eq!(params["limit"], SCOPED_SEARCH_LIMIT);
    reply(
        &mut session,
        id,
        work(WorkReply::Search(vec![hit("a", "/one"), hit("b", "/two")])),
    );
    let shown: Vec<_> = session
        .workbench
        .search
        .shown()
        .map(|hit| hit.thread.id.clone())
        .collect();
    assert_eq!(shown, ["a"]);
    // Widening the same text to every project searches again.
    session.search_threads("fix", None);
    let (late, params) = only(&mut session, "search.threads");
    assert_eq!(params["limit"], SEARCH_LIMIT);
    // Leaving while it runs cancels it, and its answer lands nowhere.
    session.end_search();
    let (_, params) = only(&mut session, "search.threads");
    assert_eq!(params["query"], "");
    reply(
        &mut session,
        late,
        work(WorkReply::Search(vec![hit("c", "/one")])),
    );
    assert!(session.workbench.search.hits.is_empty());
    assert!(session.workbench.search.query.is_empty());
}

#[test]
fn hits_follow_changes_and_deletions_of_their_conversations() {
    let mut session = ready();
    session.search_threads("a", None);
    let (id, _) = only(&mut session, "search.threads");
    reply(
        &mut session,
        id,
        work(WorkReply::Search(vec![hit("a", "/w"), hit("b", "/w")])),
    );
    let mut renamed = summary("a", "/w");
    renamed.title = "Renamed".into();
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
        threads: vec![renamed],
    })));
    assert_eq!(session.workbench.search.hits[0].thread.title, "Renamed");
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsRemoved {
        thread_ids: vec!["b".into()],
    })));
    assert_eq!(session.workbench.search.hits.len(), 1);
}

#[test]
fn conversation_changes_wait_for_the_host_and_update_the_lists() {
    let mut session = ready();
    session.recent = vec![summary("t", "/w"), summary("u", "/w")];
    assert_eq!(session.rename_thread("t", "  "), Err(Refusal::Empty));
    assert!(sent(&mut session).is_empty());

    session.rename_thread("t", "  New name ").unwrap();
    let (id, params) = only(&mut session, "threads.update");
    assert_eq!(
        params,
        json!({"threadId": "t", "title": "New name", "archived": null, "pinned": null})
    );
    assert_eq!(session.pin_thread("t", true), Err(Refusal::Busy));
    let mut renamed = summary("t", "/w");
    renamed.title = "New name".into();
    reply(
        &mut session,
        id,
        Ok(Reply::Thread(ThreadResult { thread: renamed })),
    );
    assert_eq!(session.find_summary("t").unwrap().title, "New name");

    // A refused pin says why and frees the conversation for another try.
    session.pin_thread("t", true).unwrap();
    let (id, params) = only(&mut session, "threads.update");
    assert_eq!(params["pinned"], true);
    reply(
        &mut session,
        id,
        Err(Failure::Rpc {
            code: ErrorCode::NotFound,
            message: "Unknown thread".into(),
        }),
    );
    assert_eq!(errors(&mut session), ["没能置顶：Unknown thread"]);

    // Archiving takes it out of the home's lists once the host confirms.
    session.archive_thread("t", true).unwrap();
    let (id, params) = only(&mut session, "threads.update");
    assert_eq!(params["archived"], true);
    let mut archived = summary("t", "/w");
    archived.archived = true;
    reply(
        &mut session,
        id,
        Ok(Reply::Thread(ThreadResult { thread: archived })),
    );
    assert!(session.recent.iter().all(|thread| thread.id != "t"));
    assert!(
        session
            .take_notices()
            .iter()
            .any(|n| n.text.contains("已归档"))
    );

    // Deleting never purges: the host keeps the records.
    session.delete_thread("u").unwrap();
    let (id, params) = only(&mut session, "threads.setDeleted");
    assert_eq!(params, json!({"threadId": "u", "deleted": true}));
    reply(&mut session, id, Ok(Reply::Empty));
    assert!(session.recent.is_empty());
    assert!(session.workbench.changing.is_empty());
}

#[test]
fn deleting_the_open_conversation_closes_it_with_one_notice() {
    let mut session = ready();
    session.recent = vec![summary("t", "/w"), summary("u", "/w")];
    session.open_thread("t");
    sent(&mut session);
    session.take_notices();
    session.delete_thread("t").unwrap();
    let (id, _) = only(&mut session, "threads.setDeleted");
    // The host announces the removal before it answers: the conversation closes quietly.
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsRemoved {
        thread_ids: vec!["t".into()],
    })));
    assert!(session.thread.is_none());
    assert!(session.take_notices().is_empty());
    reply(&mut session, id, Ok(Reply::Empty));
    let notices: Vec<_> = session
        .take_notices()
        .into_iter()
        .map(|notice| notice.text)
        .collect();
    assert_eq!(notices, ["已删除。"]);

    // An answer ahead of the announcement closes it as well, without `threads.close`.
    session.open_thread("u");
    sent(&mut session);
    session.delete_thread("u").unwrap();
    let (id, _) = only(&mut session, "threads.setDeleted");
    reply(&mut session, id, Ok(Reply::Empty));
    assert!(session.thread.is_none());
    assert!(sent(&mut session).is_empty());

    // A conversation removed on the computer is announced.
    session.recent = vec![summary("v", "/w")];
    session.open_thread("v");
    sent(&mut session);
    session.take_notices();
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsRemoved {
        thread_ids: vec!["v".into()],
    })));
    assert!(session.thread.is_none());
    let notices: Vec<_> = session
        .take_notices()
        .into_iter()
        .map(|notice| notice.text)
        .collect();
    assert_eq!(notices, ["这个会话已在电脑上删除。"]);
}

#[test]
fn changes_need_a_connection() {
    let mut session = Session::new("device-1");
    assert_eq!(session.rename_thread("t", "x"), Err(Refusal::Offline));
    assert_eq!(session.delete_thread("t"), Err(Refusal::Offline));
    assert_eq!(session.hide_project("/w", true), Err(Refusal::Offline));
    session.search_threads("x", None);
    assert!(session.take_outbox().is_empty());
    assert!(session.workbench.search.error.is_some());
}

#[test]
fn a_failure_reminder_is_cleared_for_the_failure_shown() {
    let mut session = ready();
    let mut failed = summary("t", "/w");
    failed.status = ThreadStatus::Error;
    failed.unseen_failure_id = Some("f-2".into());
    session.recent = vec![failed];
    session.acknowledge_failure("t").unwrap();
    let (id, params) = only(&mut session, "threads.acknowledgeFailure");
    assert_eq!(params, json!({"threadId": "t", "failureId": "f-2"}));
    let mut seen = summary("t", "/w");
    seen.status = ThreadStatus::Error;
    reply(
        &mut session,
        id,
        Ok(Reply::Thread(ThreadResult { thread: seen })),
    );
    assert!(session.recent[0].unseen_failure_id.is_none());
    assert_eq!(session.acknowledge_failure("t"), Err(Refusal::NotPending));
}

#[test]
fn the_archived_list_reads_pages_until_it_has_a_screenful() {
    let mut session = ready();
    session.show_archived(Some("/w".into()));
    let (id, params) = only(&mut session, "threads.list");
    assert_eq!(params["projectPath"], "/w");
    assert_eq!(params["includeArchived"], true);
    assert_eq!(params["includeChildren"], false);
    assert_eq!(params["limit"], ARCHIVED_PAGE);
    let mut old = summary("old", "/w");
    old.archived = true;
    reply(
        &mut session,
        id,
        Ok(Reply::ThreadsList(ThreadsListResult {
            threads: vec![summary("live", "/w"), old],
            next_cursor: Some("c1".into()),
        })),
    );
    // Only one archived conversation so far: the next page follows on its own.
    let (id, params) = only(&mut session, "threads.list");
    assert_eq!(params["cursor"], "c1");
    reply(
        &mut session,
        id,
        Ok(Reply::ThreadsList(ThreadsListResult {
            threads: Vec::new(),
            next_cursor: None,
        })),
    );
    assert!(sent(&mut session).is_empty());
    let archived = &session.workbench.archived;
    assert!(archived.loaded && !archived.loading && !archived.has_more());
    assert_eq!(archived.threads.len(), 1);

    // Restoring takes it off the list.
    session.archive_thread("old", false).unwrap();
    let (id, _) = only(&mut session, "threads.update");
    reply(
        &mut session,
        id,
        Ok(Reply::Thread(ThreadResult {
            thread: summary("old", "/w"),
        })),
    );
    assert!(session.workbench.archived.threads.is_empty());
}

#[test]
fn project_changes_update_the_project_and_hide_its_conversations() {
    let mut session = ready();
    session.projects = vec![project("/w", false), project("/x", false)];
    session.recent = vec![summary("t", "/w"), summary("u", "/x")];
    session.hide_project("/w", true).unwrap();
    let (id, params) = only(&mut session, "projects.update");
    assert_eq!(
        params,
        json!({"path": "/w", "name": null, "pinned": null, "hidden": true})
    );
    assert_eq!(session.rename_project("/w", "x"), Err(Refusal::Busy));
    reply(
        &mut session,
        id,
        work(WorkReply::Project(Box::new(project("/w", true)))),
    );
    assert_eq!(session.visible_projects().count(), 1);
    let ids: Vec<_> = session.recent.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["u"]);

    // Shown again, its conversations come back with fresh lists.
    session.hide_project("/w", false).unwrap();
    let (id, _) = only(&mut session, "projects.update");
    reply(
        &mut session,
        id,
        work(WorkReply::Project(Box::new(project("/w", false)))),
    );
    let methods: Vec<_> = sent(&mut session).into_iter().map(|(_, m, _)| m).collect();
    assert!(methods.contains(&"projects.list".to_owned()), "{methods:?}");
    assert!(methods.contains(&"threads.list".to_owned()), "{methods:?}");

    session.rename_project("/x", "  Renamed ").unwrap();
    let (_, params) = only(&mut session, "projects.update");
    assert_eq!(params["name"], "Renamed");

    session.archive_project_threads("/w").unwrap();
    let (id, params) = only(&mut session, "projects.archiveThreads");
    assert_eq!(params, json!({"path": "/w"}));
    reply(&mut session, id, work(WorkReply::ArchivedProject(2)));
    let notices = session.take_notices();
    assert!(notices.iter().any(|n| n.text == "已归档 2 个会话。"));
}

fn log_page(snapshot: &str, start: u32, ids: &[&str], complete: bool) -> GitLogResult {
    GitLogResult {
        snapshot: snapshot.into(),
        start,
        commits: ids
            .iter()
            .map(|id| arco_proto::rpc::GitCommitSummary {
                id: (*id).into(),
                ..Default::default()
            })
            .collect(),
        graph: Vec::new(),
        loaded: start + ids.len() as u32,
        complete,
        truncated: false,
    }
}

#[test]
fn the_history_pages_and_starts_over_when_head_moves() {
    let mut session = ready();
    session.open_git("/w");
    let requests = sent(&mut session);
    let methods: Vec<_> = requests.iter().map(|(_, m, _)| m.as_str()).collect();
    assert_eq!(methods, ["workspace.gitLog", "workspace.gitBranches"]);
    let (log, params) = (requests[0].0, requests[0].2.clone());
    assert_eq!(
        params,
        json!({"cwd": "/w", "path": null, "scope": "head", "start": 0, "count": LOG_PAGE,
            "laneStart": null, "laneCount": 1})
    );
    reply(
        &mut session,
        log,
        work(WorkReply::GitLog(log_page("s1", 0, &["a", "b"], false))),
    );
    assert!(session.workbench.git.log.has_more());
    session.more_log();
    let (log, params) = only(&mut session, "workspace.gitLog");
    assert_eq!(params["start"], 2);
    // Only one page at a time.
    session.more_log();
    assert!(sent(&mut session).is_empty());
    // HEAD moved meanwhile: the page is dropped and the history reads from the top again.
    reply(
        &mut session,
        log,
        work(WorkReply::GitLog(log_page("s2", 2, &["c"], true))),
    );
    let (log, params) = only(&mut session, "workspace.gitLog");
    assert_eq!(params["start"], 0);
    reply(
        &mut session,
        log,
        work(WorkReply::GitLog(log_page("s2", 0, &["n"], true))),
    );
    assert_eq!(session.workbench.git.log.commits.len(), 1);
    assert!(!session.workbench.git.log.has_more());

    session.set_log_scope(true);
    let (_, params) = only(&mut session, "workspace.gitLog");
    assert_eq!(params["scope"], "all");
    assert_eq!(params["start"], 0);
}

#[test]
fn a_commit_opens_with_its_files_and_their_diffs() {
    let mut session = ready();
    session.open_git("/w");
    sent(&mut session);
    session.open_commit("abc1234");
    let (id, params) = only(&mut session, "workspace.gitCommit");
    assert_eq!(params, json!({"cwd": "/w", "id": "abc1234"}));
    // No diff before the commit's full ID is known.
    session.open_commit_diff("f.rs", None);
    assert!(sent(&mut session).is_empty());
    let commit = GitCommitResult {
        id: "abc1234ffff".into(),
        ..Default::default()
    };
    reply(&mut session, id, work(WorkReply::Commit(Box::new(commit))));
    session.open_commit_diff("new.rs", Some("old.rs".into()));
    let (_, params) = only(&mut session, "workspace.gitCommitDiff");
    assert_eq!(
        params,
        json!({"cwd": "/w", "id": "abc1234ffff", "path": "new.rs", "oldPath": "old.rs"})
    );
    // Another commit: a late answer for the first one is dropped.
    session.open_commit("def");
    let (late, _) = only(&mut session, "workspace.gitCommit");
    session.open_commit("ghi");
    sent(&mut session);
    reply(&mut session, late, work(WorkReply::Commit(Box::default())));
    assert!(session.workbench.git.commit.commit.is_none());
    assert!(session.workbench.git.commit.loading);
}

#[test]
fn blame_covers_the_first_lines_of_the_browsed_projects_file() {
    let mut session = ready();
    session.browse("/w", "");
    sent(&mut session);
    session.load_blame("src/main.rs", 50_000);
    let (_, params) = only(&mut session, "workspace.gitBlame");
    assert_eq!(
        params,
        json!({"cwd": "/w", "path": "src/main.rs", "startLine": 1, "endLine": BLAME_LINES})
    );
    session.close_blame();
    assert!(session.workbench.git.blame.path.is_empty());
}

#[test]
fn the_folder_picker_lists_folders_and_the_worktrees_of_its_opening() {
    let mut session = ready();
    session.open_folders("/w");
    let requests = sent(&mut session);
    let methods: Vec<_> = requests.iter().map(|(_, m, _)| m.as_str()).collect();
    assert_eq!(methods, ["fs.list", "workspace.worktrees"]);
    assert_eq!(requests[0].2, json!({"path": "/w"}));
    assert_eq!(requests[1].2, json!({"cwd": "/w"}));
    let (first, worktrees) = (requests[0].0, requests[1].0);
    session.browse_folders("/w/src");
    let (second, _) = only(&mut session, "fs.list");
    reply(&mut session, first, work(WorkReply::Folders(listing("/w"))));
    assert!(
        session.workbench.folders.loading,
        "the first folder is stale"
    );
    reply(
        &mut session,
        worktrees,
        work(WorkReply::Worktrees(WorktreesResult {
            is_repo: true,
            main_root: Some("/w".into()),
            worktrees: Vec::new(),
        })),
    );
    assert!(
        session.workbench.folders.worktrees.is_some(),
        "worktrees stay"
    );
    reply(
        &mut session,
        second,
        work(WorkReply::Folders(listing("/w/src"))),
    );
    let folders = &session.workbench.folders;
    assert_eq!(folders.path.as_deref(), Some("/w/src"));
    let names: Vec<_> = folders.folders().map(|entry| entry.name.as_str()).collect();
    assert_eq!(names, ["sub"]);
}

/// A listing with one subfolder and one file.
fn listing(path: &str) -> arco_proto::rpc::FsListResult {
    serde_json::from_value(json!({
        "path": path,
        "parent": null,
        "entries": [
            {"name": ".git", "path": format!("{path}/.git"), "isDir": true},
            {"name": "sub", "path": format!("{path}/sub"), "isDir": true},
            {"name": "a.rs", "path": format!("{path}/a.rs"), "isDir": false}
        ]
    }))
    .unwrap()
}

#[test]
fn the_device_view_shows_this_phone_only() {
    let mut session = ready();
    session.load_device();
    let (id, params) = only(&mut session, "remote.status");
    assert_eq!(params, json!({}));
    let status = serde_json::from_value(json!({
        "enabled": true, "port": 1,
        "tailscale": {"installed": false, "running": false, "dnsName": null, "httpsReady": false,
            "serveUrl": null},
        "devices": [
            {"id": "other", "name": "Tablet", "createdAt": 1, "lastSeenAt": null, "current": false},
            {"id": "device-1", "name": "Phone", "createdAt": 2, "lastSeenAt": 3, "current": true}
        ]
    }))
    .unwrap();
    reply(&mut session, id, Ok(Reply::Remote(status)));
    let device = session.workbench.device.device.as_ref().unwrap();
    assert_eq!(device.name, "Phone");
    assert!(!session.workbench.device.loading);
}
