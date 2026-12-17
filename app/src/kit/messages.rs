// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// LICENSES/Apache-2.0.txt and NOTICE.
//
// Adapted from Moly Kit v0.2.4 `widgets/messages.rs`. Changes for Arco: rows come from the open
// Arco timeline (read in place through `Scope`, never copied) and are grouped like Kettu's
// conversation, with runs of reasoning and tool steps folded into one expandable work line; the
// last row marks the end of a reply even when the reply fills several screens; long messages and
// outputs are drawn as several rows, so no row lays out more text than the glyph atlas holds;
// the grouping and each item's text are worked out once per change, not once per frame; the
// line in view stays in place when the lines change; pictures decode in the background and open
// full screen; agent Markdown is reshaped for the Markdown view; line actions become Arco app
// actions bound to the item each row showed when it was drawn; request buttons take Kettu's
// emphasis and the relay's answer state. The jump-to-bottom button and the code copy handling
// are kept.

use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    rc::Rc,
    time::{Duration, Instant},
};

use arco_mobile_core::{
    media,
    proto::{
        InteractionRequest, Item, ItemKind, NoticeLevel, RequestBody, RequestResolution,
        StopReason, ThreadStatus,
    },
    session::{Answerable, Session},
    timeline::Timeline,
    tr, trf,
};
use makepad_code_editor::code_view::CodeViewWidgetRefExt;
use makepad_widgets::*;

use crate::{
    images::{self, Cache as ImageCache},
    kit::{chat_line::ChatLineAction, message_loading::MessageLoadingWidgetRefExt},
    render::{self, Anchor, Line, StepIcon, Tone},
    state::{AppAction, AppState, ImageKey, Picker},
    text,
};

/// Choice buttons a request line has room for. With more choices the last one opens them all.
const REQUEST_BUTTONS: usize = 4;
/// The largest a picture in a message is shown, in layout units.
const PICTURE_SIDE: f64 = 200.0;
/// Pictures side by side are smaller.
const PICTURE_SIDE_MANY: f64 = 104.0;

/// Keep the first visible row at the top even after several input events were
/// coalesced. Unknown heights are resolved by PortalList on this draw.
fn normalize_scroll(
    mut row: usize,
    mut offset: f64,
    count: usize,
    heights: &BTreeMap<usize, f64>,
) -> (usize, f64) {
    if row > count || !offset.is_finite() {
        return (count, 0.0);
    }
    while row > 0 && offset > 0.0 {
        let Some(h) = heights.get(&(row - 1)) else {
            break;
        };
        row -= 1;
        offset -= h;
    }
    while row < count && offset < 0.0 {
        let Some(h) = heights.get(&row) else {
            break;
        };
        if offset + *h > 0.0 {
            break;
        }
        row += 1;
        offset += h;
    }
    if row == 0 {
        offset = offset.min(0.0);
    }
    if row == count {
        offset = offset.max(0.0);
    }
    (row, offset)
}

/// What one row showed when it was last drawn. A tap acts on that, never on whatever sits at the
/// same position after an older page or a new snapshot moved the rows.
#[derive(Debug, Clone, Default)]
struct DrawnRow {
    visible: bool,
    item_id: String,
    /// What a tap on the row's header expands: an item ID, or a work line's key.
    toggle: Option<String>,
    /// The action of each choice button of a pending request, in button order.
    choices: Vec<AppAction>,
    /// Pictures the row shows.
    pictures: usize,
}

/// What the rows of one item draw, worked out again only when the item changes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ItemView {
    joins_work: bool,
    simple_stream: bool,
    /// The parts of a message's text, or of an expanded step's output.
    parts: Rc<Vec<String>>,
    /// The files a user message names.
    files: Rc<str>,
    /// A cache key per picture the item carries, in order.
    pictures: Rc<Vec<String>>,
}

/// Characters whose glyphs the still list rasterizes ahead between two resets of the atlas, at
/// most. At 64 device pixels per em (third_party/makepad-draw) the 4096² atlas holds about
/// 3,000 CJK glyphs.
const WARM_LIMIT: usize = 1_500;
/// How much of the atlas height may be filled before rasterizing ahead stops: the text drawn on
/// demand, bold and code among it, needs the rest, and a full atlas resets.
const WARM_FILL_LIMIT: f32 = 0.5;
/// What one still frame may spend rasterizing glyphs ahead. On OpenGL the whole atlas is
/// uploaded after it as well.
const WARM_BUDGET: Duration = Duration::from_millis(4);
/// Characters laid out and rasterized together.
const WARM_BATCH: usize = 24;
/// Characters looked at between two looks at the clock.
const WARM_CHECK: usize = 64;
/// Lines around the viewport looked at, nearest first.
const WARM_LINES: usize = 160;

/// What a warming scan belongs to: the conversation shown (counted up at each change), the
/// timeline revision and the expanded steps its rows were made from, the line count and the
/// first visible line. All copied, so comparing it each frame allocates nothing.
type WarmPlace = (u64, Option<u64>, usize, usize, usize);

/// Rasterizing glyphs ahead while the list is still.
#[derive(Default)]
struct Warming {
    /// Characters whose glyphs were rasterized ahead since the atlas last reset.
    warmed: HashSet<char>,
    /// The atlas resets those glyphs came after.
    resets: u64,
    /// What the progress below belongs to.
    place: Option<WarmPlace>,
    /// Lines of the warming order fully looked at for `place`.
    scanned: usize,
    /// Byte offset in the next line where looking goes on.
    offset: usize,
    /// Characters taken but not rasterized yet, when a frame ran out of time.
    batch: String,
    /// How many characters `batch` holds.
    batched: usize,
    /// Nothing is left to warm for `place`.
    done: bool,
    /// The next frame, asked for to go on.
    frame: NextFrame,
}

/// The projection belongs to one open conversation. A scroll reads it without touching items.
#[derive(Default)]
struct Rows {
    revision: Option<u64>,
    expanded: Rc<HashSet<String>>,
    working: bool,
    lines: Vec<Line>,
    anchors: Vec<Option<Anchor>>,
    views: HashMap<String, ItemView>,
    summaries: HashMap<usize, render::WorkSummary>,
}

impl Rows {
    fn target(&self, timeline: &Timeline, id: &str) -> Option<usize> {
        let index = timeline.index_of(id)?;
        let start = render::row_start(&self.lines, index);
        let end = render::row_start(&self.lines, index + 1);
        if start < end {
            // Prefer the actual step inside an expanded group.
            return Some(if matches!(self.lines[start], Line::Work { .. }) {
                (start + 1).min(end - 1)
            } else {
                start
            });
        }
        let before = start.checked_sub(1)?;
        matches!(self.lines[before], Line::Work { end, .. } if index < end).then_some(before)
    }

    fn append_reply(&mut self, timeline: &Timeline) -> Option<usize> {
        let (index, len) = timeline.appended_since(self.revision?)?;
        let item = &timeline.items()[index];
        let ItemKind::AgentMessage { text, streaming: true } = &item.kind else {
            return None;
        };
        let view = self.views.get_mut(&item.id)?;
        let delta = text.get(len..)?;
        let suffix = if len == 0 { delta } else { delta.trim_start_matches([' ', '\t']) };
        if !view.simple_stream || !text::simple_paragraph(suffix) {
            return None;
        }
        let parts = Rc::make_mut(&mut view.parts);
        let old = parts.len();
        text::append_paragraph(parts, delta);
        let start = render::row_start(&self.lines, index);
        let dirty = start + old - 1;
        if parts.len() > old {
            if let Line::Part { last, .. } = &mut self.lines[dirty] {
                *last = false;
            }
            for part in old..parts.len() {
                let at = start + part;
                self.lines.insert(at, Line::Part { index, part, last: part + 1 == parts.len() });
                self.anchors.insert(at, Some(Anchor { item_id: item.id.clone(), part, work: false }));
            }
        }
        self.revision = Some(timeline.revision());
        Some(dirty)
    }

    fn locate(&self, timeline: &Timeline, anchor: &Anchor) -> Option<usize> {
        let index = timeline.index_of(&anchor.item_id)?;
        let start = render::row_start(&self.lines, index);
        let end = render::row_start(&self.lines, index + 1);
        render::find(&self.lines[start..end], timeline.items(), anchor).map(|at| start + at)
    }

    fn current(&self, timeline: &Timeline, expanded: &Rc<HashSet<String>>, working: bool) -> bool {
        self.revision == Some(timeline.revision())
            && Rc::ptr_eq(&self.expanded, expanded)
            && self.working == working
    }

