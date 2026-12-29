//! Tests of the workbench state on its own, without a session.

use arco_proto::{ThreadSource, ThreadStatus, rpc::GitBlameRange};

use super::*;

fn summary(id: &str, cwd: &str, updated_at: i64, archived: bool) -> ThreadSummary {
    ThreadSummary {
        id: id.into(),
        agent_id: "fake".into(),
        native_id: id.into(),
        title: id.into(),
        preview: None,
        cwd: Some(cwd.into()),
        created_at: Some(1),
        updated_at,
        source: ThreadSource::Arco,
        origin: None,
        status: ThreadStatus::Idle,
        live: false,
        resumable: true,
        parent: None,
        child_count: 0,
        model: None,
        archived,
        pinned: false,
        internal: false,
        unseen_failure_id: None,
        can_accept_direct_input: None,
        parent_led: false,
        after_answer: None,
        last_turn: None,
    }
}

fn commit(id: &str) -> GitCommitSummary {
    GitCommitSummary {
        id: id.into(),
        subject: format!("subject {id}"),
        ..Default::default()
    }
}

fn page(snapshot: &str, start: u32, ids: &[&str], loaded: u32, complete: bool) -> GitLogResult {
    GitLogResult {
        snapshot: snapshot.into(),
        start,
        commits: ids.iter().map(|id| commit(id)).collect(),
        graph: Vec::new(),
        loaded,
        complete,
        truncated: false,
    }
}

#[test]
fn snippets_unescape_and_mark_only_the_matches() {
    let runs = snippet_runs("a &lt;b&gt; &amp;amp; <mark>修复</mark> &amp; <mark>bug</mark>");
    assert_eq!(
        runs,
        [
            Run {
                text: "a <b> &amp; ".into(),
                marked: false
            },
            Run {
                text: "修复".into(),
                marked: true
            },
            Run {
                text: " & ".into(),
                marked: false
            },
            Run {
                text: "bug".into(),
                marked: true
            },
        ]
    );
    // Adjacent marks join; an unclosed mark runs to the end.
    assert_eq!(
        snippet_runs("<mark>ab</mark><mark>cd</mark>"),
        [Run {
            text: "abcd".into(),
            marked: true
        }]
    );
    assert_eq!(
        snippet_runs("x<mark>y"),
        [
            Run {
                text: "x".into(),
                marked: false
            },
            Run {
                text: "y".into(),
                marked: true
            }
        ]
    );
    assert!(snippet_runs("").is_empty());
}

#[test]
fn a_scoped_search_shows_only_its_projects_hits() {
    let hit = |id: &str, cwd: &str| SearchHit {
        thread: summary(id, cwd, 1, false),
        item_id: None,
        snippet: String::new(),
    };
    let mut search = Search {
        hits: vec![hit("a", "/one"), hit("b", "/two"), hit("c", "/one")],
        ..Default::default()
    };
    assert_eq!(search.shown().count(), 3);
    search.project = Some("/one".into());
    let shown: Vec<_> = search.shown().map(|hit| hit.thread.id.as_str()).collect();
    assert_eq!(shown, ["a", "c"]);
}

#[test]
fn the_archived_list_keeps_archived_roots_of_its_project_newest_first() {
    let mut archived = Archived {
        project: Some("/work".into()),
        ..Default::default()
    };
    let mut child = summary("child", "/work", 9, true);
    child.parent = Some(arco_proto::ThreadParent {
        thread_id: "a".into(),
        call_id: None,
        confidence: arco_proto::LinkConfidence::Exact,
        delegated: false,
    });
    archived.add_page(vec![
        summary("a", "/work", 5, true),
        summary("live", "/work", 8, false),
        summary("other", "/else", 7, true),
        child,
        summary("b", "/work", 6, true),
    ]);
    let ids: Vec<_> = archived.threads.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["b", "a"]);
    // A page that repeats a conversation adds it once.
    archived.add_page(vec![summary("a", "/work", 5, true)]);
    assert_eq!(archived.threads.len(), 2);

    // Events: before the first page nothing is added; afterwards archiving adds and
    // restoring removes.
    archived.upserted(&summary("c", "/work", 10, true));
    assert_eq!(archived.threads.len(), 2, "the list has not loaded yet");
    archived.loaded = true;
    archived.upserted(&summary("c", "/work", 10, true));
    assert_eq!(archived.threads[0].id, "c");
    archived.upserted(&summary("a", "/work", 11, false));
    let ids: Vec<_> = archived.threads.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["c", "b"]);
}

