//! The items of one open thread, kept in `ordinal` order.
//!
//! A snapshot from `threads.open` holds the newest page and the `seq` it was taken at. Events with
//! a higher `seq` are applied in order; a gap means some were missed and the caller reopens.
//! Adjacent text deltas append in place with one update per run. Older pages are prepended
//! without disturbing the items already shown.
//!
//! The loaded items are one contiguous range of the history, from the paging cursor to the newest
//! item. An event about an item older than that range (another device answering an old request,
//! for example) is kept aside until the page holding it arrives, so the cursor never jumps over
//! history the phone has not read.

use std::{
    collections::{HashMap, VecDeque},
    sync::atomic::{AtomicU64, Ordering},
};

use arco_proto::{InteractionRequest, Item, ItemKind, ThreadEvent};

/// What applying one `thread.event` did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Applied {
    /// The event changed the timeline or one of the thread's other properties.
    Changed,
    /// Already included in the snapshot or delivered twice.
    Stale,
    /// At least one event before this one is missing. Reopen the thread.
    Gap,
}

// A reopened snapshot may have the same server sequence but different loaded pages.
fn next_revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

#[derive(Debug, Clone, Copy)]
enum Change {
    Item(usize),
    Append(usize, usize),
    Prepend(usize),
}

/// Changes since a previous draw, indexed in the current item list.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Changes {
    pub updated: Vec<usize>,
    pub prepended: usize,
}

#[derive(Debug, Clone, Default)]
pub struct Timeline {
    items: VecDeque<Item>,
    /// Item ID to its position plus `base`. Prepending a page lowers `base` instead of
    /// renumbering every loaded item, so paging to the start costs the size of each page only.
    positions: HashMap<String, i64>,
    base: i64,
    /// The ordinal older pages are read before: the oldest item of the loaded range.
    cursor: Option<u64>,
    /// Items older than the loaded range that changed after the snapshot, by ID.
    detached: HashMap<String, Item>,
    /// The last applied event sequence number.
    seq: u64,
    /// The `seq` of the snapshot whose ordinals older pages are read against.
    snapshot_seq: u64,
    has_more: bool,
    /// A local cursor for loaded content, independent of the protocol sequence.
    revision: u64,
    recent: VecDeque<(u64, Change)>,
}

impl Timeline {
    pub fn from_snapshot(mut items: Vec<Item>, seq: u64, has_more: bool) -> Self {
        items.sort_by_key(|item| item.ordinal);
        items.dedup_by(|later, earlier| later.id == earlier.id);
        let mut timeline = Self {
            cursor: items.first().map(|item| item.ordinal),
            items: items.into(),
            positions: HashMap::new(),
            base: 0,
            detached: HashMap::new(),
            seq,
            snapshot_seq: seq,
            has_more,
            revision: 0,
            recent: VecDeque::new(),
        };
        timeline.reindex();
        timeline
    }

    /// Keeps the requests the host names beside the page. One further back waits for its own page.
    pub fn await_requests(&mut self, pending: Vec<Item>) {
        for item in pending {
            if !self.positions.contains_key(&item.id) {
                self.detached.insert(item.id.clone(), item);
            }
        }
    }

    /// The agent waits for an answer to something in a page that is not loaded yet.
    pub fn has_older_request(&self) -> bool {
        self.has_more
            && self.detached.values().any(|item| {
                matches!(&item.kind, ItemKind::Request(request) if request.resolution.is_none())
            })
    }

    pub fn items(&self) -> &VecDeque<Item> {
        &self.items
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.index_of(id).map(|index| &self.items[index])
    }

    pub fn seq(&self) -> u64 {
        self.seq
    }

    pub fn snapshot_seq(&self) -> u64 {
        self.snapshot_seq
    }