    /// Return the first row whose widget or measured height may be stale.
    fn sync(
        &mut self,
        timeline: &Timeline,
        expanded: &Rc<HashSet<String>>,
        working: bool,
        scope: &str,
    ) -> usize {
        let items = timeline.items();
        if Rc::ptr_eq(&self.expanded, expanded)
            && self.working == working
            && let Some(dirty) = self.append_reply(timeline)
        {
            return dirty;
        }
        let changes = self.revision.and_then(|rev| timeline.changes_since(rev));
        let mut updated;
        let rebuild;
        if let Some(changes) = changes {
            updated = changes.updated;
            updated.extend(0..changes.prepended);
            rebuild = changes.prepended > 0
                || timeline.has_more() != matches!(self.lines.first(), Some(Line::Older));
            if !Rc::ptr_eq(&self.expanded, expanded) {
                for id in self.expanded.symmetric_difference(expanded) {
                    updated.extend(timeline.index_of(id));
                    if let Some(first) = id.strip_prefix("work:") {
                        updated.extend(timeline.index_of(first));
                    }
                }
            }
            updated.sort_unstable();
            updated.dedup();
        } else {
            self.views.clear();
            updated = (0..items.len()).collect();
            rebuild = true;
        }

        let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
        for index in updated {
            let item = &items[index];
            let view = derive(item, expanded.contains(&item.id), scope);
            let joins = view.joins_work;
            let old = self.views.insert(item.id.clone(), view);
            if rebuild || ranges.last().is_some_and(|r| r.contains(&index)) {
                continue;
            }
            let range = if joins || old.is_some_and(|v| v.joins_work) {
                render::affected(items, index)
            } else {
                index..index + 1
            };
            if let Some(last) = ranges.last_mut().filter(|r| r.end >= range.start) {
                last.end = range.end.max(last.end);
            } else {
                ranges.push(range);
            }
        }
        self.revision = Some(timeline.revision());
        self.expanded = expanded.clone();
        self.working = working;
        let parts = |i: usize| self.views[&items[i].id].parts.len().max(1);
        let summarize = |line: &Line| match *line {
            Line::Work { first, end } => Some((first, render::work_summary(items.range(first..end)))),
            _ => None,
        };
        if rebuild {
            self.lines = render::lines(items, timeline.has_more(), working, expanded, parts, parts);
            self.summaries = self.lines.iter().filter_map(summarize).collect();
            self.anchors = (0..self.lines.len())
                .map(|at| render::anchor(&self.lines, items, at))
                .collect();
            return 0;
        }

        let mut first = usize::MAX;
        for range in ranges.into_iter().rev() {
            let start = render::row_start(&self.lines, range.start);
            let end = render::row_start(&self.lines, range.end);
            let mut rows = Vec::new();
            render::append_lines(&mut rows, items, range, expanded, parts, parts);
            for line in &self.lines[start..end] {
                if let Line::Work { first, .. } = line {
                    self.summaries.remove(first);
                }
            }
            self.summaries.extend(rows.iter().filter_map(summarize));
            let anchors = (0..rows.len()).map(|i| render::anchor(&rows, items, i));
            self.anchors.splice(start..end, anchors);
            self.lines.splice(start..end, rows);
            first = start;
        }
        let busy = working && !items.back().is_some_and(render::is_live);
        if busy != matches!(self.lines.last(), Some(Line::Working)) {
            if busy {
                self.lines.push(Line::Working);
                self.anchors.push(None);
            } else {
                self.lines.pop();
                self.anchors.pop();
            }
            first = first.min(self.lines.len() - usize::from(busy));
        }
        // The paging and activity rows borrow the anchor of the adjacent content.
        if timeline.has_more() {
            self.anchors[0] = render::anchor(&self.lines, items, 0);
        }
        if busy {
            let last = self.lines.len() - 1;
            self.anchors[last] = render::anchor(&self.lines, items, last);
        }
        first
    }
}

