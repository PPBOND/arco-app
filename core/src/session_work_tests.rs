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
        content_connections: false,
        full_access: true,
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
        .map(|outgoing| (outgoing.id, outgoing.method, outgoing.params))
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
        can_accept_direct_input: None,
        parent_led: false,
        after_answer: None,
        last_turn: None,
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

fn notice_texts(session: &mut Session) -> Vec<String> {
    session
        .take_notices()
        .into_iter()
        .map(|notice| notice.text)
        .collect()
}

fn removed_on_host(session: &mut Session, id: &str) {
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsRemoved {
        thread_ids: vec![id.into()],
    })));
}

#[test]
fn a_removal_on_the_host_is_announced_while_another_change_waits() {
    let mut session = ready();
    session.recent = vec![summary("t", "/w")];
    session.open_thread("t");
    sent(&mut session);
    session.take_notices();
    session.rename_thread("t", "New").unwrap();
    let (rename, _) = only(&mut session, "threads.update");
    // The computer deletes it while the rename waits: only a deletion of this phone is quiet.
    removed_on_host(&mut session, "t");
    assert!(session.thread.is_none(), "the open conversation closes");
    // The host dropped it already: no `threads.close`. The home's first lists, still on
    // their way, are asked for again.
    let methods: Vec<String> = sent(&mut session).into_iter().map(|(_, m, _)| m).collect();
    assert!(!methods.iter().any(|m| m == "threads.close"), "{methods:?}");
    assert_eq!(notice_texts(&mut session), ["这个会话已在电脑上删除。"]);
    let mut renamed = summary("t", "/w");
    renamed.title = "New".into();
    reply(
        &mut session,
        rename,
        Ok(Reply::Thread(ThreadResult { thread: renamed })),
    );
    assert!(notice_texts(&mut session).is_empty());
    assert!(session.find_summary("t").is_none());
    assert!(session.workbench.changing.is_empty());
}

#[test]
fn answers_from_before_a_removal_do_not_bring_the_conversation_back() {
    let mut session = ready();
    session.recent = vec![summary("t", "/w"), summary("u", "/w")];
    // A pin, a search and the home's lists leave before the host removes the conversation.
    session.pin_thread("t", true).unwrap();
    let (pin, _) = only(&mut session, "threads.update");
    session.search_threads("t", None);
    let (search, _) = only(&mut session, "search.threads");
    session.refresh();
    let recent = sent(&mut session)
        .into_iter()
        .find(|(_, method, params)| method == "threads.list" && params["limit"] == RECENT_PAGE)
        .unwrap()
        .0;
    removed_on_host(&mut session, "t");
    // The lists on their way are asked for again.
    sent(&mut session);

    reply(
        &mut session,
        recent,
        Ok(Reply::ThreadsList(ThreadsListResult {
            threads: vec![summary("t", "/w"), summary("u", "/w")],
            next_cursor: None,
        })),
    );
    reply(
        &mut session,
        search,
        work(WorkReply::Search(vec![hit("t", "/w"), hit("u", "/w")])),
    );
    // Last, so nothing replaces what it would have added.
    let mut pinned = summary("t", "/w");
    pinned.pinned = true;
    reply(
        &mut session,
        pin,
        Ok(Reply::Thread(ThreadResult { thread: pinned })),
    );
    let recent: Vec<_> = session.recent.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(recent, ["u"]);
    assert!(session.find_summary("t").is_none());
    let hits: Vec<_> = session
        .workbench
        .search
        .hits
        .iter()
        .map(|hit| hit.thread.id.as_str())
        .collect();
    assert_eq!(hits, ["u"]);
    assert!(session.workbench.changing.is_empty(), "the pin settled");

    // A request sent after the removal gets the host's present answer.
    session.search_threads("tt", None);
    let (fresh, _) = only(&mut session, "search.threads");
    reply(
        &mut session,
        fresh,
        work(WorkReply::Search(vec![hit("t", "/w")])),
    );
    assert_eq!(session.workbench.search.hits.len(), 1);
    // Restored on the computer afterwards, it is listed again.
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
        threads: vec![summary("t", "/w")],
    })));
    assert!(session.recent.iter().any(|t| t.id == "t"));
    // The mark goes once no request from before the removal still waits.
    for (id, _, _) in sent(&mut session) {
        reply(&mut session, id, Err(Failure::Disconnected));
    }
    session.take_outbox();
    let waiting: Vec<u64> = session.pending.keys().copied().collect();
    for id in waiting {
        reply(&mut session, id, Err(Failure::Disconnected));
    }
    assert!(session.workbench.removals.is_empty());
}