    pub fn has_more(&self) -> bool {
        self.has_more
    }

    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// A new snapshot, reordered items or a reader too far behind needs a fresh layout.
    pub fn changes_since(&self, revision: u64) -> Option<Changes> {
        let mut changes = Changes::default();
        if revision == self.revision {
            return Some(changes);
        }
        for &(previous, change) in self.recent.iter().rev() {
            match change {
                Change::Item(index) | Change::Append(index, _) => {
                    changes.updated.push(index + changes.prepended);
                }
                Change::Prepend(count) => changes.prepended += count,
            }
            if previous == revision {
                changes.updated.sort_unstable();
                changes.updated.dedup();
                return Some(changes);
            }
        }
        None
    }

    /// The only edit since this draw was appending to one reply. Return its
    /// index and the byte length of the unchanged prefix, even across a burst.
    pub fn appended_since(&self, revision: u64) -> Option<(usize, usize)> {
        let (_, Change::Append(index, _)) = *self.recent.back()? else {
            return None;
        };
        for &(previous, change) in self.recent.iter().rev() {
            let Change::Append(at, len) = change else {
                return None;
            };
            if at != index {
                return None;
            }
            if previous == revision {
                return Some((index, len));
            }
        }
        None
    }

    fn record(&mut self, change: Change) {
        // Bound memory even if the screen stays closed throughout a long stream.
        if self.recent.len() == 256 {
            self.recent.pop_front();
        }
        self.recent.push_back((self.revision, change));
        self.revision = next_revision();
    }

    /// The ordinal to read older history before. Updates to older items never move it.
    pub fn older_cursor(&self) -> Option<u64> {
        self.cursor
    }

    /// Requests the agent is still waiting on, oldest first.
    pub fn pending_requests(&self) -> impl Iterator<Item = &InteractionRequest> {
        self.items.iter().filter_map(|item| match &item.kind {
            ItemKind::Request(request) if request.resolution.is_none() => Some(request),
            _ => None,
        })
    }

    /// A button carries a request ID. If two pending cards share it, neither
    /// card can safely authorize an answer on behalf of the other.
    pub fn pending_request(&self, id: &str) -> Option<&InteractionRequest> {
        let mut matching = self.pending_requests().filter(|r| r.request_id == id);
        let request = matching.next()?;
        matching.next().is_none().then_some(request)
    }

    /// Orders one event against the last applied `seq` and applies the item changes it carries.
    /// Thread-level events (summary, options, usage, ...) only advance `seq` here.
    pub fn apply(&mut self, seq: u64, event: &ThreadEvent) -> Applied {
        if seq <= self.seq {
            return Applied::Stale;
        }
        if seq != self.seq + 1 {
            return Applied::Gap;
        }
        self.seq = seq;
        match event {
            ThreadEvent::ItemAdded { item } | ThreadEvent::ItemUpdated { item } => {
                self.upsert(item.clone());
            }
            ThreadEvent::TextDelta { item_id, delta } => {
                self.append_text(item_id, delta);
            }
            ThreadEvent::Summary { .. }
            | ThreadEvent::Options { .. }
            | ThreadEvent::Commands { .. }
            | ThreadEvent::Usage { .. }
            | ThreadEvent::Queue { .. } => {}
        }
        Applied::Changed
    }

    /// Applies consecutive text events in one append and keeps only the suffix after
    /// the current sequence. The offsets are UTF-8 boundaries in the joined text.
    pub(crate) fn apply_text_deltas(
        &mut self,
        item_id: &str,
        first: u64,
        text: &str,
        ends: &[usize],
    ) -> Applied {
        let last = first + (ends.len() - 1) as u64;
        if last <= self.seq {
            return Applied::Stale;
        }
        if first > self.seq + 1 {
            return Applied::Gap;
        }
        let start = self.seq.checked_sub(first).map_or(0, |i| ends[i as usize]);
        self.seq = last;
        self.append_text(item_id, &text[start..]);
        Applied::Changed
    }

    /// Counts an event this build could not read, so later events still line up.
    pub fn skip(&mut self, seq: u64) -> Applied {
        if seq <= self.seq {
            return Applied::Stale;
        }
        if seq != self.seq + 1 {
            return Applied::Gap;
        }
        self.seq = seq;
        Applied::Changed
    }