live_design! {
    use link::theme::*;
    use link::widgets::*;
    use link::moly_kit_theme::*;
    use link::shaders::*;

    use crate::kit::chat_line::*;

    pub Messages = {{Messages}} {
        width: Fill, height: Fill
        flow: Overlay,

        user_measure: { text_style: <UserBubbleFont> {} }
        icon_thought: dep("crate://self/resources/icons/spark.svg"),
        icon_command: dep("crate://self/resources/icons/terminal.svg"),
        icon_file: dep("crate://self/resources/icons/file.svg"),
        icon_edit: dep("crate://self/resources/icons/edit.svg"),
        icon_tool: dep("crate://self/resources/icons/tool.svg"),
        icon_closed: dep("crate://self/resources/icons/next.svg"),
        icon_open: dep("crate://self/resources/icons/down.svg"),
        icon_done: dep("crate://self/resources/icons/check.svg"),
        icon_stopped: dep("crate://self/resources/icons/stop.svg"),

        list = <PortalList> {
            width: Fill, height: Fill
            auto_tail: false,
            // A row scrolled out lends its widget to the next row of the same kind, which
            // fills every part of it again. Building a fresh widget tree for each row that
            // scrolls in cost more than drawing it.
            reuse_items: true,
            max_pull_down: 0.0,
            Tail = <View> { width: Fill, height: 4 }
            capture_overload: true
            scroll_bar: {
                bar_size: 0.0,
            }
            OlderLine = <OlderLine> {}
            UserLine = <UserLine> {}
            UserPart = <UserPart> {}
            AgentLine = <AgentLine> {}
            AgentPart = <AgentPart> {}
            WorkLine = <WorkLine> {}
            StepLine = <StepLine> {}
            StepPart = <StepPart> {}
            PlanLine = <PlanLine> {}
            RequestLine = <RequestLine> {}
            RequestPart = <NoticeLine> {}
            NoticeLine = <NoticeLine> {}
            TurnLine = <TurnLine> {}
            LoadingLine = <LoadingLine> {}
            Empty = <View> { height: 0 }
        }
        <View> {
            width: Fill, height: Fill
            align: {x: 1.0, y: 1.0},
            padding: {right: 12, bottom: 8}
            jump_to_bottom = <Button> {
                width: 36,
                height: 36,
                text: "",
                margin: {left: 2, right: 2, top: 2, bottom: 10},
                icon_walk: {
                    width: 16, height: 16
                    margin: {left: 4.5, top: 6.5},
                }
                draw_icon: {
                    svg_file: dep("crate://self/resources/kit/jump_to_bottom.svg")
                    color: #1C1B1F,
                    color_hover: #x0
                }
                draw_bg: {
                    fn pixel(self) -> vec4 {
                        let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                        let center = self.rect_size * 0.5;
                        let radius = min(self.rect_size.x, self.rect_size.y) * 0.5;

                        sdf.circle(center.x, center.y, radius - 1.0);
                        sdf.fill_keep(#fff);
                        sdf.stroke(#EAECF0, 1.5);

                        return sdf.result
                    }
                }
            }
        }
    }
}

/// The open conversation as a virtual list: only visible lines are laid out.
#[derive(Live, Widget, LiveHook)]
pub struct Messages {
    #[deref]
    deref: View,

    #[live]
    user_measure: DrawText,
    #[live]
    icon_thought: LiveValue,
    #[live]
    icon_command: LiveValue,
    #[live]
    icon_file: LiveValue,
    #[live]
    icon_edit: LiveValue,
    #[live]
    icon_tool: LiveValue,
    #[live]
    icon_closed: LiveValue,
    #[live]
    icon_open: LiveValue,
    #[live]
    icon_done: LiveValue,
    #[live]
    icon_stopped: LiveValue,

    #[rust]
    rows: Rows,

    /// The top was visible while older history exists.
    #[rust]
    want_older: bool,

    #[rust]
    at_end: bool,
    #[rust]
    sync_jump: NextFrame,
    #[rust]
    last_position: Option<(usize, f64)>,
    #[rust]
    heights: BTreeMap<usize, f64>,
    #[rust]
    measured_width: f64,

    /// Jump to the newest line on the next draw and keep following it.
    #[rust]
    follow: bool,
    #[rust]
    jump_item: Option<String>,

    /// Glyphs rasterized ahead while the list is still.
    #[rust]
    warming: Warming,
    /// Counts the conversations the list showed, for `warming`.
    #[rust]
    shown_serial: u64,

    /// Rows of the last draw, by list index.
    #[rust]
    drawn: HashMap<usize, DrawnRow>,
    #[rust]
    drawn_revision: u64,

    /// The host and thread the last draw showed.
    #[rust]
    drawn_for: Option<(String, String)>,

    /// Thumbnails of the open thread's pictures.
    #[rust]
    thumbs: ImageCache,
    #[rust]
    thumbs_changed: bool,
}

const PICTURE_SLOTS: [&[LiveId]; 4] = [ids!(img0), ids!(img1), ids!(img2), ids!(img3)];

impl Widget for Messages {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.deref.handle_event(cx, event, scope);
        if self.sync_jump.is_event(event).is_some() || self.warming.frame.is_event(event).is_some()
        {
            self.redraw(cx);
        }
        if let Event::Signal = event
            && self.thumbs.poll(cx)
        {
            self.thumbs_changed = true;
            self.redraw(cx);
        }
        let uid = self.widget_uid();

        let Event::Actions(actions) = event else {
            return;
        };
        let list = self.portal_list(ids!(list));
        if self.button(ids!(jump_to_bottom)).clicked(actions) {
            self.follow_end();
            self.redraw(cx);
        }
        // A Markdown message can hold several code blocks; copy the one whose button fired.
        if let Some(action) = actions.widget_action(ids!(copy_code_button))
            && action.widget().as_button().pressed(actions)
        {
            let code = action
                .widget_nth(2)
                .widget(ids!(code_view))
                .as_code_view()
                .text();
            cx.copy_to_clipboard(&code);
            cx.widget_action(uid, &scope.path, AppAction::CopyText(String::new()));
        }
        let mut intents = Vec::new();
        if let Some(state) = scope.data.get::<AppState>() {
            for (index, item) in list.items_with_actions(actions) {
                for action in item.filter_actions(actions) {
                    let line = action.cast::<ChatLineAction>();
                    if let Some(intent) = self.intent(state, index, line) {
                        intents.push(intent);
                    }
                }
            }
        }
        for intent in intents {
            cx.widget_action(uid, &scope.path, intent);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let list = self.portal_list(ids!(list));
        let list_uid = list.widget_uid();
        while let Some(widget) = self.deref.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() == list_uid
                && let Some(state) = scope.data.get::<AppState>()
            {
                self.draw_list(cx, widget.as_portal_list(), state);
            }
        }
        if std::mem::take(&mut self.want_older) {
            cx.widget_action(self.widget_uid(), &scope.path, AppAction::LoadOlder);
        }
        // PortalList only finalizes alignment after the last visible row.
        if self.drawn_for.is_some() {
            self.last_position = Some((list.first_id(), list.scroll_position()));
            let end = self.rows.lines.len();
            let at_end = end == 0 || tail_visible(
                list.position_of_item(cx, end),
                list.area().rect(cx).size.y,
            );
            if self.at_end != at_end {
                self.at_end = at_end;
                self.button(ids!(jump_to_bottom)).set_visible(cx, !at_end);
                self.sync_jump = cx.new_next_frame();
            }
        }
        DrawStep::done()
    }
}

impl Messages {
    /// Shows the newest line and follows new output, for example after the user sends.
    pub fn follow_end(&mut self) {
        self.jump_item = None;
        self.follow = true;
    }

    /// Resolve against the current projection on the next draw, after any prepend.
    pub fn jump_to_item(&mut self, cx: &mut Cx, item_id: &str) {
        self.follow = false;
        self.jump_item = Some(item_id.to_owned());
        self.redraw(cx);
    }

    fn draw_list(&mut self, cx: &mut Cx2d, list_ref: PortalListRef, state: &AppState) {
        let Some((active, thread, timeline)) = state.active.as_ref().and_then(|active| {
            let thread = active.session.thread.as_ref()?;
            Some((active, thread, thread.timeline.as_ref()?))
        }) else {
            self.drawn_for = None;
            self.drawn.clear();
            return;
        };
        let same_thread = self
            .drawn_for
            .as_ref()
            .is_some_and(|(host, id)| *host == active.record.id && *id == thread.id);
        if !same_thread {
            self.drawn_for = Some((active.record.id.clone(), thread.id.clone()));
            self.shown_serial += 1;
            self.rows = Rows::default();
            self.thumbs.clear();
        }
        let items = timeline.items();
        let first = list_ref.first_id();
        let scroll = list_ref.scroll_position();
        let working = thread
            .summary
            .as_ref()
            .is_some_and(|s| s.status == ThreadStatus::Running);
        let (looked_at, dirty) = if self.rows.current(timeline, &state.expanded, working) {
            (None, usize::MAX)
        } else {
            let anchor = self.rows.anchors.get(first).cloned().flatten();
            let scope = format!("{}/{}", active.record.id, thread.id);
            (
                anchor,
                self.rows.sync(timeline, &state.expanded, working, &scope),
            )
        };
        let count = self.rows.lines.len();
        let width = cx.turtle().inner_rect().size.x;
        let resized = (width - self.measured_width).abs() > 0.5;
        if resized || dirty == 0 {
            self.heights.clear();
            self.measured_width = width;
        } else if dirty != usize::MAX {
            self.heights.split_off(&dirty);
        }
        let jump = std::mem::take(&mut self.follow);
        // A decoded image or the keyboard can change row height even
        // when no timeline event arrived. Keep the end pinned until the user moves.
        let pinned = self.at_end && self.last_position == Some((first, scroll));
        list_ref.set_tail_range(false);
        if let Some(at) = self.jump_item.take().and_then(|id| self.rows.target(timeline, &id)) {
            list_ref.set_first_id_and_scroll(at, 0.0);
        } else if !same_thread || jump || pinned {
            // A small terminal row lets the list lay out even a screen-high reply from below.
            list_ref.set_first_id_and_scroll(count, 0.0);
        } else {
            let line = if first >= dirty && self.rows.anchors.get(first) != Some(&looked_at) {
                looked_at
                    .and_then(|a| self.rows.locate(timeline, &a))
                    .unwrap_or(first)
            } else {
                first
            };
            let (line, offset) = normalize_scroll(line, scroll, count, &self.heights);
            list_ref.set_first_id_and_scroll(line, offset);
        }
        let start = list_ref.first_id();
        let offset = list_ref.scroll_position();
        let mut list = list_ref.borrow_mut().unwrap();
        list.set_item_range(cx, 0, count + 1);
        let mut reached_tail = false;
        let same_session_state = self.drawn_revision == active.session.controls_revision();
        self.drawn_revision = active.session.controls_revision();

        while let Some(index) = list.next_visible_item(cx) {
            // PortalList asks for a predecessor even when the first row already
            // covers the top edge. Skip shaping a whole off-screen Markdown block.
            // At the tail it needs those heights to align the bottom, so retain them.
            if index < start && offset <= 0.0 && !reached_tail {
                continue;
            }
            if index == count {
                reached_tail = true;
                list.item(cx, index, live_id!(Tail))
                    .draw_all(cx, &mut Scope::empty());
                continue;
            }
            if index > count {
                continue;
            }

            // PortalList must still visit the widget to retain it and position it this frame.
            let row = if !resized
                && index < dirty
                && let Some(previous) = self.drawn.get_mut(&index)
                && (previous.pictures == 0 || !self.thumbs_changed)
                && let Some((template, _)) = list.get_item(index)
                && (template != live_id!(RequestLine) || same_session_state)
            {
                previous.visible = true;
                list.item(cx, index, template)
            } else {
                let (row, mut drawn) = match self.rows.lines[index] {
                    Line::Older => {
                        let row = list.item(cx, index, live_id!(OlderLine));
                        let text = if thread.loading_older {
                            tr!("正在加载更早的消息…", "Loading earlier messages…")
                        } else {
                            tr!("向上滑动查看更早的消息", "Scroll up for earlier messages")
                        };
                        row.label(ids!(text)).set_text(cx, text);
                        row.draw_all(cx, &mut Scope::empty());
                        if !thread.loading_older && !thread.loading {
                            self.want_older = true;
                        }
                        continue;
                    }
                    Line::Working => {
                        let (row, kept) = list.item_with_existed(cx, index, live_id!(LoadingLine));
                        // A row from the reuse pool missed its timer while it waited there.
                        row.message_loading(ids!(loading)).animate(cx, !kept);
                        row.draw_all(cx, &mut Scope::empty());
                        continue;
                    }
                    Line::Item(at) => {
                        self.draw_item(cx, &mut list, index, &items[at], &active.session, 0)
                    }
                    Line::Part {
                        index: at,
                        part,
                        last,
                    } => match items[at].kind {
                        ItemKind::UserMessage { .. } | ItemKind::AgentMessage { .. } => {
                            self.draw_part(cx, &mut list, index, &items[at], part, last)
                        }
                        _ => self.draw_item(cx, &mut list, index, &items[at], &active.session, part),
                    },
                    Line::Work { first, .. } => {
                        let row = list.item(cx, index, live_id!(WorkLine));
                        let key = render::work_key(&items[first]);
                        let open = state.expanded.contains(&key);
                        let summary = &self.rows.summaries[&first];
                        let columns = text::columns(width - 110.0, 10.0);
                        row.label(ids!(summary))
                            .set_text(cx, &text::one_line(&summary.text, columns));
                        let tone = if summary.failed {
                            Tone::Danger
                        } else if summary.live {
                            Tone::Active
                        } else {
                            Tone::Muted
                        };
                        self.set_icon(cx, &row, summary.icon, tone);
                        self.set_chevron(cx, &row, open);
                        row.view(ids!(live)).set_visible(cx, summary.live);
                        let drawn = DrawnRow {
                            item_id: items[first].id.clone(),
                            toggle: Some(key),
                            ..Default::default()
                        };
                        (row, drawn)
                    }
                    Line::Step { index: at, grouped } => {
                        self.draw_step(cx, &mut list, index, &items[at], state, grouped, width)
                    }
                    Line::StepPart {
                        index: at,
                        part,
                        grouped,
                    } => self.draw_step_part(cx, &mut list, index, &items[at], part, grouped),
                };
                drawn.visible = true;
                self.drawn.insert(index, drawn);
                row
            };
            row.draw_all(cx, &mut Scope::empty());
            let height = row.area().rect(cx).size.y;
            if height.is_finite() && height > 0.0 {
                self.heights.insert(index, height);
            }
        }
        self.drawn.retain(|_, row| std::mem::take(&mut row.visible));
        self.thumbs_changed = false;
        // A glyph not in the atlas yet is rasterized by the frame that first draws it, and on
        // OpenGL each frame that adds glyphs uploads the whole atlas. While the list is still,
        // rasterize the glyphs of the rows around the viewport, so rows scrolled in later find
        // theirs. A frame that moved asks for one more, which finds the list still once the
        // movement ends; each still frame does a share and asks for the next.
        let still = self.last_position == Some((first, scroll));
        let expanded = Rc::as_ptr(&self.rows.expanded) as usize;
        let place = (self.shown_serial, self.rows.revision, expanded, count, start);
        let warming = &mut self.warming;
        // A reset of the atlas dropped every glyph warmed before it.
        let resets = atlas_state(cx).1;
        if resets != warming.resets {
            warming.resets = resets;
            warming.warmed.clear();
            warming.batch.clear();
            warming.batched = 0;
            warming.place = None;
        }
        if warming.place != Some(place) {
            warming.place = Some(place);
            warming.scanned = 0;
            warming.offset = 0;
            warming.done = false;
        }
        if !working && !warming.done {
            if !still || warm_glyphs(cx, &self.user_measure, warming, &self.rows, items, start) {
                warming.frame = cx.new_next_frame();
            } else {
                warming.done = true;
            }
        }
    }

    fn view_of(&self, item: &Item) -> ItemView {
        self.rows.views.get(&item.id).cloned().unwrap_or_default()
    }

    fn draw_item(
        &mut self,
        cx: &mut Cx2d,
        list: &mut PortalList,
        index: usize,
        item: &Item,
        session: &Session,
        part: usize,
    ) -> (WidgetRef, DrawnRow) {
        let mut drawn = DrawnRow {
            item_id: item.id.clone(),
            ..Default::default()
        };
        let row = match &item.kind {
            ItemKind::UserMessage { .. } => {
                let view = self.view_of(item);
                let row = list.item(cx, index, live_id!(UserLine));
                let count = view.parts.len();
                fill_user_part(
                    &self.user_measure,
                    cx,
                    &row,
                    view.parts.first().map_or("", String::as_str),
                    0,
                    count,
                );
                let files = count <= 1 && !view.files.is_empty();
                row.view(ids!(files_box)).set_visible(cx, files);
                row.label(ids!(files)).set_text(cx, &view.files);
                drawn.pictures = fill_pictures(cx, &row, item, &view.pictures, 4, &mut self.thumbs);
                row
            }
            ItemKind::AgentMessage { streaming, .. } => {
                let view = self.view_of(item);
                let row = list.item(cx, index, live_id!(AgentLine));
                let single = view.parts.len() <= 1;
                set_writing(cx, &row, single && *streaming);
                row.widget(ids!(markdown))
                    .set_text(cx, view.parts.first().map_or("", String::as_str));
                if single {
                    drawn.pictures =
                        fill_pictures(cx, &row, item, &view.pictures, 4, &mut self.thumbs);
                } else {
                    hide_pictures(cx, &row, 4);
                }
                row
            }
            ItemKind::Plan { entries } => {
                let row = list.item(cx, index, live_id!(PlanLine));
                row.label(ids!(title)).set_text(cx, tr!("计划", "Plan"));
                row.label(ids!(progress))
                    .set_text(cx, &render::plan_progress(entries));
                row.label(ids!(text)).set_text(cx, &self.rows.views[&item.id].parts[part]);
                row
            }
            ItemKind::Request(request) => {
                let parts = &self.rows.views[&item.id].parts;
                if part + 1 < parts.len() {
                    // Only the final part offers actions, after the full request.
                    let row = list.item(cx, index, live_id!(RequestPart));
                    row.label(ids!(text)).set_text(cx, &parts[part]);
                    row
                } else {
                    let row = list.item(cx, index, live_id!(RequestLine));
                    let tail = (parts.len() > 1).then(|| parts[part].as_str());
                    drawn.choices = self.fill_request(cx, &row, session, request, tail);
                    row
                }
            }
            ItemKind::Notice { level, .. } => {
                let row = list.item(cx, index, live_id!(NoticeLine));
                let (fill, ink) = match level {
                    NoticeLevel::Info => (rgb(0xF1F2F4), rgb(0x48525F)),
                    NoticeLevel::Warning => (rgb(0xF9F4E6), rgb(0x936600)),
                    NoticeLevel::Error => (rgb(0xFAF3F2), rgb(0xAC3B2D)),
                };
                row.view(ids!(box))
                    .apply_over(cx, live! { draw_bg: { color: (fill) } });
                row.label(ids!(text))
                    .apply_over(cx, live! { draw_text: { color: (ink) } });
                row.label(ids!(text)).set_text(cx, &self.rows.views[&item.id].parts[part]);
                row
            }
            ItemKind::TurnEnd {
                stop_reason,
                usage,
                duration_ms,
            } => {
                let row = list.item(cx, index, live_id!(TurnLine));
                let tokens = usage
                    .as_ref()
                    .and_then(|usage| Some((usage.input?, usage.output?)));
                row.label(ids!(text))
                    .set_text(cx, &render::turn_end(*stop_reason, *duration_ms, tokens));
                let (icon, color) = match stop_reason {
                    StopReason::EndTurn => (self.icon_done.clone(), rgb(0x22A06B)),
                    StopReason::Cancelled => (self.icon_stopped.clone(), rgb(0x9A9A9A)),
                    _ => (self.icon_stopped.clone(), rgb(0xDC3F3A)),
                };
                row.widget(ids!(icon)).apply_over(
                    cx,
                    live! { draw_icon: { svg_file: (icon), color: (color) } },
                );
                row
            }
            // Steps are drawn as step lines; nothing else reaches here.
            ItemKind::Reasoning { .. } | ItemKind::ToolCall(_) => {
                list.item(cx, index, live_id!(Empty))
            }
        };
        (row, drawn)
    }

    /// A later part of a long user message or agent reply.
    fn draw_part(
        &mut self,
        cx: &mut Cx2d,
        list: &mut PortalList,
        index: usize,
        item: &Item,
        part: usize,
        last: bool,
    ) -> (WidgetRef, DrawnRow) {
        let view = self.view_of(item);
        let text = view.parts.get(part).map_or("", String::as_str);
        let mut drawn = DrawnRow {
            item_id: item.id.clone(),
            ..Default::default()
        };
        let row = match &item.kind {
            ItemKind::UserMessage { .. } => {
                let row = list.item(cx, index, live_id!(UserPart));
                fill_user_part(&self.user_measure, cx, &row, text, part, view.parts.len());
                row.view(ids!(files_box))
                    .set_visible(cx, last && !view.files.is_empty());
                row.label(ids!(files)).set_text(cx, &view.files);
                row
            }
            ItemKind::AgentMessage { streaming, .. } => {
                let row = list.item(cx, index, live_id!(AgentPart));
                set_writing(cx, &row, last && *streaming);
                row.widget(ids!(markdown)).set_text(cx, text);
                if last {
                    drawn.pictures =
                        fill_pictures(cx, &row, item, &view.pictures, 4, &mut self.thumbs);
                } else {
                    hide_pictures(cx, &row, 4);
                }
                row
            }
            _ => list.item(cx, index, live_id!(Empty)),
        };
        (row, drawn)
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_step(
        &mut self,
        cx: &mut Cx2d,
        list: &mut PortalList,
        index: usize,
        item: &Item,
        state: &AppState,
        grouped: bool,
        width: f64,
    ) -> (WidgetRef, DrawnRow) {
        let row = list.item(cx, index, live_id!(StepLine));
        let open = state.expanded.contains(&item.id);
        let (title, status) = render::step_line(item);
        let indent = if grouped { 30.0 } else { 12.0 };
        let columns = text::columns(width - indent - 110.0, 10.0);
        row.label(ids!(title))
            .set_text(cx, &text::one_line(&title, columns));
        row.view(ids!(state_box)).set_visible(cx, status.is_some());
        let tone = status.map_or(Tone::Muted, |(_, tone)| tone);
        if let Some((text, tone)) = status {
            let color = tone_color(tone);
            let label = row.label(ids!(state));
            label.set_text(cx, text);
            label.apply_over(cx, live! { draw_text: { color: (color) } });
        }
        self.set_icon(cx, &row, render::step_icon(item), tone);
        self.set_chevron(cx, &row, open);
        row.apply_over(cx, live! { padding: { left: (indent) } });
        row.view(ids!(body)).set_visible(cx, open);
        let mut drawn = DrawnRow {
            item_id: item.id.clone(),
            toggle: Some(item.id.clone()),
            ..Default::default()
        };
        if open {
            let view = self.view_of(item);
            let single = view.parts.len() <= 1;
            drawn.pictures = self.fill_step_body(cx, &row, item, &view, 0, single);
        } else {
            hide_pictures(cx, &row, 2);
        }
        (row, drawn)
    }

    /// A later part of an expanded step's output.
    fn draw_step_part(
        &mut self,
        cx: &mut Cx2d,
        list: &mut PortalList,
        index: usize,
        item: &Item,
        part: usize,
        grouped: bool,
    ) -> (WidgetRef, DrawnRow) {
        let row = list.item(cx, index, live_id!(StepPart));
        let indent = if grouped { 56.0 } else { 38.0 };
        row.apply_over(cx, live! { padding: { left: (indent) } });
        let view = self.view_of(item);
        let last = part + 1 >= view.parts.len();
        let pictures = self.fill_step_body(cx, &row, item, &view, part, last);
        let drawn = DrawnRow {
            item_id: item.id.clone(),
            pictures,
            ..Default::default()
        };
        (row, drawn)
    }

    /// One part of a step's output: reasoning as muted Markdown, a tool's output as code, and
    /// under the last part the tool's pictures. Returns how many pictures it shows.
    fn fill_step_body(
        &mut self,
        cx: &mut Cx2d,
        row: &WidgetRef,
        item: &Item,
        view: &ItemView,
        part: usize,
        last: bool,
    ) -> usize {
        let text = view.parts.get(part).map_or("", String::as_str);
        let reasoning = matches!(item.kind, ItemKind::Reasoning { .. });
        row.view(ids!(code)).set_visible(cx, !reasoning);
        row.view(ids!(thought)).set_visible(cx, reasoning);
        if reasoning {
            row.widget(ids!(thought.text)).set_text(cx, text);
        } else {
            row.label(ids!(code.text)).set_text(cx, text);
        }
        if last && !reasoning {
            fill_pictures(cx, row, item, &view.pictures, 2, &mut self.thumbs)
        } else {
            hide_pictures(cx, row, 2);
            0
        }
    }

    fn set_icon(&self, cx: &mut Cx, row: &WidgetRef, icon: StepIcon, tone: Tone) {
        let svg = match icon {
            StepIcon::Thought => self.icon_thought.clone(),
            StepIcon::Command => self.icon_command.clone(),
            StepIcon::File => self.icon_file.clone(),
            StepIcon::Edit => self.icon_edit.clone(),
            StepIcon::Tool => self.icon_tool.clone(),
        };
        let color = match tone {
            Tone::Muted => rgb(0x6E6E6E),
            tone => tone_color(tone),
        };
        row.widget(ids!(icon))
            .apply_over(cx, live! { draw_icon: { svg_file: (svg), color: (color) } });
    }

    fn set_chevron(&self, cx: &mut Cx, row: &WidgetRef, open: bool) {
        let svg = if open {
            self.icon_open.clone()
        } else {
            self.icon_closed.clone()
        };
        row.widget(ids!(chevron))
            .apply_over(cx, live! { draw_icon: { svg_file: (svg) } });
    }

    /// Fills a request line and returns what each of its choice buttons does.
    fn fill_request(
        &self,
        cx: &mut Cx2d,
        row: &WidgetRef,
        session: &Session,
        request: &InteractionRequest,
        tail: Option<&str>,
    ) -> Vec<AppAction> {
        let title = if tail.is_some() {
            text::one_line(&request.title, 56)
        } else {
            request.title.clone()
        };
        row.label(ids!(title)).set_text(cx, &title);
        let detail = tail.or(request.detail.as_deref()).unwrap_or_default();
        row.view(ids!(detail)).set_visible(cx, !detail.is_empty());
        row.label(ids!(detail.text)).set_text(cx, detail);
        let pending = request.resolution.is_none();
        let busy = session.thread.as_ref()
            .is_some_and(|thread| thread.responding.contains(&request.request_id));
        // While a reload is on its way the request may already be settled elsewhere; through a
        // relay the host must also list this occurrence before it takes an answer.
        let answerable = if pending {
            session.answerable(&request.request_id)
        } else {
            Answerable::OnHost
        };
        let frozen = busy || answerable != Answerable::Yes;
        let buttons = if pending {
            request_buttons(request)
        } else {
            Vec::new()
        };
        let mut first_allow = true;
        for (position, id) in [ids!(opt0), ids!(opt1), ids!(opt2), ids!(opt3)]
            .iter()
            .enumerate()
        {
            let button = row.button(*id);
            match buttons.get(position) {
                Some((label, reject, _)) => {
                    button.set_visible(cx, true);
                    button.set_text(cx, label);
                    // Kettu's order of emphasis: the first allowing choice is soft blue, other
                    // allowing choices are outlined, declining choices are outlined in red.
                    let (base, line, text) = match (*reject, first_allow) {
                        (true, _) => (rgb(0xFFFFFF), rgb(0xE2E2E4), rgb(0xDC3F3A)),
                        (false, true) => (rgb(0xE8F0FC), vec4(0.0, 0.0, 0.0, 0.0), rgb(0x0060E2)),
                        (false, false) => (rgb(0xFFFFFF), rgb(0xE2E2E4), rgb(0x1F1F1F)),
                    };
                    if !*reject {
                        first_allow = false;
                    }
                    let enabled = if frozen { 0.0 } else { 1.0 };
                    button.apply_over(
                        cx,
                        live! {
                            draw_bg: { base: (base), line: (line), enabled: (enabled) }
                            draw_text: { color: (text), color_hover: (text), color_down: (text), color_focus: (text) }
                        },
                    );
                    button.set_enabled(cx, !frozen);
                }
                None => button.set_visible(cx, false),
            }
        }
        let questions = matches!(request.body, RequestBody::Questions { .. });
        for (id, text) in [
            (ids!(answer), tr!("回答问题", "Answer")),
            (ids!(dismiss), tr!("忽略", "Dismiss")),
        ] {
            let button = row.button(id);
            button.set_visible(cx, pending && questions);
            button.set_enabled(cx, !frozen);
            if button.text() != text {
                button.set_text(cx, text);
            }
        }
        row.view(ids!(actions)).set_visible(cx, pending);
        let status = match request.resolution.as_ref() {
            Some(_) if tail.is_some() => String::new(),
            Some(_) => render::resolution_label(request).unwrap_or_default(),
            None if busy => tr!("正在发送你的回答…", "Sending your answer…").to_owned(),
            None => match answerable {
                Answerable::Yes => String::new(),
                Answerable::Syncing => {
                    tr!("正在同步会话…", "Updating the conversation…").to_owned()
                }
                Answerable::Uncertain => tr!(
                    "上一次的回答可能已生效，正在等电脑确认。",
                    "An earlier answer may already apply. Waiting for the computer."
                )
                .to_owned(),
                Answerable::OnHost => tr!(
                    "这个请求需要在电脑上处理。",
                    "Handle this request on the computer."
                )
                .to_owned(),
            },
        };
        row.view(ids!(status_box))
            .set_visible(cx, !status.is_empty());
        row.label(ids!(status)).set_text(cx, &status);
        let name = if pending {
            tr!("等待你处理", "Waiting for you")
        } else {
            tr!("请求", "Request")
        };
        row.label(ids!(name)).set_text(cx, name);
        let (badge, label) = if pending {
            (rgb(0xF2581B), rgb(0xF2581B))
        } else {
            (rgb(0x9A9A9A), rgb(0x6E6E6E))
        };
        row.view(ids!(badge))
            .apply_over(cx, live! { draw_bg: { color: (badge) } });
        row.label(ids!(name))
            .apply_over(cx, live! { draw_text: { color: (label) } });
        buttons.into_iter().map(|(_, _, action)| action).collect()
    }

    /// Turns a line action into an app action for the item the row showed when it was drawn.
    /// Nothing happens if the screen moved to another host or thread since.
    fn intent(&self, state: &AppState, index: usize, line: ChatLineAction) -> Option<AppAction> {
        let active = state.active.as_ref()?;
        let thread = active.session.thread.as_ref()?;
        let (host_id, thread_id) = self.drawn_for.as_ref()?;
        if *host_id != active.record.id || *thread_id != thread.id {
            return None;
        }
        let drawn = self.drawn.get(&index)?;
        let item = thread.timeline.as_ref()?.item(&drawn.item_id)?;
        match line {
            ChatLineAction::Menu => Some(crate::screens::chat_actions::item_menu(&item.id)),
            ChatLineAction::Toggle => drawn.toggle.clone().map(AppAction::ToggleItem),
            ChatLineAction::Option(position) => drawn.choices.get(position).cloned(),
            ChatLineAction::Image(position) if position < drawn.pictures => {
                Some(AppAction::ViewImage(ImageKey::Item {
                    item_id: item.id.clone(),
                    index: position,
                }))
            }
            ChatLineAction::Answer => match &item.kind {
                ItemKind::Request(request) => {
                    Some(AppAction::OpenQuestions(request.request_id.clone()))
                }
                _ => None,
            },
            ChatLineAction::Dismiss => match &item.kind {
                ItemKind::Request(request) => Some(AppAction::Respond {
                    request_id: request.request_id.clone(),
                    resolution: RequestResolution::Cancelled,
                }),
                _ => None,
            },
            ChatLineAction::Image(_) | ChatLineAction::None => None,
        }
    }
}

/// The row reserves 72 and 16 on the sides, the bubble another 14 on each side.
/// A Fit label has no line-breaking constraint. Only use it when it fits unwrapped.
fn fits_user_row(row_width: f64, text_width: f64) -> bool {
    text_width.ceil() + 72.0 + 16.0 + 2.0 * 14.0 <= row_width
}

/// Line indices by distance from `start`, the first visible line: that line, then the lines
/// below and above it in turn, so both directions of scrolling are covered first nearby.
fn warm_order(start: usize, count: usize) -> impl Iterator<Item = usize> {
    let start = start.min(count);
    (0..count).flat_map(move |distance| {
        let below = (start + distance < count).then_some(start + distance);
        let above = start.checked_sub(distance + 1);
        below.into_iter().chain(above)
    })
}

/// The text a line draws, for rasterizing its glyphs ahead.
fn line_text<'a>(rows: &'a Rows, items: &VecDeque<Item>, line: &Line) -> Option<&'a str> {
    let (index, part) = match *line {
        Line::Item(index) | Line::Step { index, .. } => (index, 0),
        Line::Part { index, part, .. } | Line::StepPart { index, part, .. } => (index, part),
        Line::Older | Line::Work { .. } | Line::Working => return None,
    };
    let view = rows.views.get(&items.get(index)?.id)?;
    view.parts.get(part).map(String::as_str)
}