#[test]
fn the_archived_list_reads_pages_on_its_own_only_up_to_a_screenful() {
    let mut archived = Archived {
        next_cursor: Some("next".into()),
        pages: 1,
        ..Default::default()
    };
    assert!(archived.wants_page());
    archived.pages = ARCHIVED_AUTO_PAGES;
    assert!(!archived.wants_page(), "stops after a few pages");
    archived.pages = 1;
    archived.threads = (0..ARCHIVED_SCREEN)
        .map(|n| summary(&n.to_string(), "/w", n as i64, true))
        .collect();
    assert!(!archived.wants_page(), "a screenful is enough");
    archived.threads.clear();
    archived.next_cursor = None;
    assert!(!archived.wants_page(), "no more pages");
}

#[test]
fn history_pages_append_in_order_and_a_moved_snapshot_starts_over() {
    let mut log = GitLog::default();
    assert!(log.add_page(page("s1", 0, &["a", "b"], 2, false)));
    assert!(log.has_more(), "the walk goes on");
    assert!(log.add_page(page("s1", 2, &["c"], 3, true)));
    let ids: Vec<_> = log.commits.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["a", "b", "c"]);
    assert!(!log.has_more());
    // A late page of an earlier request does not duplicate rows.
    assert!(log.add_page(page("s1", 1, &["b"], 3, true)));
    assert_eq!(log.commits.len(), 3);
    // HEAD moved: a later page is dropped and the caller reads from the top.
    assert!(!log.add_page(page("s2", 3, &["d"], 9, true)));
    assert!(log.commits.is_empty() && log.snapshot.is_none());
    assert!(log.add_page(page("s2", 0, &["x"], 1, true)));
    assert_eq!(log.commits[0].id, "x");
    // A first page of a new snapshot replaces the rows.
    assert!(log.add_page(page("s3", 0, &["y", "z"], 2, true)));
    let ids: Vec<_> = log.commits.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["y", "z"]);
    log.error = Some("failed".into());
    log.complete = false;
    assert!(!log.has_more(), "a failure waits for the user");
}

#[test]
fn blame_finds_the_range_of_each_line() {
    let range = |start_line, line_count, commit: Option<&str>| GitBlameRange {
        start_line,
        line_count,
        commit: commit.map(str::to_owned),
        source_line: start_line,
        source_path: None,
    };
    let blame = Blame {
        blame: Some(GitBlameResult {
            path: "f.rs".into(),
            snapshot: "s".into(),
            file_snapshot: None,
            line_count: 6,
            ranges: vec![
                range(1, 2, Some("aaaaaaaaaa")),
                range(3, 1, None),
                range(4, 3, Some("bbbbbbbbbb")),
            ],
            commits: vec![commit("aaaaaaaaaa"), commit("bbbbbbbbbb")],
        }),
        ..Default::default()
    };
    let at = |line| {
        blame
            .line(line)
            .map(|(commit, first)| (commit.map(|c| short_id(&c.id).to_owned()), first))
    };
    assert_eq!(at(1), Some((Some("aaaaaaa".into()), true)));
    assert_eq!(at(2), Some((Some("aaaaaaa".into()), false)));
    assert_eq!(at(3), Some((None, true)), "not committed yet");
    assert_eq!(at(4), Some((Some("bbbbbbb".into()), true)));
    assert_eq!(at(6), Some((Some("bbbbbbb".into()), false)));
    assert_eq!(at(7), None);
    assert_eq!(short_id("abc"), "abc");
}

#[test]
fn replies_decode_into_their_kind() {
    let raw = |text: &str| RawValue::from_string(text.into()).unwrap();
    let hits = raw(
        r#"{"hits":[{"thread":{"id":"a:1","agentId":"a","nativeId":"1","title":"T","preview":null,
        "cwd":"/w","createdAt":null,"updatedAt":5,"source":"arco","origin":null,"status":"idle",
        "live":false,"resumable":true,"parent":null,"childCount":0,"model":null,"archived":true},
        "itemId":"m","snippet":"<mark>T</mark>"}]}"#,
    );
    let Ok(WorkReply::Search(hits)) = decode(WorkKind::Search, Some(&hits)) else {
        panic!("search hits expected");
    };
    assert_eq!(hits[0].thread.id, "a:1");
    assert!(hits[0].thread.archived);
    let archived = raw(r#"{"archivedCount":3,"archivedThreadIds":["a","b","c"]}"#);
    assert!(matches!(
        decode(WorkKind::ArchiveProject, Some(&archived)),
        Ok(WorkReply::ArchivedProject(3))
    ));
    let wrong = raw(r#"{"unexpected":true}"#);
    assert!(matches!(
        decode(WorkKind::GitLog, Some(&wrong)),
        Err(Failure::Malformed(_))
    ));
}