    pub fn index_of(&self, id: &str) -> Option<usize> {
        self.positions
            .get(id)
            .map(|&position| (position - self.base) as usize)
    }

    /// An ordinal before the loaded range while older pages remain unread.
    fn is_unloaded(&self, ordinal: u64) -> bool {
        self.has_more && self.cursor.is_some_and(|cursor| ordinal < cursor)
    }

    /// Replaces an item with the same ID or inserts it by ordinal. Items older than the loaded
    /// range wait in `detached` for their page.
    fn upsert(&mut self, item: Item) {
        if let Some(index) = self.index_of(&item.id) {
            if self.items[index].ordinal == item.ordinal {
                self.items[index] = item;
                self.record(Change::Item(index));
                return;
            }
            self.items.remove(index);
            self.reindex();
        }
        if self.detached.contains_key(&item.id) || self.is_unloaded(item.ordinal) {
            self.detached.insert(item.id.clone(), item);
            return;
        }
        let index = self
            .items
            .partition_point(|known| known.ordinal <= item.ordinal);
        if index == self.items.len() {
            self.positions
                .insert(item.id.clone(), self.base + index as i64);
            self.items.push_back(item);
            self.record(Change::Item(index));
        } else {
            self.items.insert(index, item);
            self.reindex();
        }
        if self
            .cursor
            .is_none_or(|cursor| self.items[0].ordinal < cursor)
        {
            self.cursor = Some(self.items[0].ordinal);
        }
    }

    /// Appends streamed text where `docs/API.md` puts it: the text of an agent message or
    /// reasoning item, or the output of a tool call.
    fn append_text(&mut self, item_id: &str, delta: &str) {
        if delta.is_empty() {
            return;
        }
        let index = self.index_of(item_id);
        let item = match index {
            Some(index) => &mut self.items[index],
            None => match self.detached.get_mut(item_id) {
                Some(item) => item,
                None => return,
            },
        };
        match &mut item.kind {
            ItemKind::AgentMessage { text, .. } => {
                let len = text.len();
                text.push_str(delta);
                if let Some(index) = index {
                    self.record(Change::Append(index, len));
                }
                return;
            }
            ItemKind::Reasoning { text, .. } => {
                text.push_str(delta);
            }
            ItemKind::ToolCall(call) => {
                call.append_output(delta);
            }
            _ => return,
        }
        if let Some(index) = index {
            self.record(Change::Item(index));
        }
    }

    /// Adds an older page in front. Items already present are skipped; an item that changed
    /// since the snapshot comes in its newer form. Returns how many were added, so a list can keep
    /// its viewport anchored on the item it showed.
    pub fn prepend(&mut self, page: Vec<Item>, has_more: bool) -> usize {
        let cursor = self.cursor.unwrap_or(u64::MAX);
        let mut older = Vec::with_capacity(page.len());
        for item in page {
            if item.ordinal < cursor && !self.positions.contains_key(&item.id) {
                older.push(self.detached.remove(&item.id).unwrap_or(item));
            }
        }
        older.sort_by_key(|item| item.ordinal);
        older.dedup_by(|later, earlier| later.id == earlier.id);
        self.has_more = has_more;
        // Changed items the page did not repeat still belong to the range it opened.
        let reach = older.first().map(|item| item.ordinal);
        let joined: Vec<String> = self
            .detached
            .values()
            .filter(|item| !has_more || reach.is_some_and(|reach| item.ordinal >= reach))
            .map(|item| item.id.clone())
            .collect();
        if !joined.is_empty() {
            older.extend(joined.iter().filter_map(|id| self.detached.remove(id)));
            older.sort_by_key(|item| item.ordinal);
        }
        let added = older.len();
        if let Some(first) = older.first() {
            self.cursor = Some(first.ordinal.min(cursor));
        }
        for item in older.into_iter().rev() {
            self.base -= 1;
            self.positions.insert(item.id.clone(), self.base);
            self.items.push_front(item);
        }
        self.record(Change::Prepend(added));
        added
    }