/// The grayscale atlas's filled share and reset count.
fn atlas_state(cx: &Cx2d) -> (f32, u64) {
    let fonts = cx.fonts.borrow();
    let rasterizer = fonts.rasterizer().borrow();
    let atlas = rasterizer.grayscale_atlas();
    (atlas.filled(), atlas.resets())
}

/// Whether rasterizing ahead takes this character: CJK ideographs, kana, CJK punctuation and
/// full-width forms, whose glyphs are many and costly. Everything else, emoji in the color atlas
/// among it, is left to the frames that draw it.
fn warmable(ch: char) -> bool {
    matches!(ch, '\u{2E80}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}')
}

/// Whether rasterizing ahead must stop: the atlas is [`WARM_FILL_LIMIT`] full, or
/// [`WARM_LIMIT`] characters are done.
fn warm_full(cx: &Cx2d, warming: &Warming) -> bool {
    warming.warmed.len() >= WARM_LIMIT || atlas_state(cx).0 >= WARM_FILL_LIMIT
}

/// Rasterizes the glyphs of characters not seen yet in the [`WARM_LINES`] lines nearest
/// `start`, going on exactly where the last frame stopped, until [`WARM_BUDGET`] is spent or
/// [`warm_full`] says to stop. Returns whether to go on in another frame.
fn warm_glyphs(
    cx: &mut Cx2d,
    draw: &DrawText,
    warming: &mut Warming,
    rows: &Rows,
    items: &VecDeque<Item>,
    start: usize,
) -> bool {
    let started = Instant::now();
    let dpi = cx.current_dpi_factor() as f32;
    // What the last frame took goes first, so every frame makes progress.
    if warming.batched > 0 {
        rasterize_ahead(cx, draw, &warming.batch, dpi);
        warming.batch.clear();
        warming.batched = 0;
        if started.elapsed() >= WARM_BUDGET {
            return true;
        }
    }
    if warm_full(cx, warming) {
        return false;
    }
    let lines: Vec<usize> = warm_order(start, rows.lines.len()).take(WARM_LINES).collect();
    let mut looked = 0;
    while let Some(&index) = lines.get(warming.scanned) {
        let text = line_text(rows, items, &rows.lines[index]).unwrap_or("");
        let rest = text.get(warming.offset..).unwrap_or("");
        for (at, ch) in rest.char_indices() {
            looked += 1;
            if looked % WARM_CHECK == 0 && started.elapsed() >= WARM_BUDGET {
                // This character is next; what the batch holds goes first then.
                warming.offset += at;
                return true;
            }
            if !warmable(ch) || warming.warmed.contains(&ch) {
                continue;
            }
            if warming.warmed.len() >= WARM_LIMIT {
                break;
            }
            warming.warmed.insert(ch);
            warming.batch.push(ch);
            warming.batched += 1;
            if warming.batched == WARM_BATCH {
                rasterize_ahead(cx, draw, &warming.batch, dpi);
                warming.batch.clear();
                warming.batched = 0;
                if warm_full(cx, warming) {
                    return false;
                }
                if started.elapsed() >= WARM_BUDGET {
                    warming.offset += at + ch.len_utf8();
                    return true;
                }
            }
        }
        warming.scanned += 1;
        warming.offset = 0;
    }
    rasterize_ahead(cx, draw, &warming.batch, dpi);
    warming.batch.clear();
    warming.batched = 0;
    false
}