/// The ID of the newest request for the home's recent conversations among `requests`.
fn recent_request(requests: &[(u64, String, Value)]) -> u64 {
    requests
        .iter()
        .filter(|(_, method, params)| method == "threads.list" && params["limit"] == RECENT_PAGE)
        .map(|(id, _, _)| *id)
        .next_back()
        .unwrap()
}

#[test]
fn lists_overtaken_by_a_removal_and_a_restore_are_asked_for_again() {
    let mut session = ready();
    session.recent = vec![summary("t", "/w"), summary("u", "/w")];
    session.refresh();
    let old = recent_request(&sent(&mut session));
    // Removed, then restored under a new title, while the page is on its way.
    removed_on_host(&mut session, "t");
    let mut restored = summary("t", "/w");
    restored.title = "Restored".into();
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
        threads: vec![restored.clone()],
    })));
    let fresh = recent_request(&sent(&mut session));
    assert!(fresh > old, "the lists are asked for again");
    // The stale page, made before both, changes nothing.
    reply(
        &mut session,
        old,
        Ok(Reply::ThreadsList(ThreadsListResult {
            threads: vec![summary("u", "/w")],
            next_cursor: None,
        })),
    );
    let titles: Vec<_> = session.recent.iter().map(|t| t.title.as_str()).collect();
    assert!(titles.contains(&"Restored") && titles.contains(&"u"), "{titles:?}");
    // The fresh page is the host's present lists.
    reply(
        &mut session,
        fresh,
        Ok(Reply::ThreadsList(ThreadsListResult {
            threads: vec![restored, summary("u", "/w")],
            next_cursor: None,
        })),
    );
    let titles: Vec<_> = session.recent.iter().map(|t| t.title.as_str()).collect();
    assert!(titles.contains(&"Restored") && titles.contains(&"u"), "{titles:?}");
}

/// List pages made before a restore arrive after it: whether they were asked for before the
/// removal, between the removal and the restore, or after the removal marks were gone, none of
/// them drops the restored conversation again.
#[test]
fn a_page_made_before_a_restore_cannot_drop_the_restored_conversation() {
    let restored = || {
        let mut restored = summary("t", "/w");
        restored.title = "Restored".into();
        restored
    };
    let titles = |session: &Session| -> Vec<String> {
        session.recent.iter().map(|t| t.title.clone()).collect()
    };
    let stale = || {
        Ok(Reply::ThreadsList(ThreadsListResult {
            threads: vec![summary("u", "/w")],
            next_cursor: None,
        }))
    };

    // Removed while the lists were idle; another answer comes while none waits; the lists are
    // asked for again; restored; then the stale page.
    let mut session = ready();
    session.recent = vec![summary("t", "/w"), summary("u", "/w")];
    // Nothing waits: the connection's first requests are all answered.
    let waiting: Vec<u64> = session.pending.keys().copied().collect();
    for id in waiting {
        reply(&mut session, id, Err(Failure::Disconnected));
    }
    removed_on_host(&mut session, "t");
    session.refresh_agents().unwrap();
    let (agents, _, _) = sent(&mut session)
        .into_iter()
        .find(|(_, method, _)| method == "agents.refresh")
        .unwrap();
    reply(&mut session, agents, Err(Failure::Disconnected));
    session.refresh();
    let page = recent_request(&sent(&mut session));
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
        threads: vec![restored()],
    })));
    reply(&mut session, page, stale());
    assert!(titles(&session).contains(&"Restored".to_owned()), "{:?}", titles(&session));

    // Removed with lists on their way, every older answer in, then restored.
    let mut session = ready();
    session.recent = vec![summary("t", "/w"), summary("u", "/w")];
    session.refresh();
    sent(&mut session);
    let mut first: Vec<u64> = session.pending.keys().copied().collect();
    first.sort_unstable();
    let lists: Vec<u64> = first
        .iter()
        .copied()
        .filter(|id| {
            matches!(
                session.pending.get(id),
                Some(super::Pending::Active(_) | super::Pending::Recent(_))
            )
        })
        .collect();
    removed_on_host(&mut session, "t");
    let second = recent_request(&sent(&mut session));
    for id in first {
        let result = if lists.contains(&id) {
            stale()
        } else {
            Err(Failure::Disconnected)
        };
        reply(&mut session, id, result);
    }
    assert!(session.workbench.removals.is_empty());
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
        threads: vec![restored()],
    })));
    reply(&mut session, second, stale());
    assert!(titles(&session).contains(&"Restored".to_owned()), "{:?}", titles(&session));

    // A change reported before a removal does not bring the conversation back with the page.
    let mut session = ready();
    session.recent = vec![summary("t", "/w"), summary("u", "/w")];
    session.refresh();
    let page = recent_request(&sent(&mut session));
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
        threads: vec![restored()],
    })));
    removed_on_host(&mut session, "t");
    reply(&mut session, page, stale());
    assert!(!session.recent.iter().any(|t| t.id == "t"), "{:?}", titles(&session));
}