    fn reindex(&mut self) {
        self.recent.clear();
        self.revision = next_revision();
        self.base = 0;
        self.positions.clear();
        self.positions.extend(
            self.items
                .iter()
                .enumerate()
                .map(|(position, item)| (item.id.clone(), position as i64)),
        );
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use arco_proto::{
        PermissionOption, PermissionOptionKind, RequestBody, RequestResolution, ToolCall,
        ToolContent, ToolKind, ToolStatus,
    };

    pub(crate) fn message(id: &str, ordinal: u64, text: &str) -> Item {
        Item {
            id: id.into(),
            ordinal,
            ts: None,
            turn_id: None,
            kind: ItemKind::AgentMessage {
                text: text.into(),
                streaming: false,
            },
        }
    }

    fn text_of(timeline: &Timeline, id: &str) -> String {
        match &timeline.item(id).unwrap().kind {
            ItemKind::AgentMessage { text, .. } => text.clone(),
            other => panic!("unexpected {other:?}"),
        }
    }

    fn ids(timeline: &Timeline) -> Vec<&str> {
        timeline
            .items()
            .iter()
            .map(|item| item.id.as_str())
            .collect()
    }

    #[test]
    fn events_apply_once_in_order_and_gaps_are_reported() {
        let mut timeline = Timeline::from_snapshot(vec![message("a", 1, "Hello")], 10, false);
        let delta = |text: &str| ThreadEvent::TextDelta {
            item_id: "a".into(),
            delta: text.into(),
        };
        assert_eq!(timeline.apply(10, &delta(" stale")), Applied::Stale);
        assert_eq!(timeline.apply(11, &delta(" world")), Applied::Changed);
        assert_eq!(timeline.apply(11, &delta(" again")), Applied::Stale);
        assert_eq!(timeline.apply(13, &delta("!")), Applied::Gap);
        assert_eq!(timeline.seq(), 11);
        assert_eq!(text_of(&timeline, "a"), "Hello world");
    }

    #[test]
    fn append_cursor_stops_at_replacements_and_page_changes() {
        let mut t = Timeline::from_snapshot(vec![message("a", 2, "你好")], 1, true);
        let delta = ThreadEvent::TextDelta { item_id: "a".into(), delta: "x".into() };
        let initial = t.revision();
        t.apply(2, &delta);
        t.apply(3, &delta);
        assert_eq!(t.appended_since(initial), Some((0, 6)));
        let before_page = t.revision();
        t.prepend(vec![message("b", 1, "old")], false);
        t.apply(4, &delta);
        assert_eq!(t.appended_since(before_page), None);
        let before_update = t.revision();
        t.apply(5, &ThreadEvent::ItemUpdated { item: message("a", 2, "new") });
        t.apply(6, &delta);
        assert_eq!(t.appended_since(before_update), None);
    }

    #[test]
    fn changed_items_follow_pages_and_coalesce_between_draws() {
        let mut timeline = Timeline::from_snapshot(vec![message("b", 2, "")], 0, true);
        let before = timeline.revision();
        timeline.apply(1, &ThreadEvent::Queue { messages: vec![] });
        assert_eq!(timeline.seq(), 1);
        assert_eq!(timeline.revision(), before);
        let delta = ThreadEvent::TextDelta {
            item_id: "b".into(),
            delta: "x".into(),
        };
        timeline.apply(2, &delta);
        timeline.prepend(vec![message("a", 1, "")], false);
        timeline.apply(3, &delta);
        timeline.apply(
            4,
            &ThreadEvent::ItemAdded {
                item: message("d", 4, ""),
            },
        );
        assert_eq!(
            timeline.changes_since(before),
            Some(Changes {
                updated: vec![1, 2],
                prepended: 1
            })
        );
        let page = timeline.revision();
        timeline.apply(
            5,
            &ThreadEvent::ItemAdded {
                item: message("c", 3, ""),
            },
        );
        assert_eq!(timeline.changes_since(page), None);
        let reordered = timeline.revision();
        for seq in 6..=262 {
            timeline.apply(seq, &delta);
        }
        assert_eq!(timeline.changes_since(reordered), None);
        assert_eq!(
            timeline.changes_since(timeline.revision()),
            Some(Changes::default())
        );
    }

    #[test]
    fn streaming_appends_in_place_and_updates_replace() {
        let mut timeline = Timeline::from_snapshot(Vec::new(), 0, false);
        let mut item = message("m", 5, "");
        item.kind = ItemKind::AgentMessage {
            text: String::new(),
            streaming: true,
        };
        timeline.apply(1, &ThreadEvent::ItemAdded { item });
        for (seq, delta) in [(2, "Fake "), (3, "stream")] {
            timeline.apply(
                seq,
                &ThreadEvent::TextDelta {
                    item_id: "m".into(),
                    delta: delta.into(),
                },
            );
        }
        assert_eq!(text_of(&timeline, "m"), "Fake stream");
        timeline.apply(
            4,
            &ThreadEvent::ItemUpdated {
                item: message("m", 5, "Final"),
            },
        );
        assert_eq!(text_of(&timeline, "m"), "Final");
        // An update for an unknown id is an addition.
        timeline.apply(
            5,
            &ThreadEvent::ItemUpdated {
                item: message("n", 6, "New"),
            },
        );
        assert_eq!(timeline.items().len(), 2);
        // A delta for an item this client never saw is dropped.
        timeline.apply(
            6,
            &ThreadEvent::TextDelta {
                item_id: "missing".into(),
                delta: "x".into(),
            },
        );
        assert_eq!(timeline.items().len(), 2);
    }

    #[test]
    fn tool_output_deltas_follow_the_terminal_block() {
        let call = ToolCall {
            call_id: "c".into(),
            kind: ToolKind::Execute,
            name: Some("shell".into()),
            title: "Run".into(),
            status: ToolStatus::InProgress,
            input: None,
            output: None,
            content: vec![ToolContent::Terminal {
                command: Some("ls".into()),
                cwd: None,
                output: "a\n".into(),
                output_deferred: None,
                exit_code: None,
            }],
            locations: Vec::new(),
            child_thread_ids: Vec::new(),
        };
        let item = Item {
            id: "t".into(),
            ordinal: 1,
            ts: None,
            turn_id: None,
            kind: ItemKind::ToolCall(call),
        };
        let mut timeline = Timeline::from_snapshot(vec![item], 0, false);
        timeline.apply(
            1,
            &ThreadEvent::TextDelta {
                item_id: "t".into(),
                delta: "b\n".into(),
            },
        );
        let ItemKind::ToolCall(call) = &timeline.item("t").unwrap().kind else {
            panic!("tool call expected");
        };
        let ToolContent::Terminal { output, .. } = &call.content[0] else {
            panic!("terminal expected");
        };
        assert_eq!(output, "a\nb\n");
    }

    #[test]
    fn items_stay_ordered_by_ordinal() {
        let mut timeline =
            Timeline::from_snapshot(vec![message("c", 30, ""), message("a", 10, "")], 0, false);
        timeline.apply(
            1,
            &ThreadEvent::ItemAdded {
                item: message("b", 20, ""),
            },
        );
        timeline.apply(
            2,
            &ThreadEvent::ItemAdded {
                item: message("d", 40, ""),
            },
        );
        assert_eq!(ids(&timeline), ["a", "b", "c", "d"]);
        assert_eq!(text_of(&timeline, "d"), "");
        assert_eq!(timeline.item("b").unwrap().ordinal, 20);
    }

    #[test]
    fn older_pages_prepend_only_unknown_older_items() {
        let mut timeline =
            Timeline::from_snapshot(vec![message("c", 3, ""), message("d", 4, "")], 9, true);
        let added = timeline.prepend(
            vec![
                message("b", 2, ""),
                message("a", 1, ""),
                message("c", 3, "dup"),
            ],
            false,
        );
        assert_eq!(added, 2);
        assert!(!timeline.has_more());
        assert_eq!(timeline.older_cursor(), Some(1));
        assert_eq!(timeline.snapshot_seq(), 9);
        assert_eq!(ids(&timeline), ["a", "b", "c", "d"]);
        assert_eq!(text_of(&timeline, "c"), "");
        // Positions stay right after the front grew.
        assert_eq!(timeline.item("a").unwrap().ordinal, 1);
        assert_eq!(timeline.item("d").unwrap().ordinal, 4);
    }

    /// The newest page is loaded (ordinals 901-1000) when another device answers the request at
    /// ordinal 200. The update waits for its page; paging still walks back from 901 and reads every
    /// ordinal exactly once.
    #[test]
    fn updates_to_unloaded_items_never_move_the_paging_cursor() {
        let page = |from: u64, to: u64| -> Vec<Item> {
            (from..=to)
                .map(|ordinal| message(&format!("m{ordinal}"), ordinal, "old"))
                .collect()
        };
        let mut timeline = Timeline::from_snapshot(page(901, 1000), 50, true);
        timeline.apply(
            51,
            &ThreadEvent::ItemUpdated {
                item: message("m200", 200, "answered elsewhere"),
            },
        );
        timeline.apply(
            52,
            &ThreadEvent::TextDelta {
                item_id: "m200".into(),
                delta: "!".into(),
            },
        );
        assert_eq!(timeline.items().len(), 100);
        assert_eq!(timeline.older_cursor(), Some(901));
        assert!(timeline.item("m200").is_none());

        let mut requested = Vec::new();
        while timeline.has_more() {
            let before = timeline.older_cursor().unwrap();
            requested.push(before);
            let from = before.saturating_sub(100).max(1);
            timeline.prepend(page(from, before - 1), from > 1);
        }
        assert_eq!(requested, [901, 801, 701, 601, 501, 401, 301, 201, 101]);
        let ordinals: Vec<u64> = timeline.items().iter().map(|item| item.ordinal).collect();
        assert_eq!(ordinals, (1..=1000).collect::<Vec<_>>());
        assert_eq!(text_of(&timeline, "m200"), "answered elsewhere!");
        assert_eq!(text_of(&timeline, "m199"), "old");
    }

    #[test]
    fn a_detached_update_joins_even_when_its_page_skips_it() {
        let mut timeline =
            Timeline::from_snapshot(vec![message("c", 30, ""), message("d", 40, "")], 5, true);
        timeline.apply(
            6,
            &ThreadEvent::ItemUpdated {
                item: message("b", 20, "changed"),
            },
        );
        // The host's page leaves the changed item out; it still lands in order.
        timeline.prepend(vec![message("a", 10, "")], false);
        assert_eq!(ids(&timeline), ["a", "b", "c", "d"]);
        assert_eq!(text_of(&timeline, "b"), "changed");
    }

    #[test]
    fn pending_requests_are_the_unresolved_ones() {
        let request = |id: &str, resolution: Option<RequestResolution>| Item {
            id: id.into(),
            ordinal: id.len() as u64,
            ts: None,
            turn_id: None,
            kind: ItemKind::Request(InteractionRequest {
                request_id: id.into(),
                call_id: None,
                title: "Run?".into(),
                detail: None,
                body: RequestBody::Permission {
                    options: vec![PermissionOption {
                        id: "allow".into(),
                        label: "Allow".into(),
                        kind: PermissionOptionKind::AllowOnce,
                    }],
                },
                resolution,
            }),
        };
        let timeline = Timeline::from_snapshot(
            vec![
                request("p", None),
                request("pp", Some(RequestResolution::Cancelled)),
            ],
            0,
            false,
        );
        let pending: Vec<_> = timeline
            .pending_requests()
            .map(|request| request.request_id.as_str())
            .collect();
        assert_eq!(pending, ["p"]);
    }
}