/// Lays `text` out with the body font and rasterizes every glyph into the atlas. The atlas keys
/// a glyph by font and outline only, as every glyph has one size there.
fn rasterize_ahead(cx: &mut Cx2d, draw: &DrawText, text: &str, dpi: f32) {
    if text.is_empty() {
        return;
    }
    let laid_out = draw.layout(cx, 0.0, 0.0, None, false, Align::default(), text);
    for row in &laid_out.rows {
        for glyph in &row.glyphs {
            let _ = glyph.rasterize(glyph.font_size_in_lpxs * dpi);
        }
    }
}

/// The space between two lines of the bubble text: what a line break adds to two lines' height.
fn line_gap(measure: &DrawText, cx: &mut Cx2d) -> f64 {
    let height = |cx: &mut Cx2d, text: &str| {
        measure
            .layout(cx, 0.0, 0.0, None, false, Align::default(), text)
            .size_in_lpxs
            .height
    };
    let one = height(cx, "国");
    let two = height(cx, "国\n国");
    f64::from((two - 2.0 * one).max(0.0))
}

/// One part of the user's text in the bubble: square where it meets the parts before and after.
fn fill_user_part(
    measure: &DrawText,
    cx: &mut Cx2d,
    row: &WidgetRef,
    text: &str,
    part: usize,
    count: usize,
) {
    let outer = row.view(ids!(bubble_box));
    outer.set_visible(cx, !text.is_empty());
    let label = row.label(ids!(markdown));
    crate::style::set_label(cx, &label, text);
    let first = part == 0;
    let last = part + 1 >= count;
    // The parts of a long message read as one bubble: no space between their rows, square and
    // seamless where they meet (the bubble shader's joined edges), round at the two ends.
    // Where two parts meet, the line break between them leaves the gap a break inside one
    // part leaves.
    let top = if first { 10.0 } else { line_gap(measure, cx) };
    let bottom = if last { 10.0 } else { 0.0 };
    let (joined_top, joined_bottom) = (f32::from(!first), f32::from(!last));
    let bubble = row.view(ids!(bubble));
    bubble.apply_over(
        cx,
        live! {
            padding: { top: (top), bottom: (bottom) }
            draw_bg: { joined_top: (joined_top), joined_bottom: (joined_bottom) }
        },
    );
    let (row_top, row_bottom) = (if first { 12.0 } else { 0.0 }, if last { 6.0 } else { 0.0 });
    row.apply_over(cx, live! { padding: { top: (row_top), bottom: (row_bottom) } });
    // Fit around a Fill child has no intrinsic width. Makepad measures that
    // combination at zero and wraps each character onto its own invisible line.
    let available = cx.turtle().inner_rect().size.x;
    let full = count > 1
        || !fits_user_row(
            available,
            measure
                .layout(cx, 0.0, 0.0, None, false, Align::default(), text)
                .size_in_lpxs
                .width as f64,
        );
    if full {
        outer.apply_over(cx, live! { width: Fill });
        bubble.apply_over(cx, live! { width: Fill });
        label.apply_over(cx, live! { width: Fill });
    } else {
        outer.apply_over(cx, live! { width: Fit });
        bubble.apply_over(cx, live! { width: Fit });
        label.apply_over(cx, live! { width: Fit });
    }
}