#[test]
fn a_late_answer_to_a_deletion_leaves_a_restored_conversation_alone() {
    let mut session = ready();
    session.recent = vec![summary("t", "/w")];
    session.delete_thread("t").unwrap();
    let (id, _) = only(&mut session, "threads.setDeleted");
    removed_on_host(&mut session, "t");
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
        threads: vec![summary("t", "/w")],
    })));
    session.take_notices();
    reply(&mut session, id, Ok(Reply::Empty));
    assert!(session.recent.iter().any(|t| t.id == "t"), "restored stays");
    assert!(session.take_notices().is_empty(), "no word of a deletion undone");
    assert!(session.workbench.settled_deletes.is_empty());

    // Without a restore the answer reports the deletion once.
    let mut session = ready();
    session.recent = vec![summary("t", "/w")];
    session.delete_thread("t").unwrap();
    let (id, _) = only(&mut session, "threads.setDeleted");
    removed_on_host(&mut session, "t");
    session.take_notices();
    reply(&mut session, id, Ok(Reply::Empty));
    let notices: Vec<_> = session
        .take_notices()
        .into_iter()
        .map(|notice| notice.text)
        .collect();
    assert_eq!(notices, ["已删除。"]);
    assert!(session.recent.is_empty());
}

#[test]
fn a_conversation_restored_after_a_removal_keeps_its_present_state() {
    let mut session = ready();
    session.recent = vec![summary("t", "/w")];
    // An archiving leaves; the computer removes the conversation and restores it renamed.
    session.archive_thread("t", true).unwrap();
    let (archive, _) = only(&mut session, "threads.update");
    removed_on_host(&mut session, "t");
    let mut restored = summary("t", "/w");
    restored.title = "Restored".into();
    session.on_net(NetEvent::Event(Box::new(ServerEvent::ThreadsUpserted {
        threads: vec![restored],
    })));
    session.take_notices();
    // The archiving's answer, older than the removal, changes nothing and says nothing.
    let mut archived = summary("t", "/w");
    archived.title = "Old".into();
    archived.archived = true;
    reply(
        &mut session,
        archive,
        Ok(Reply::Thread(ThreadResult { thread: archived })),
    );
    let listed = session.find_summary("t").unwrap();
    assert_eq!(listed.title, "Restored");
    assert!(!listed.archived);
    assert!(session.take_notices().is_empty());
    assert!(session.workbench.changing.is_empty(), "the archiving settled");
    // The mark goes once the last request from before the removal is answered.
    assert!(!session.workbench.removals.is_empty(), "the home's first requests still wait");
    let waiting: Vec<u64> = session.pending.keys().copied().collect();
    for id in waiting {
        reply(&mut session, id, Err(Failure::Disconnected));
    }
    assert!(session.workbench.removals.is_empty());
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

    // A pin changes only `pinned`, and the project shows as the host answers.
    session.pin_project("/x", true).unwrap();
    let (id, params) = only(&mut session, "projects.update");
    assert_eq!(
        params,
        json!({"path": "/x", "name": null, "pinned": true, "hidden": null})
    );
    let mut pinned = project("/x", false);
    pinned.pinned = true;
    reply(&mut session, id, work(WorkReply::Project(Box::new(pinned))));
    assert!(session.projects.iter().any(|p| p.path == "/x" && p.pinned));
    assert!(session.workbench.changing_projects.is_empty());

    session.rename_project("/x", "  Renamed ").unwrap();
    let (_, params) = only(&mut session, "projects.update");
    assert_eq!(params["name"], "Renamed");

    session.archive_project_threads("/w").unwrap();
    let (id, params) = only(&mut session, "projects.archiveThreads");
    assert_eq!(params, json!({"path": "/w", "create": null}));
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
fn history_opened_offline_says_so_and_reads_again_after_reconnecting() {
    let mut session = Session::new("device-1");
    session.open_git("/w");
    assert!(session.take_outbox().is_empty());
    let offline = Refusal::Offline.to_string();
    let git = &session.workbench.git;
    assert!(!git.branches.loading, "nothing is being read");
    assert_eq!(git.branches.error.as_deref(), Some(offline.as_str()));
    assert_eq!(git.log.error.as_deref(), Some(offline.as_str()));

    // Connected again: both views read the checkout they show.
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    let requests: Vec<_> = sent(&mut session)
        .into_iter()
        .filter(|(_, method, _)| method.starts_with("workspace.git"))
        .collect();
    let methods: Vec<_> = requests.iter().map(|(_, m, _)| m.as_str()).collect();
    assert_eq!(methods, ["workspace.gitLog", "workspace.gitBranches"]);
    assert!(requests.iter().all(|(_, _, params)| params["cwd"] == "/w"));
    assert!(session.workbench.git.branches.loading);
    let branches = serde_json::from_value(json!({
        "isRepo": true, "current": "main", "branches": ["main"]
    }))
    .unwrap();
    reply(
        &mut session,
        requests[1].0,
        work(WorkReply::Branches(branches)),
    );
    reply(
        &mut session,
        requests[0].0,
        work(WorkReply::GitLog(log_page("s1", 0, &["a"], true))),
    );
    let git = &session.workbench.git;
    assert!(git.branches.error.is_none() && git.branches.result.is_some());
    assert!(git.log.error.is_none() && !git.log.commits.is_empty());

    // Another reconnect reads nothing again: both views have their answers.
    session.on_net(NetEvent::Offline {
        reason: "gone".into(),
        retry_in: std::time::Duration::from_secs(1),
    });
    session.on_net(NetEvent::Ready {
        info: info(),
        device_id: None,
    });
    assert!(
        sent(&mut session)
            .iter()
            .all(|(_, method, _)| !method.starts_with("workspace.git"))
    );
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
    assert_eq!(requests[0].2, json!({"path": "/w", "folders": null}));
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

fn worktree(path: &str, is_main: bool) -> arco_proto::rpc::WorktreeInfo {
    arco_proto::rpc::WorktreeInfo {
        path: path.into(),
        branch: Some("main".into()),
        head: None,
        is_main,
        is_current: is_main,
        detached: false,
    }
}

#[test]
fn a_worktree_outside_the_projects_is_refused_before_it_replaces_the_form() {
    let mut session = ready();
    session.projects = vec![project("/repo", false)];
    session.begin_new_thread("/repo");
    // The form's own requests, the folder's Git state among them.
    sent(&mut session);
    let key = new_thread_key("/repo");
    session.set_draft_text(&key, "keep me");
    session.open_folders("/repo");
    let requests = sent(&mut session);
    reply(
        &mut session,
        requests[0].0,
        work(WorkReply::Folders(listing("/repo"))),
    );
    // `/feature` sits beside the repository, outside every project; `/repo/wt` inside it.
    reply(
        &mut session,
        requests[1].0,
        work(WorkReply::Worktrees(WorktreesResult {
            is_repo: true,
            main_root: Some("/repo".into()),
            worktrees: vec![
                worktree("/repo", true),
                worktree("/feature", false),
                worktree("/repo/wt", false),
            ],
        })),
    );

    // Opening a worktree lists it first, and the host refuses one outside its projects.
    session.browse_folders("/feature");
    let (id, params) = only(&mut session, "fs.list");
    assert_eq!(params, json!({"path": "/feature", "folders": null}));
    reply(
        &mut session,
        id,
        Err(Failure::Rpc {
            code: ErrorCode::Unauthorized,
            message: "Path is outside known project roots".into(),
        }),
    );
    let folders = &session.workbench.folders;
    assert!(
        folders
            .error
            .as_deref()
            .unwrap()
            .contains("请先在电脑上把它添加为项目"),
        "{:?}",
        folders.error
    );
    assert_eq!(folders.listing.as_ref().unwrap().path, "/repo");
    assert_eq!(session.new_thread.cwd.as_deref(), Some("/repo"));
    assert_eq!(session.draft(&key).unwrap().text, "keep me");

    // A worktree inside a project lists like any folder, ready to be picked.
    session.browse_folders("/repo/wt");
    let (id, _) = only(&mut session, "fs.list");
    reply(
        &mut session,
        id,
        work(WorkReply::Folders(listing("/repo/wt"))),
    );
    let folders = &session.workbench.folders;
    assert!(folders.error.is_none());
    assert_eq!(folders.listing.as_ref().unwrap().path, "/repo/wt");
    // Other refusals keep the host's words.
    session.browse_folders("/repo/gone");
    let (id, _) = only(&mut session, "fs.list");
    reply(
        &mut session,
        id,
        Err(Failure::Rpc {
            code: ErrorCode::NotFound,
            message: "No such folder".into(),
        }),
    );
    assert_eq!(
        session.workbench.folders.error.as_deref(),
        Some("No such folder")
    );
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

#[test]
fn a_folder_beside_the_last_project_can_become_one() {
    let mut session = ready();
    let mut late = project("C:\\code\\arco", false);
    late.last_activity_at = Some(9);
    session.projects = vec![project("/old", false), late];
    session.open_folders_to_add();
    // Only the folders are asked for, and no worktrees of a repository.
    let (id, params) = only(&mut session, "fs.list");
    assert_eq!(params, json!({"path": "C:\\code", "folders": true}));
    reply(
        &mut session,
        id,
        work(WorkReply::Folders(listing("C:\\code"))),
    );

    assert_eq!(
        session.add_project("C:\\code", Some("  ")),
        Err(Refusal::Empty)
    );
    session.add_project("C:\\code", Some(" new ")).unwrap();
    assert_eq!(session.add_project("C:\\code", None), Err(Refusal::Busy));
    let (id, params) = only(&mut session, "projects.add");
    assert_eq!(params, json!({"path": "C:\\code", "create": "new"}));
    let added = Box::new(project("C:\\code\\new", false));
    reply(&mut session, id, work(WorkReply::Project(added)));
    assert_eq!(session.projects.len(), 3);
    assert_eq!(
        session.take_added_project().as_deref(),
        Some("C:\\code\\new")
    );
    assert_eq!(session.take_added_project(), None);
    assert!(session.take_notices()[0].text.contains("已添加项目"));
    // The lists are read again for conversations that were there before.
    assert!(
        sent(&mut session)
            .iter()
            .any(|(_, method, _)| method == "threads.list")
    );

    // A refused folder says why and can be tried again.
    session.add_project("C:\\", None).unwrap();
    let (id, _) = only(&mut session, "projects.add");
    reply(
        &mut session,
        id,
        Err(super::super::tests::rpc_error(ErrorCode::Unauthorized)),
    );
    assert_eq!(session.take_notices()[0].kind, NoticeKind::Error);
    assert!(session.add_project("C:\\code", None).is_ok());
}

#[test]
fn the_picker_for_a_project_starts_at_a_root_or_at_home() {
    let starts = |projects: Vec<Project>| {
        let mut session = ready();
        session.projects = projects;
        session.open_folders_to_add();
        only(&mut session, "fs.list").1["path"].clone()
    };
    assert_eq!(starts(vec![project("D:/work", false)]), "D:/");
    assert_eq!(starts(vec![project("/work", false)]), "/");
    assert_eq!(starts(vec![project("/home/me/work/", false)]), "/home/me");
    assert_eq!(starts(Vec::new()), Value::Null);
}

#[test]
fn a_change_to_many_conversations_goes_out_a_few_at_a_time_and_reports_once() {
    let mut session = ready();
    session.take_notices();
    sent(&mut session);
    let ids: Vec<String> = (0..9).map(|index| format!("codex:{index}")).collect();
    session.change_threads(ids, BulkChange::Archive).unwrap();
    assert_eq!(
        session.change_threads(vec!["x".into()], BulkChange::Delete),
        Err(Refusal::Busy)
    );
    let first = sent(&mut session);
    assert_eq!(first.len(), 6);
    assert_eq!(first[0].2["archived"], true);
    // Every answer makes room for the next one.
    reply(&mut session, first[0].0, Ok(Reply::Empty));
    let next = sent(&mut session);
    assert_eq!(next.len(), 1);
    assert_eq!(next[0].2["threadId"], "codex:6");
    for (id, ..) in first[1..].iter().chain(&next) {
        reply(&mut session, *id, Ok(Reply::Empty));
    }
    assert!(session.take_notices().is_empty(), "nothing before the end");
    let last = sent(&mut session);
    assert_eq!(last.len(), 2);
    reply(&mut session, last[0].0, Ok(Reply::Empty));
    let busy = super::super::tests::rpc_error(ErrorCode::Busy);
    reply(&mut session, last[1].0, Err(busy));
    let notices = session.take_notices();
    assert_eq!(notices.len(), 2);
    assert!(notices[0].text.starts_with("已归档 8 个会话"));
    assert_eq!(notices[1].kind, NoticeKind::Error);
    assert!(notices[1].text.starts_with("1 个会话没有完成"));
    assert!(session.workbench.changing.is_empty());

    // A conversation changed by itself still says so by itself.
    session.archive_thread("codex:1", true).unwrap();
    let (id, _) = only(&mut session, "threads.update");
    session
        .change_threads(vec!["codex:2".into()], BulkChange::Delete)
        .unwrap();
    reply(
        &mut session,
        id,
        Err(super::super::tests::rpc_error(ErrorCode::Busy)),
    );
    assert!(session.take_notices()[0].text.starts_with("没能归档"));
}

#[test]
fn a_lost_connection_ends_a_change_to_many_conversations() {
    let mut session = ready();
    let ids: Vec<String> = (0..20).map(|index| format!("codex:{index}")).collect();
    session.change_threads(ids, BulkChange::Pin(true)).unwrap();
    session.take_notices();
    session.on_net(NetEvent::Offline {
        reason: "gone".into(),
        retry_in: std::time::Duration::from_secs(1),
    });
    let mut notices = session.take_notices();
    for (id, ..) in sent(&mut session) {
        reply(&mut session, id, Err(Failure::NotSent));
    }
    notices.extend(session.take_notices());
    let told: Vec<_> = notices
        .iter()
        .filter(|n| n.text.contains("没有完成"))
        .collect();
    assert_eq!(told.len(), 1, "{notices:?}");
    assert!(told[0].text.starts_with("20 个会话"));
    assert!(session.workbench.bulk.is_none());
}