fn set_writing(cx: &mut Cx2d, row: &WidgetRef, writing: bool) {
    row.view(ids!(meta_box)).set_visible(cx, writing);
    if writing {
        crate::style::set_label(cx, &row.label(ids!(meta)), tr!("正在输入…", "writing…"));
    }
}

/// Hides the row's pictures and lets go of their textures, which a row reused for another line
/// would otherwise keep alive.
fn hide_pictures(cx: &mut Cx, row: &WidgetRef, slots: usize) {
    for slot in PICTURE_SLOTS.iter().take(slots) {
        release_picture(cx, &row.view(slot).image(ids!(image)));
    }
    row.view(ids!(images)).set_visible(cx, false);
}

/// Lets go of a picture's texture: the image's own and the one its last draw handed to the
/// shader, which a hidden image never draws again to clear.
pub(crate) fn release_picture(cx: &mut Cx, image: &ImageRef) {
    image.set_texture(cx, None);
    if let Some(mut inner) = image.borrow_mut() {
        inner.draw_bg.draw_vars.empty_texture(0);
    }
}

/// Shows the item's pictures in the row's slots, decoding them in the background, and returns
/// how many slots it fills. With more pictures than slots, the last slot says how many more
/// there are; they are paged through full screen.
fn fill_pictures(
    cx: &mut Cx2d,
    row: &WidgetRef,
    item: &Item,
    keys: &[String],
    slots: usize,
    thumbs: &mut ImageCache,
) -> usize {
    let shown = keys.len().min(slots);
    let side = if shown > 1 {
        PICTURE_SIDE_MANY
    } else {
        PICTURE_SIDE
    };
    let mut visible = 0;
    for (position, slot) in PICTURE_SLOTS.iter().take(slots).enumerate() {
        let view = row.view(slot);
        let decoded = keys.get(position).and_then(|key| {
            thumbs.get(key, images::THUMB_SIDE, || {
                media::item_images(item)
                    .get(position)
                    .map(|image| image.data.to_owned())
            })
        });
        view.set_visible(cx, decoded.is_some());
        let Some(decoded) = decoded else {
            // A reused row lets go of the picture it showed for another line.
            release_picture(cx, &view.image(ids!(image)));
            continue;
        };
        visible += 1;
        let (width, height) = images::fit(decoded.width, decoded.height, side, side);
        let picture = view.image(ids!(image));
        picture.set_texture(cx, Some(decoded.texture));
        picture.apply_over(cx, live! { width: (width), height: (height) });
        let more = keys.len().saturating_sub(slots);
        let badge = position + 1 == slots && more > 0;
        view.view(ids!(more)).set_visible(cx, badge);
        if badge {
            view.label(ids!(count)).set_text(cx, &format!("+{more}"));
        }
    }
    row.view(ids!(images)).set_visible(cx, visible > 0);
    shown
}

/// What an item's rows draw: its text in parts, the files it names and keys of its pictures.
fn derive(item: &Item, open: bool, scope: &str) -> ItemView {
    if !open
        && matches!(
            item.kind,
            ItemKind::Reasoning { .. } | ItemKind::ToolCall(_)
        )
    {
        return ItemView {
            joins_work: true,
            ..Default::default()
        };
    }
    let pictures: Vec<String> = media::item_images(item)
        .iter()
        .enumerate()
        .map(|(position, image)| {
            images::content_key(&format!("{scope}/{}/{position}", item.id), image.data)
        })
        .collect();
    let (parts, files) = match &item.kind {
        ItemKind::UserMessage { content } => {
            let (body, files) = render::user_content(content);
            // Blank lines at the ends would show as empty space inside the bubble.
            let body = body.trim_start_matches(['\n', '\r']).trim_end();
            let parts = if body.is_empty() {
                Vec::new()
            } else {
                text::plain_parts(body)
            };
            (parts, text::one_line(&files, 96))
        }
        ItemKind::Plan { entries } => (text::plain_parts(&render::plan_text(entries)), String::new()),
        ItemKind::Notice { text, .. } => (text::plain_parts(text.trim()), String::new()),
        ItemKind::Request(request) => {
            let mut body = request.title.clone();
            if let Some(detail) = &request.detail {
                body.push('\n');
                body.push_str(detail);
            }
            if let Some(status) = render::resolution_label(request) {
                body.push('\n');
                body.push_str(&status);
            }
            (text::plain_parts(&body), String::new())
        }
        ItemKind::AgentMessage { text, .. } => (
            text::markdown_parts(&render::agent_markdown(text)),
            String::new(),
        ),
        ItemKind::Reasoning { text, .. } if open => (
            text::markdown_parts(&render::agent_markdown(text)),
            String::new(),
        ),
        ItemKind::ToolCall(call) if open => (
            text::plain_parts(&render::tool_details(call)),
            String::new(),
        ),
        _ => (Vec::new(), String::new()),
    };
    ItemView {
        joins_work: render::joins_work(item),
        simple_stream: matches!(&item.kind, ItemKind::AgentMessage { text, streaming: true }
            if text::simple_paragraph(text)),
        parts: Rc::new(parts),
        files: files.into(),
        pictures: Rc::new(pictures),
    }
}

/// The choice buttons of a pending permission request: label, whether it declines, and its
/// action, bound to this request and option ID. Past the buttons' room the last one opens every
/// choice in a sheet.
fn request_buttons(request: &InteractionRequest) -> Vec<(String, bool, AppAction)> {
    let RequestBody::Permission { options } = &request.body else {
        return Vec::new();
    };
    let labels = render::permission_options(request);
    let direct = if options.iter().any(|o| text::one_line(&o.label, 36) != o.label) {
        0
    } else if options.len() > REQUEST_BUTTONS {
        REQUEST_BUTTONS - 1
    } else {
        options.len()
    };
    let mut buttons: Vec<(String, bool, AppAction)> = options[..direct]
        .iter()
        .zip(labels)
        .map(|(option, (label, reject))| {
            let action = AppAction::Respond {
                request_id: request.request_id.clone(),
                resolution: RequestResolution::Selected {
                    option_id: option.id.clone(),
                },
            };
            (label, reject, action)
        })
        .collect();
    if direct < options.len() {
        buttons.push((
            trf!("全部选项（{}）", "All choices ({})", options.len()),
            false,
            AppAction::OpenPicker(Picker::Request {
                request_id: request.request_id.clone(),
            }),
        ));
    }
    buttons
}

fn tone_color(tone: Tone) -> Vec4 {
    match tone {
        Tone::Muted => rgb(0x6E6E6E),
        Tone::Active => rgb(0x0060E2),
        Tone::Danger => rgb(0xDC3F3A),
    }
}

/// `0xRRGGBB` as an opaque color, like Moly Kit's `hex_rgb_color`.
fn rgb(hex: u32) -> Vec4 {
    let channel = |shift: u32| ((hex >> shift) & 0xFF) as f32 / 255.0;
    vec4(channel(16), channel(8), channel(0), 1.0)
}

fn tail_visible(top: Option<f64>, height: f64) -> bool {
    top.is_some_and(|y| y >= -1.0 && y + 4.0 <= height + 1.0)
}

impl MessagesRef {
    /// Jump to a loaded item, or its header if folded. Missing items are ignored.
    pub fn jump_to_item(&self, cx: &mut Cx, item_id: &str) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.jump_to_item(cx, item_id);
        }
    }

    /// See [`Messages::follow_end`].
    pub fn follow_end(&self, cx: &mut Cx) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.follow_end();
            inner.redraw(cx);
        }
    }

    /// Whether the last draw showed the end of the conversation, where a failed turn ends.
    pub fn tail_in_view(&self) -> bool {
        self.borrow().is_some_and(|inner| inner.at_end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use arco_mobile_core::proto::{
        ContentBlock, PermissionOption, PermissionOptionKind, ThreadEvent,
    };

    #[test]
    fn only_cjk_glyphs_are_rasterized_ahead() {
        for ch in ['汉', '。', 'か', '，', '你'] {
            assert!(warmable(ch), "{ch}");
        }
        // ASCII is a small set, and emoji would fill the color atlas.
        for ch in ['a', ' ', '😀', '✅', 'é'] {
            assert!(!warmable(ch), "{ch}");
        }
    }

    #[test]
    fn glyphs_are_warmed_nearest_the_viewport_first_in_both_directions() {
        assert_eq!(warm_order(3, 7).collect::<Vec<_>>(), [3, 2, 4, 1, 5, 0, 6]);
        assert_eq!(warm_order(0, 3).collect::<Vec<_>>(), [0, 1, 2]);
        assert_eq!(warm_order(5, 3).collect::<Vec<_>>(), [2, 1, 0]);
        assert_eq!(warm_order(0, 0).count(), 0);
    }

    #[test]
    fn incremental_rows_match_rebuilding_across_group_and_page_boundaries() {
        let make = |ordinal: u64, step: bool, body: &str| {
            let text = body.to_owned();
            let mut it = item(if step {
                ItemKind::Reasoning {
                    text,
                    streaming: false,
                }
            } else {
                ItemKind::AgentMessage {
                    text,
                    streaming: false,
                }
            });
            it.id = ordinal.to_string();
            it.ordinal = ordinal;
            it
        };
        let mut timeline = Timeline::from_snapshot(
            vec![
                make(1, false, "history"),
                make(2, true, "think"),
                make(3, false, ""),
                make(4, true, "check"),
                make(5, false, "reply"),
            ],
            0,
            true,
        );
        let mut open = Rc::new(HashSet::new());
        let mut rows = Rows::default();
        let check = |rows: &mut Rows, timeline: &Timeline, open: &Rc<HashSet<String>>, working| {
            let first = rows.sync(timeline, open, working, "h/t");
            let mut fresh = Rows::default();
            fresh.sync(timeline, open, working, "h/t");
            assert_eq!(rows.lines, fresh.lines);
            assert_eq!(rows.anchors, fresh.anchors);
            assert_eq!(rows.views, fresh.views);
            assert_eq!(rows.summaries, fresh.summaries);
            assert!(rows.current(timeline, open, working));
            first
        };
        check(&mut rows, &timeline, &open, true);
        assert_eq!(rows.target(&timeline, "4"), Some(2));
        assert_eq!(rows.target(&timeline, "missing"), None);
        let history = rows.views["1"].parts.clone();
        Rc::make_mut(&mut open).extend(["work:2".into(), "2".into()]);
        assert_eq!(check(&mut rows, &timeline, &open, true), 2);
        assert_eq!(rows.target(&timeline, "2"), Some(3));
        assert_eq!(rows.target(&timeline, "4"), Some(4));
        timeline.apply(
            1,
            &ThreadEvent::ItemUpdated {
                item: make(3, false, "visible"),
            },
        );
        timeline.apply(
            2,
            &ThreadEvent::TextDelta {
                item_id: "5".into(),
                delta: "long ".repeat(500),
            },
        );
        check(&mut rows, &timeline, &open, false);
        timeline.apply(
            3,
            &ThreadEvent::ItemUpdated {
                item: make(3, false, ""),
            },
        );
        check(&mut rows, &timeline, &open, true);
        timeline.apply(
            4,
            &ThreadEvent::ItemAdded {
                item: make(6, false, "next"),
            },
        );
        assert_eq!(
            check(&mut rows, &timeline, &open, true),
            rows.lines.len() - 2
        );
        let anchor = rows.anchors[1].clone().unwrap();
        timeline.prepend(vec![make(0, false, "older")], true);
        check(&mut rows, &timeline, &open, false);
        assert_eq!(rows.locate(&timeline, &anchor), Some(2));
        assert!(Rc::ptr_eq(&history, &rows.views["1"].parts));
        let reopened = Timeline::from_snapshot(vec![make(1, false, "new")], 0, false);
        check(&mut rows, &reopened, &open, false);
        assert_eq!(rows.views["1"].parts.concat(), "new");
    }

    #[test]
    fn follow_requires_the_full_tail_after_alignment() {
        assert!(!tail_visible(None, 400.));
        assert!(!tail_visible(Some(399.), 400.));
        assert!(tail_visible(Some(396.), 400.));
        assert!(tail_visible(Some(104.), 400.));
    }

    #[test]
    fn long_cards_keep_their_text_in_bounded_rows() {
        use arco_mobile_core::proto::{PlanEntry, PlanStatus};
        let long = "界".repeat(1900);
        let mut req = request(1);
        req.title = long.clone();
        req.detail = Some(long.clone());
        req.resolution = Some(RequestResolution::Answered {
            answers: BTreeMap::from([("q".into(), vec![long.clone()])]),
        });
        let plan = ItemKind::Plan {
            entries: vec![PlanEntry { content: long, status: PlanStatus::Pending }],
        };
        for (kind, expected) in [(plan, 1900), (ItemKind::Request(req), 5700)] {
            let view = derive(&item(kind), false, "h/t");
            assert_eq!(view.parts.concat().matches('界').count(), expected);
            assert!(view.parts.iter().all(|s| text::weight(s) <= text::PART_WEIGHT));
        }
    }

    #[test]
    fn coalesced_scroll_keeps_a_visible_row_in_both_directions() {
        let heights = BTreeMap::from([(0, 32.), (1, 300.), (2, 18.), (3, 40.)]);
        assert_eq!(normalize_scroll(0, -350., 4, &heights), (3, 0.));
        assert_eq!(normalize_scroll(3, 48., 4, &heights), (1, -270.));
        assert_eq!(normalize_scroll(3, 600., 4, &heights), (0, 0.));
        assert_eq!(normalize_scroll(1, -500., 4, &heights), (4, 0.));
        assert_eq!(normalize_scroll(30, -17., 4, &heights), (4, 0.));
        assert_eq!(normalize_scroll(0, 60., 0, &heights), (0, 0.));
    }

    fn request(choices: usize) -> InteractionRequest {
        InteractionRequest {
            request_id: "req".into(),
            call_id: None,
            title: "Run?".into(),
            detail: None,
            body: RequestBody::Permission {
                options: (0..choices)
                    .map(|index| PermissionOption {
                        id: format!("o{index}"),
                        label: format!("Choice {index}"),
                        kind: if index == choices - 1 {
                            PermissionOptionKind::RejectOnce
                        } else {
                            PermissionOptionKind::AllowOnce
                        },
                    })
                    .collect(),
            },
            resolution: None,
        }
    }

    #[test]
    fn request_buttons_carry_their_request_and_reach_every_choice() {
        let two = request_buttons(&request(2));
        assert_eq!(two.len(), 2);
        assert!(
            matches!(&two[1].2, AppAction::Respond { request_id, resolution: RequestResolution::Selected { option_id } }
            if request_id == "req" && option_id == "o1")
        );
        assert!(two[1].1, "the last choice declines");
        // Five choices: three buttons and one that opens all five, so the fifth (here the
        // rejection) is never out of reach.
        let five = request_buttons(&request(5));
        assert_eq!(five.len(), REQUEST_BUTTONS);
        assert_eq!(five[3].0, "全部选项（5）");
        assert!(
            matches!(&five[3].2, AppAction::OpenPicker(Picker::Request { request_id }) if request_id == "req")
        );
    }

    fn item(kind: ItemKind) -> Item {
        Item {
            id: "i".into(),
            ordinal: 0,
            ts: None,
            turn_id: None,
            kind,
        }
    }

    #[test]
    fn image_only_rows_always_have_a_text_marker() {
        for (mime, data) in [("image/gif", "R0lGODlh"), ("image/webp", "UklGRg=="), ("image/png", "AAAA")] {
            let user = item(ItemKind::UserMessage {
                content: vec![ContentBlock::Image {
                    mime_type: mime.into(), data: Some(data.into()), uri: None,
                }],
            });
            let agent = item(ItemKind::AgentMessage {
                text: format!("![](data:{mime};base64,{data})"), streaming: false,
            });
            for row in [user, agent] {
                let view = derive(&row, false, "h/t");
                assert_eq!(view.pictures.len(), 1);
                assert!(view.parts[0].contains("图片"));
            }
        }
    }

    #[test]
    fn user_bubble_wraps_before_the_first_character_leaves_the_screen() {
        assert!(fits_user_row(320., 32.));
        assert!(fits_user_row(320., 204.));
        assert!(!fits_user_row(320., 204.1));
        assert!(!fits_user_row(320., 430.53));
        assert!(fits_user_row(600., 430.53));
    }

    #[test]
    fn split_user_messages_keep_the_first_middle_and_last_parts() {
        let body = "请核对项目里的设置，检查代码与设计是否一致。".repeat(21);
        let user = item(ItemKind::UserMessage {
            content: vec![ContentBlock::Text { text: body.clone() }],
        });
        let view = derive(&user, false, "h/t");
        assert!(view.parts.len() >= 3);
        assert_eq!(view.parts.concat(), body);
        let items = std::collections::VecDeque::from([user]);
        let lines = render::lines(
            &items,
            false,
            false,
            &HashSet::new(),
            |_| view.parts.len(),
            |_| 1,
        );
        assert_eq!(lines.len(), view.parts.len());
        for (index, line) in lines.into_iter().enumerate() {
            assert!(!view.parts[index].is_empty());
            if index == 0 {
                assert!(matches!(line, Line::Item(0)));
            } else {
                assert!(
                    matches!(line,Line::Part{index:0,part,last} if part==index && last==(index+1==view.parts.len()))
                );
            }
        }
    }

    #[test]
    fn a_long_reply_is_drawn_in_parts_and_its_view_follows_changes() {
        let long: String = (0..2000)
            .map(|at| char::from_u32(0x4E00 + at).unwrap())
            .collect();
        let reply = item(ItemKind::AgentMessage {
            text: long.clone(),
            streaming: true,
        });
        let view = derive(&reply, false, "h/t");
        assert!(view.parts.len() >= 6, "{} parts", view.parts.len());
        assert!(
            view.parts
                .iter()
                .all(|part| text::weight(part) <= text::PART_WEIGHT)
        );
        let mut timeline = Timeline::from_snapshot(vec![reply], 0, false);
        let mut rows = Rows::default();
        let expanded = Rc::default();
        rows.sync(&timeline, &expanded, true, "h/t");
        timeline.apply(
            1,
            &ThreadEvent::TextDelta {
                item_id: "i".into(),
                delta: "。".into(),
            },
        );
        assert_eq!(rows.sync(&timeline, &expanded, true, "h/t"), view.parts.len() - 1);
        assert_eq!(rows.views["i"].parts.concat(), format!("{long}。"));
    }
}
