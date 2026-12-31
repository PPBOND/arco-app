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
    ops::Range,
    rc::Rc,
    sync::Arc,
    time::{Duration, Instant},
};

use arco_mobile_core::{
    media,
    proto::{
        InteractionRequest, Item, ItemKind, MessageSource, NoticeLevel, PlanStatus, RequestBody,
        RequestResolution, StopReason, ThreadStatus, ToolStatus,
    },
    session::{Answerable, ChatPicture, Link, PictureKey, Session},
    timeline::Timeline,
    tr, trf,
};
use makepad_code_editor::code_view::CodeViewWidgetRefExt;
use makepad_widgets::{
    makepad_draw::{shader::draw_text::TextStyle, text::layouter::LaidoutText},
    *,
};
use super::motion::Motion;

use crate::{
    diagrams,
    images::{self, Cache as ImageCache, Decoded},
    kit::{chat_line::ChatLineAction, message_markdown::visit_code_text},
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

fn loaded_older_items(previous: Option<u64>, current: Option<u64>) -> bool {
    previous.zip(current).is_some_and(|(before, after)| after < before)
}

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
    widget: Option<WidgetUid>,
    item_id: String,
    /// What a tap on the row's header expands: an item ID, or a work line's key.
    toggle: Option<String>,
    /// The action of each choice button of a pending request, in button order.
    choices: Vec<AppAction>,
    /// Pictures the row shows.
    pictures: usize,
    /// A Mermaid diagram uses the same asynchronous image cache as the pictures.
    diagram: bool,
    picture_start: usize,
    project_path: Option<String>,
    /// The row's pictures that the host sends on request.
    requested: Vec<PictureKey>,
}

impl DrawnRow {
    fn set_project_path(&mut self, path: Option<String>) {
        self.requested.extend(path.clone().map(PictureKey::Project));
        self.project_path = path;
    }
}

/// What the rows of one item draw, worked out again only when the item changes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
struct ItemView {
    joins_work: bool,
    /// The question accompanying each answer part. Empty entries are answer continuations.
    questions: Option<Rc<Vec<String>>>,
    stream: Option<Box<text::MarkdownStream>>,
    /// The parts of a message's text, or of an expanded step's output.
    parts: Rc<Vec<String>>,
    /// The files a user message names.
    files: Rc<str>,
    /// A cache key per picture the item carries, in order. `None` where its page left it out.
    pictures: Rc<Vec<Option<String>>>,
    /// Local Markdown links by the part immediately preceding their preview.
    links: Rc<Vec<(usize, String)>>,
    /// Inline pictures stored in the source at this part, by original image number.
    inline_pictures: Rc<Vec<(usize, usize)>>,
    /// Complete Mermaid fences by part. The part itself keeps its code fallback.
    diagrams: Rc<Vec<(usize, String)>>,
}

/// Bound each window's requests within the rasterizer's CPU cache capacity.
const WARM_BODY_LIMIT: usize = 352;
const WARM_CODE_LIMIT: usize = 32;
const WARM_BUDGET: Duration = Duration::from_millis(2);
/// Give body text the first share of the preparation time.
const WARM_BODY_BUDGET: Duration = Duration::from_millis(1);
/// An entire batch shares one layout, then the rasterizer accepts each glyph separately.
const WARM_BATCH: usize = 24;
/// Characters looked at between two looks at the clock.
const WARM_CHECK: usize = 64;
/// Lines around the viewport looked at, nearest first.
const WARM_LINES: usize = 48;
/// Code uses a smaller window.
const WARM_CODE_LINES: usize = 32;
/// Retry a full rasterization queue after it has had time to drain.
const WARM_RETRY_SECONDS: f64 = 0.025;

/// What a warming scan belongs to: the conversation shown (counted up at each change), the
/// timeline revision, the expansion state, the line count and the visible range.
#[derive(Clone, PartialEq, Eq)]
struct WarmPlace {
    thread: u64,
    revision: Option<u64>,
    expanded: usize,
    count: usize,
    visible: Range<usize>,
}

#[derive(Default)]
struct WarmedGlyphs {
    chars: HashSet<char>,
    style: Option<TextStyle>,
}

impl WarmedGlyphs {
    fn update_style(&mut self, style: &TextStyle) -> bool {
        if self.style.as_ref().is_some_and(|previous| {
            previous.font_family == style.font_family
                && previous.font_size == style.font_size
                && previous.line_spacing == style.line_spacing
        }) {
            return false;
        }
        self.style = Some(style.clone());
        true
    }
}

#[derive(Default)]
struct BodyWarming {
    glyphs: WarmedGlyphs,
    scanned: usize,
    offset: usize,
    batch: String,
    layout: Option<Rc<LaidoutText>>,
    submitted: usize,
}

impl BodyWarming {
    fn rewind(&mut self) {
        self.glyphs.chars.clear();
        self.scanned = 0;
        self.offset = 0;
        self.batch.clear();
        self.layout = None;
        self.submitted = 0;
    }

    fn submit(&mut self, cx: &mut Cx2d, draw: &DrawText, deadline: Instant) -> WarmProgress {
        if self.batch.is_empty() {
            return WarmProgress::Done;
        }
        if Instant::now() >= deadline {
            return WarmProgress::More;
        }
        let layout = self.layout.get_or_insert_with(|| {
            draw.layout(cx, 0.0, 0.0, None, false, Align::default(), &self.batch)
        });
        for glyph in layout.rows.iter().flat_map(|row| &row.glyphs).skip(self.submitted) {
            if Instant::now() >= deadline {
                return WarmProgress::More;
            }
            if !glyph.prewarm() {
                return WarmProgress::QueueFull;
            }
            self.submitted += 1;
        }
        self.glyphs.chars.extend(self.batch.chars());
        self.batch.clear();
        self.layout = None;
        self.submitted = 0;
        WarmProgress::Done
    }
}

#[derive(Default)]
struct CodeWarming {
    glyphs: WarmedGlyphs,
    scanned: usize,
    pending: VecDeque<char>,
}

impl CodeWarming {
    fn queue(&mut self, markdown: &str) {
        // Code changes often introduce a new digit before they use new punctuation
        // or identifiers. The monospace style shares its CJK fallback with the body.
        visit_code_text(markdown, |code| {
            for ch in code.chars().filter(char::is_ascii_graphic) {
                if self.glyphs.chars.contains(&ch) || self.pending.contains(&ch) {
                    continue;
                }
                if ch.is_ascii_digit() {
                    self.pending.push_front(ch);
                } else {
                    self.pending.push_back(ch);
                }
            }
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum WarmProgress {
    Done,
    More,
    QueueFull,
}

/// Queuing glyphs for background rasterization while the list is still.
#[derive(Default)]
struct Warming {
    body: BodyWarming,
    code: CodeWarming,
    /// Atlas generation used to skip glyphs already drawn there.
    resets: u64,
    dpi: f32,
    /// What the progress below belongs to.
    place: Option<WarmPlace>,
    /// Nothing is left to warm for `place`.
    done: bool,
    /// The next frame, asked for to go on.
    frame: NextFrame,
    retry: Timer,
}

impl Warming {
    fn rewind(&mut self) {
        // The worker's cache can evict results. Ask it again from a new window.
        self.body.rewind();
        self.code.glyphs.chars.clear();
        self.code.scanned = 0;
        self.code.pending.clear();
        self.done = false;
    }

    fn prepare(&mut self, cx: &Cx2d, place: WarmPlace, body: &DrawText, code: &DrawText) {
        let resets = cx.fonts.borrow().rasterizer().borrow().grayscale_atlas().resets();
        let dpi = cx.current_dpi_factor() as f32;
        let body_changed = self.body.glyphs.update_style(&body.text_style);
        let code_changed = self.code.glyphs.update_style(&code.text_style);
        if self.place.as_ref() != Some(&place)
            || resets != self.resets
            || dpi != self.dpi
            || body_changed
            || code_changed
        {
            self.place = Some(place);
            self.resets = resets;
            self.dpi = dpi;
            self.rewind();
        }
    }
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
        let stream = view.stream.as_mut()?;
        if !render::can_append_reply(text, len) {
            return None;
        }
        let parts = Rc::make_mut(&mut view.parts);
        let old = parts.len().max(1);
        let changed = stream.append(parts, text, len);
        let count = parts.len().max(1);
        let start = render::row_start(&self.lines, index);
        if count != old {
            let shared = count.min(old);
            if let Line::Part { last, .. } = &mut self.lines[start + shared - 1] {
                *last = count == shared;
            }
            self.lines.splice(
                start + shared..start + old,
                (shared..count).map(|part| Line::Part { index, part, last: part + 1 == count }),
            );
            self.anchors.splice(
                start + shared..start + old,
                (shared..count).map(|part| Some(Anchor { item_id: item.id.clone(), part, work: false })),
            );
            if matches!(self.lines.last(), Some(Line::Working)) {
                let last = self.lines.len() - 1;
                self.anchors[last] = render::anchor(&self.lines, timeline.items(), last);
            }
        }
        self.revision = Some(timeline.revision());
        let changed = changed.min(old.min(count) - 1);
        // A list row's bottom padding also depends on the start of the next part.
        let joins_list = changed > 0
            && parts[changed - 1].lines().last().is_some_and(|line| line.starts_with("- "));
        Some(start + changed - usize::from(joins_list))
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
        let busy = render::needs_working_row(items, working);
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
    use link::arco_palette::*;
    use link::widgets::*;
    use link::moly_kit_theme::*;
    use link::shaders::*;

    use crate::style::*;
    use crate::kit::chat_line::*;
    use crate::kit::message_markdown::MessageCodeFont;

    pub Messages = {{Messages}} {
        width: Fill, height: Fill
        flow: Overlay,

        user_measure: { text_style: <UserBubbleFont> {} }
        code_measure: { text_style: <MessageCodeFont> {} }
        icon_thought: dep("crate://self/resources/icons/spark.svg"),
        icon_command: dep("crate://self/resources/icons/terminal.svg"),
        icon_file: dep("crate://self/resources/icons/file.svg"),
        icon_edit: dep("crate://self/resources/icons/edit.svg"),
        icon_tool: dep("crate://self/resources/icons/tool.svg"),
        icon_closed: dep("crate://self/resources/icons/next.svg"),
        icon_open: dep("crate://self/resources/icons/down.svg"),
        icon_done: dep("crate://self/resources/icons/done.svg"),
        icon_stopped: dep("crate://self/resources/icons/stop_round.svg"),
        diagram_font: dep("crate://makepad_fonts_chinese_regular/resources/LXGWWenKaiRegular.ttf"),
        diagram_font_tail: dep("crate://makepad_fonts_chinese_regular_2/resources/LXGWWenKaiRegular.ttf.2"),
        diagram_latin: dep("crate://self/resources/fonts/RobotoChat-Regular.ttf"),

        list = <PortalList> {
            width: Fill, height: Fill
            auto_tail: false,
            // A row scrolled out lends its widget to the next row of the same kind, which
            // fills every part of it again. Building a fresh widget tree for each row that
            // scrolls in cost more than drawing it.
            reuse_items: true,
            // Keep native hit testing and dragging. Messages integrates release
            // velocity in seconds instead of PortalList's fixed distance per frame.
            flick_scroll_scaling: 0.0,
            max_pull_down: 0.0,
            Tail = <View> { width: Fill, height: 4 }
            capture_overload: true
            scroll_bar: {
                bar_size: 0.0,
            }
            OlderLine = <OlderLine> {}
            UserLine = <UserLine> {}
            UserPart = <UserPart> {}
            AnsweredLine = <AnsweredLine> {}
            AgentLine = <AgentLine> {}
            WorkLine = <WorkLine> {}
            StepLine = <StepLine> {}
            StepPart = <StepPart> {}
            PlanLine = <PlanLine> {}
            RequestLine = <RequestLine> {}
            RequestPart = <NoticeLine> {}
            NoticeLine = <NoticeLine> {}
            TurnLine = <TurnLine> {}
            WorkingLine = <WorkingLine> {}
            Empty = <View> { height: 0 }
        }
        <View> {
            width: Fill, height: Fill
            align: {x: 1.0, y: 1.0},
            padding: {right: 12, bottom: 8}
            jump_to_bottom = <GlassButton> {
                icon_walk: { width: 19, height: 19 }
                draw_icon: { svg_file: dep("crate://self/resources/icons/down.svg") }
            }
        }
    }
}

/// The open conversation as a virtual list: only visible lines are laid out.
#[derive(Live, Widget)]
pub struct Messages {
    #[deref]
    deref: View,

    #[live]
    user_measure: DrawText,
    #[live]
    code_measure: DrawText,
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
    motion: Motion,
    #[rust]
    coast_frame: NextFrame,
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

    /// Glyphs submitted to the rasterizer while the list is still.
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
    #[rust]
    loaded_head: Option<u64>,

    /// Thumbnails of the open thread's pictures.
    #[rust]
    thumbs: ImageCache,
    #[live]
    diagram_font: LiveDependency,
    #[live]
    diagram_font_tail: LiveDependency,
    #[live]
    diagram_latin: LiveDependency,
    #[rust]
    diagram_fonts: Option<Arc<diagrams::Fonts>>,
    #[rust]
    thumbs_changed: bool,
}

const PICTURE_SLOTS: [&[LiveId]; 4] = [ids!(img0), ids!(img1), ids!(img2), ids!(img3)];

impl LiveHook for Messages {
    fn after_apply(&mut self, _: &mut Cx, apply: &mut Apply, _: usize, _: &[LiveNode]) {
        if matches!(apply.from, ApplyFrom::UpdateFromDoc { .. }) {
            // Refresh dynamic row colours but retain the anchor, sizes and pictures.
            self.drawn.clear();
        }
    }
}

impl Widget for Messages {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        use makepad_platform::event::TouchState;
        // Sample only offsets actually applied by PortalList. A drag captured by
        // a sheet or a horizontal code viewer must not start a transcript fling.
        let pointer = match event {
            Event::TouchUpdate(e) if e.touches.len() == 1 => {
                let t = &e.touches[0];
                Some((t.state, t.time, t.abs))
            }
            Event::MouseDown(e) => Some((TouchState::Start, e.time, e.abs)),
            Event::MouseMove(e) if self.motion.active() => Some((TouchState::Move, e.time, e.abs)),
            Event::MouseUp(e) => Some((TouchState::Stop, e.time, e.abs)),
            Event::Scroll(_)
            | Event::TouchUpdate(_)
            | Event::Pause
            | Event::WindowGeomChange(_) => {
                self.stop_motion();
                None
            }
            _ => None,
        };
        if let Some((TouchState::Start, time, abs)) = pointer {
            // Brake before giving the event to the list or any of its row controls.
            self.stop_motion();
            let list = self.portal_list(ids!(list));
            if list.area().rect(cx).contains(abs) {
                self.motion.begin(time);
            }
        }
        let moving = matches!(pointer, Some((TouchState::Move, ..))) && self.motion.active();
        let before = moving.then(|| {
            let list = self.portal_list(ids!(list));
            (list.scroll_position(), list)
        });
        self.deref.handle_event(cx, event, scope);
        if let Some((state, time, _)) = pointer {
            match state {
                TouchState::Move => {
                    if let Some((offset, list)) = before {
                        self.motion.moved(time, list.scroll_position() - offset);
                    }
                }
                TouchState::Stop if self.motion.active() => {
                    if self.motion.release(time, Instant::now()) {
                        self.coast_frame = cx.new_next_frame();
                    } else {
                        self.sync_jump = cx.new_next_frame();
                    }
                }
                _ => {}
            }
        }
        if self.coast_frame.is_event(event).is_some() {
            self.coast_frame = NextFrame::default();
            let list = self.portal_list(ids!(list));
            let first = list.first_id();
            let offset = list.scroll_position();
            let current_head = scope
                .data
                .get::<AppState>()
                .and_then(AppState::session)
                .and_then(|session| session.thread.as_ref())
                .and_then(|thread| thread.timeline.as_ref())
                .and_then(|timeline| timeline.items().front())
                .map(|item| item.ordinal);
            // A network event can prepend history just before a queued coast tick.
            // Let the draw remap the old anchor before any more scroll is applied.
            if loaded_older_items(self.loaded_head, current_head)
                || self.motion.blocked_at_edge(first == 0 && offset >= -0.5, self.at_end)
            {
                self.stop_motion();
            } else if let Some(dy) = self.motion.step(Instant::now()) {
                list.set_first_id_and_scroll(first, offset + dy);
                if self.motion.coasting() {
                    self.coast_frame = cx.new_next_frame();
                }
            }
            list.area().redraw(cx);
        }
        let warm_frame = self.warming.frame.is_event(event).is_some();
        if warm_frame {
            self.warming.frame = NextFrame::default();
        }
        let warm_retry = self.warming.retry.is_event(event).is_some();
        if warm_retry {
            self.warming.retry = Timer::default();
        }
        if self.sync_jump.is_event(event).is_some()
            || ((warm_frame || warm_retry) && !self.motion.active() && self.drawn_for.is_some())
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
        if let Some(state) = scope.data.get::<AppState>()
            && let Some(active) = &state.active
            && let Some(thread) = &active.session.thread
        {
            let in_view = in_view(&self.drawn);
            if active.session.wants_pictures(&in_view) {
                cx.widget_action(
                    self.widget_uid(),
                    &scope.path,
                    AppAction::LoadPictures {
                        host: active.record.id.clone(),
                        thread: thread.id.clone(),
                        cwd: thread.summary.as_ref().and_then(|s| s.cwd.clone()),
                        in_view,
                    },
                );
            }
        }
        // PortalList only finalizes alignment after the last visible row.
        if self.drawn_for.is_some() {
            self.last_position = Some((list.first_id(), list.scroll_position()));
            let end = self.rows.lines.len();
            let at_end = end == 0 || tail_visible(
                list.position_of_item(cx, end),
                list.area().rect(cx).size.y,
            );
            if self.motion.blocked_at_edge(
                list.first_id() == 0 && list.scroll_position() >= -0.5,
                at_end,
            ) {
                self.stop_motion();
                self.sync_jump = cx.new_next_frame();
            }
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
    fn stop_motion(&mut self) {
        self.motion = Default::default();
        self.coast_frame = Default::default();
    }

    fn reset_warming(&mut self, cx: &mut Cx2d) {
        cx.fonts.borrow().rasterizer().borrow_mut().cancel_prewarm();
        if !self.warming.retry.is_empty() {
            cx.stop_timer(self.warming.retry);
        }
        self.warming = Warming::default();
    }

    /// Shows the newest line and follows new output, for example after the user sends.
    pub fn follow_end(&mut self) {
        self.stop_motion();
        self.jump_item = None;
        self.follow = true;
    }

    /// Resolve against the current projection on the next draw, after any prepend.
    pub fn jump_to_item(&mut self, cx: &mut Cx, item_id: &str) {
        self.stop_motion();
        self.follow = false;
        self.jump_item = Some(item_id.to_owned());
        self.redraw(cx);
    }

    fn draw_list(&mut self, cx: &mut Cx2d, list_ref: PortalListRef, state: &AppState) {
        let Some((active, thread, timeline)) = state.active.as_ref().and_then(|active| {
            let thread = active.session.thread.as_ref()?;
            Some((active, thread, thread.timeline.as_ref()?))
        }) else {
            self.stop_motion();
            if self.drawn_for.take().is_some() {
                self.reset_warming(cx);
            }
            self.drawn.clear();
            self.loaded_head = None;
            return;
        };
        let same_thread = self
            .drawn_for
            .as_ref()
            .is_some_and(|(host, id)| *host == active.record.id && *id == thread.id);
        if !same_thread {
            self.stop_motion();
            if self.drawn_for.is_some() {
                self.reset_warming(cx);
            }
            self.drawn_for = Some((active.record.id.clone(), thread.id.clone()));
            self.shown_serial += 1;
            self.rows = Rows::default();
            self.thumbs.clear();
        }
        let items = timeline.items();
        let loaded_head = items.front().map(|item| item.ordinal);
        if same_thread && loaded_older_items(self.loaded_head, loaded_head) && self.motion.coasting() {
            // Older history can arrive during a fling. Resolve the existing anchor
            // against the new rows without carrying the old release velocity past it.
            self.stop_motion();
        }
        self.loaded_head = loaded_head;
        if state.confirm.is_some() || state.viewer.is_some() {
            self.stop_motion();
        }
        let first = list_ref.first_id();
        let scroll = list_ref.scroll_position();
        let working = state.is_ready()
            && !thread.loading
            && thread.error.is_none()
            && thread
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
        let jump_requested = self.jump_item.is_some();
        // A decoded image or the keyboard can change row height even
        // when no timeline event arrived. Keep the end pinned until the user moves.
        let pinned = self.at_end && !self.motion.active()
            && self.last_position == Some((first, scroll));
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
                && ((previous.pictures == 0 && !previous.diagram) || !self.thumbs_changed)
                && (previous.requested.is_empty() || (same_session_state && !self.thumbs_changed))
                && let Some((template, widget)) = list.get_item(index)
                && previous.widget == Some(widget.widget_uid())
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
                        let row = list.item(cx, index, live_id!(WorkingLine));
                        let status = if thread.interrupting() {
                            tr!("正在停止…", "Stopping…")
                        } else {
                            tr!("正在处理…", "Working…")
                        };
                        crate::style::set_label(cx, &row.label(ids!(status)), status);
                        row.draw_all(cx, &mut Scope::empty());
                        continue;
                    }
                    Line::Item(at) => {
                        self.draw_item(cx, &mut list, index, &items[at], &active.session, 0)
                    }
                    Line::Part {
                        index: at, part, ..
                    } => self.draw_item(cx, &mut list, index, &items[at], &active.session, part),
                    Line::Work { first, .. } => {
                        let row = list.item(cx, index, live_id!(WorkLine));
                        let key = render::work_key(&items[first]);
                        let open = state.expanded.contains(&key);
                        let summary = &self.rows.summaries[&first];
                        row.label(ids!(summary))
                            .set_text(cx, &text::flat(&summary.text));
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
                    } => {
                        self.draw_step_part(cx, &mut list, index, &items[at], state, part, grouped)
                    }
                };
                drawn.visible = true;
                drawn.widget = Some(row.widget_uid());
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
        if working || self.motion.active() {
            return;
        }
        let warming = &mut self.warming;
        let still = same_thread
            && !jump
            && !jump_requested
            && !resized
            && dirty == usize::MAX
            && self.last_position == Some((first, scroll));
        if !still {
            // Reevaluate the window once movement or a layout change has settled,
            // even if the previous window submitted all its work.
            warming.place = None;
            if warming.frame == NextFrame::default() && warming.retry.is_empty() {
                warming.frame = cx.new_next_frame();
            }
            return;
        }
        let visible = self.drawn.keys().fold(first..first, |visible, &index| {
            visible.start.min(index)..visible.end.max(index + 1)
        });
        let place = WarmPlace {
            thread: self.shown_serial,
            revision: self.rows.revision,
            expanded: Rc::as_ptr(&self.rows.expanded) as usize,
            count,
            visible: visible.clone(),
        };
        warming.prepare(cx, place, &self.user_measure, &self.code_measure);
        if warming.done || !warming.retry.is_empty() {
            return;
        }
        match warm_glyphs(
            cx, &self.user_measure, &self.code_measure, warming, &self.rows, items, visible,
        ) {
            WarmProgress::Done => warming.done = true,
            WarmProgress::More if warming.frame == NextFrame::default() => {
                warming.frame = cx.new_next_frame();
            }
            WarmProgress::More => {}
            WarmProgress::QueueFull => {
                warming.retry = cx.start_timeout(WARM_RETRY_SECONDS);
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
            ItemKind::UserMessage { from, .. } if self.rows.views[&item.id].questions.is_some() => {
                let view = &self.rows.views[&item.id];
                let row = list.item(cx, index, live_id!(AnsweredLine));
                row.view(ids!(heading)).set_visible(cx, part == 0);
                let title = if matches!(from, Some(MessageSource::Parent { .. })) {
                    tr!("父会话 · 已回答", "Parent session · Answered")
                } else {
                    tr!("已回答", "Answered")
                };
                crate::style::set_label(cx, &row.label(ids!(title)), title);
                let question = &view.questions.as_ref().unwrap()[part];
                let text = &view.parts[part];
                row.view(ids!(question_box)).set_visible(cx, !question.is_empty());
                row.view(ids!(answer_box)).set_visible(cx, !text.is_empty());
                crate::style::set_label(cx, &row.label(ids!(question)), question);
                crate::style::set_label(cx, &row.label(ids!(answer)), text);
                row
            }
            ItemKind::UserMessage { .. } => {
                let view = self.view_of(item);
                let template = if part == 0 {
                    live_id!(UserLine)
                } else {
                    live_id!(UserPart)
                };
                let row = list.item(cx, index, template);
                let count = view.parts.len();
                fill_user_part(
                    &self.user_measure,
                    cx,
                    &row,
                    view.parts.get(part).map_or("", String::as_str),
                    part,
                    count,
                );
                let files = part + 1 >= count && !view.files.is_empty();
                row.view(ids!(files_box)).set_visible(cx, files);
                row.label(ids!(files)).set_text(cx, &view.files);
                if part == 0 {
                    self.fill_pictures(cx, &row, session, item, &view.pictures, 4, &mut drawn);
                }
                row
            }
            ItemKind::AgentMessage { streaming, .. } => {
                let view = &self.rows.views[&item.id];
                let row = list.item(cx, index, live_id!(AgentLine));
                let body = view.parts.get(part).map_or("", String::as_str);
                let diagram = (!streaming).then(|| {
                    view.diagrams.iter().find(|(row, _)| *row == part).map(|(_, source)| source.as_str())
                }).flatten();
                drawn.diagram = diagram.is_some();
                if diagram.is_some() && self.diagram_fonts.is_none() {
                    self.diagram_fonts = load_diagram_fonts(
                        cx, &self.diagram_font, &self.diagram_font_tail, &self.diagram_latin,
                    );
                }
                let show_diagram = fill_diagram(
                    cx, &row, diagram.zip(self.diagram_fonts.as_ref()),
                    self.measured_width - 36.0, &mut self.thumbs,
                );
                row.view(ids!(markdown_box)).set_visible(cx, !show_diagram && !body.trim().is_empty());
                row.widget(ids!(markdown)).set_text(cx, if show_diagram { "" } else { body });
                let last = part + 1 >= view.parts.len();
                // A virtual row boundary within one list must not add a paragraph gap.
                let (mut top, mut bottom) = reply_padding(&view.parts, part);
                if !streaming {
                    if view.diagrams.iter().any(|(at, _)| *at == part || at + 1 == part) {
                        top = 4.0;
                    }
                    if view.diagrams.iter().any(|(at, _)| *at == part || *at == part + 1) {
                        bottom = 4.0;
                    }
                }
                row.apply_over(cx, live! { padding: { top: (top), bottom: (bottom) } });
                set_writing(cx, &row, last && *streaming);
                let href = view
                    .links
                    .iter()
                    .find(|(at, _)| *at == part)
                    .map(|(_, href)| href.as_str());
                let path = fill_project_picture(
                    cx,
                    &row,
                    session,
                    href.map(|href| move |cwd: &str| media::image_path(cwd, href)),
                    self.measured_width - 36.0,
                    &mut self.thumbs,
                );
                drawn.set_project_path(path);
                if let Some(&(_, picture)) = view.inline_pictures.iter().find(|(at, _)| *at == part) {
                    drawn.picture_start = picture;
                    let keys = view.pictures.clone();
                    let keys = keys.get(picture..picture + 1).unwrap_or_default();
                    self.fill_pictures(cx, &row, session, item, keys, 4, &mut drawn);
                } else {
                    hide_pictures(cx, &row, 4);
                }
                row
            }
            ItemKind::Plan { entries } => {
                let row = list.item(cx, index, live_id!(PlanLine));
                let parts = &self.rows.views[&item.id].parts;
                let (first, last) = (part == 0, part + 1 == parts.len());
                row.label(ids!(title)).set_text(cx, tr!("计划", "Plan"));
                row.label(ids!(progress))
                    .set_text(cx, &render::plan_progress(entries));
                row.view(ids!(head)).set_visible(cx, first);
                row.view(ids!(foot)).set_visible(cx, last);
                let (status, text) = render::plan_part(&parts[part]);
                // Text a long step goes on with has no mark of its own, only its room.
                let (symbol, color) = match status {
                    Some(PlanStatus::Completed) => (live_id!(done), rgb(crate::style::GREEN)),
                    Some(PlanStatus::InProgress) => (live_id!(running), rgb(crate::style::BLUE)),
                    Some(PlanStatus::Pending) => (live_id!(pending), rgb(crate::style::DISABLED)),
                    None => (live_id!(pending), vec4(0., 0., 0., 0.)),
                };
                crate::style::set_symbol(cx, &row.widget(ids!(mark)), symbol, color);
                let label = row.label(ids!(text));
                label.set_text(cx, text);
                let ink = rgb(if status == Some(PlanStatus::Completed) {
                    crate::style::MUTED
                } else {
                    crate::style::LABEL
                });
                label.apply_over(cx, live! { draw_text: { color: (ink) } });
                crate::style::place_in_group(cx, &row, first, last);
                let (above, below) = (if first { 8.0 } else { 0.0 }, if last { 8.0 } else { 0.0 });
                row.apply_over(cx, live! { margin: { top: (above), bottom: (below) } });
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
            ItemKind::Notice { level, text, .. } => {
                let row = list.item(cx, index, live_id!(NoticeLine));
                let (fill, ink) = match level {
                    NoticeLevel::Info if text == "Codex hook preToolUse: blocked" => (
                        rgb(crate::style::ORANGE_SOFT),
                        rgb(crate::style::ORANGE_INK),
                    ),
                    NoticeLevel::Info => (vec4(0., 0., 0., 0.), rgb(crate::style::MUTED)),
                    NoticeLevel::Warning => (
                        rgb(crate::style::ORANGE_SOFT),
                        rgb(crate::style::ORANGE_INK),
                    ),
                    NoticeLevel::Error => (rgb(crate::style::RED_SOFT), rgb(crate::style::RED_INK)),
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
                    StopReason::EndTurn => (self.icon_done.clone(), rgb(crate::style::GREEN)),
                    StopReason::Cancelled => (self.icon_stopped.clone(), rgb(crate::style::GRAY)),
                    _ => (self.icon_stopped.clone(), rgb(crate::style::RED)),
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
        let indent = if grouped { 32.0 } else { 14.0 };
        row.label(ids!(title)).set_text(cx, &text::flat(&title));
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
            let single = self.view_of(item).parts.len() <= 1;
            self.fill_step_body(cx, &row, state, item, 0, single, &mut drawn);
        } else {
            hide_pictures(cx, &row, 2);
        }
        let image_call = match &item.kind {
            ItemKind::ToolCall(call)
                if open
                    && call.status == ToolStatus::Completed
                    && media::has_tool_image_reference(call) =>
            {
                Some(call)
            }
            _ => None,
        };
        if let Some(session) = state.session() {
            let path = fill_project_picture(
                cx,
                &row,
                session,
                image_call.map(|call| move |cwd: &str| media::tool_image_path(cwd, call)),
                width - indent - 26.0 - 18.0,
                &mut self.thumbs,
            );
            drawn.set_project_path(path);
        }
        (row, drawn)
    }

    /// A later part of an expanded step's output.
    #[allow(clippy::too_many_arguments)]
    fn draw_step_part(
        &mut self,
        cx: &mut Cx2d,
        list: &mut PortalList,
        index: usize,
        item: &Item,
        state: &AppState,
        part: usize,
        grouped: bool,
    ) -> (WidgetRef, DrawnRow) {
        let row = list.item(cx, index, live_id!(StepPart));
        let indent = if grouped { 58.0 } else { 40.0 };
        row.apply_over(cx, live! { padding: { left: (indent) } });
        let last = part + 1 >= self.view_of(item).parts.len();
        let mut drawn = DrawnRow {
            item_id: item.id.clone(),
            ..Default::default()
        };
        self.fill_step_body(cx, &row, state, item, part, last, &mut drawn);
        (row, drawn)
    }

    /// One part of a step's output: reasoning as muted Markdown, a tool's output as code, and
    /// under the last part the tool's pictures.
    #[allow(clippy::too_many_arguments)]
    fn fill_step_body(
        &mut self,
        cx: &mut Cx2d,
        row: &WidgetRef,
        state: &AppState,
        item: &Item,
        part: usize,
        last: bool,
        drawn: &mut DrawnRow,
    ) {
        let view = self.view_of(item);
        let text = view.parts.get(part).map_or("", String::as_str);
        let reasoning = matches!(item.kind, ItemKind::Reasoning { .. });
        row.view(ids!(code)).set_visible(cx, !reasoning && !text.is_empty());
        row.view(ids!(thought)).set_visible(cx, reasoning);
        if reasoning {
            row.widget(ids!(thought.text)).set_text(cx, text);
        } else {
            row.label(ids!(code.text)).set_text(cx, text);
        }
        match state.session() {
            Some(session) if last && !reasoning => {
                self.fill_pictures(cx, row, session, item, &view.pictures, 2, drawn);
            }
            _ => hide_pictures(cx, row, 2),
        }
    }

    /// Shows the item's pictures from `drawn.picture_start` in the row's slots, decoding them in
    /// the background, and notes them in `drawn`. With more pictures than slots, the last slot
    /// says how many more there are; they are paged through full screen.
    #[allow(clippy::too_many_arguments)]
    fn fill_pictures(
        &mut self,
        cx: &mut Cx2d,
        row: &WidgetRef,
        session: &Session,
        item: &Item,
        keys: &[Option<String>],
        slots: usize,
        drawn: &mut DrawnRow,
    ) {
        let shown = keys.len().min(slots);
        let side = if shown > 1 {
            PICTURE_SIDE_MANY
        } else {
            PICTURE_SIDE
        };
        let mut visible = 0;
        let mut blank: Option<Blank> = None;
        for (position, slot) in PICTURE_SLOTS.iter().take(slots).enumerate() {
            let view = row.view(slot);
            let index = drawn.picture_start + position;
            let picture = keys.get(position).map(|key| match key {
                Some(key) => {
                    let data = || media::item_images(item).get(index).map(|image| image.data);
                    thumbnail(&mut self.thumbs, key, data)
                }
                None => {
                    let key = PictureKey::Item {
                        item_id: item.id.clone(),
                        index,
                    };
                    let picture = requested_picture(session, &key, &mut self.thumbs);
                    drawn.requested.push(key);
                    picture
                }
            });
            let decoded = match picture {
                Some(Ok(decoded)) => Some(decoded),
                Some(Err(this)) => {
                    // One that still loads says more than one that failed.
                    blank = blank
                        .filter(|first| first.waiting || !this.waiting)
                        .or(Some(this));
                    None
                }
                None => None,
            };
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
        let status = row.view(ids!(picture_status));
        let blank = blank.filter(|_| visible == 0);
        status.set_visible(cx, blank.is_some());
        if let Some(blank) = blank {
            crate::style::set_label(cx, &status.label(ids!(picture_label)), blank.text);
        }
        drawn.pictures = shown;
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
            Tone::Muted => rgb(crate::style::MUTED),
            tone => tone_color(tone),
        };
        row.widget(ids!(badge.icon))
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
        let (buttons, paired) = if pending {
            beside(request_buttons(request))
        } else {
            (Vec::new(), false)
        };
        let pair = row.view(ids!(pair));
        pair.set_visible(cx, !buttons.is_empty());
        if paired {
            pair.apply_over(cx, live! { flow: Right });
        } else {
            pair.apply_over(cx, live! { flow: Down });
        }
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
                    // The first allowing choice is the main action; declining choices are red.
                    let (base, text) = match (*reject, first_allow) {
                        (true, _) => (rgb(crate::style::SURFACE), rgb(crate::style::RED)),
                        (false, true) => (
                            rgb(crate::style::BLUE),
                            crate::style::fixed_color(0xFFFFFF, 1.0),
                        ),
                        (false, false) => (rgb(crate::style::SURFACE), rgb(crate::style::LABEL)),
                    };
                    if !*reject {
                        first_allow = false;
                    }
                    let enabled = if frozen { 0.0 } else { 1.0 };
                    button.apply_over(
                        cx,
                        live! {
                            draw_bg: { base: (base), enabled: (enabled) }
                            draw_text: { color: (text), color_hover: (text), color_down: (text), color_focus: (text) }
                        },
                    );
                    button.set_enabled(cx, !frozen);
                }
                None => button.set_visible(cx, false),
            }
        }
        let questions = matches!(request.body, RequestBody::Questions { .. });
        row.view(ids!(ask)).set_visible(cx, pending && questions);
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
            (rgb(crate::style::ORANGE), rgb(crate::style::ORANGE_INK))
        } else {
            (rgb(crate::style::GRAY), rgb(crate::style::MUTED))
        };
        row.widget(ids!(badge))
            .apply_over(cx, live! { draw_icon: { color: (badge) } });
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
            ChatLineAction::Link(href) => {
                Some(AppAction::Work(crate::workbench::WorkAction::Link(href)))
            }
            ChatLineAction::Menu => Some(crate::screens::chat_actions::item_menu(&item.id)),
            ChatLineAction::Toggle => drawn.toggle.clone().map(AppAction::ToggleItem),
            ChatLineAction::Option(position) => drawn.choices.get(position).cloned(),
            ChatLineAction::ProjectPicture => {
                let path = drawn.project_path.as_ref()?;
                let ready = thread.picture(&PictureKey::Project(path.clone()));
                matches!(ready, Some(ChatPicture::Ready { .. }))
                    .then(|| AppAction::ViewImage(ImageKey::Project(path.clone())))
            }
            ChatLineAction::Image(position) if position < drawn.pictures => {
                Some(AppAction::ViewImage(ImageKey::Item {
                    item_id: item.id.clone(),
                    index: drawn.picture_start + position,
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

/// Match the row and bubble insets in UserLine and UserPart.
/// A Fit label has no line-breaking constraint. Only use it when it fits unwrapped.
fn fits_user_row(row_width: f64, text_width: f64) -> bool {
    text_width.ceil() + 54.0 + 18.0 + 2.0 * 13.0 <= row_width
}

/// Visit rows just outside the drawn range, starting with the older row above it.
fn warm_order(visible: Range<usize>, count: usize) -> impl Iterator<Item = usize> {
    let top = visible.start.min(count);
    let end = visible.end.clamp(top, count);
    (0..count).flat_map(move |distance| {
        let above = top.checked_sub(distance + 1);
        let below = (end..count).nth(distance);
        above.into_iter().chain(below)
    })
}

#[cfg(test)]
fn reply_part(line: Line, items: &VecDeque<Item>) -> Option<(&Item, usize)> {
    let (index, part) = match line {
        Line::Item(index) => (index, 0),
        Line::Part { index, part, .. } => (index, part),
        _ => return None,
    };
    let item = &items[index];
    matches!(item.kind, ItemKind::AgentMessage { .. }).then_some((item, part))
}

/// The text a line draws, for rasterizing its glyphs ahead.
fn line_text<'a>(
    rows: &'a Rows,
    items: &'a VecDeque<Item>,
    line: &Line,
) -> Option<(&'a ItemKind, &'a str)> {
    let (index, part) = match *line {
        Line::Item(index) | Line::Step { index, .. } => (index, 0),
        Line::Part { index, part, .. } | Line::StepPart { index, part, .. } => (index, part),
        Line::Older | Line::Work { .. } | Line::Working => return None,
    };
    let item = items.get(index)?;
    let view = rows.views.get(&item.id)?;
    Some((&item.kind, view.parts.get(part)?.as_str()))
}

/// Warm nearby CJK and digits. A numbered reply otherwise introduces a cold
/// glyph as each new number scrolls in. Leave emoji to the color atlas on demand.
fn warmable(ch: char) -> bool {
    matches!(ch, '0'..='9' | '\u{2E80}'..='\u{9FFF}' | '\u{F900}'..='\u{FAFF}' | '\u{FF00}'..='\u{FFEF}')
}

fn warm_code_glyphs<'a>(
    cx: &mut Cx2d,
    draw: &DrawText,
    code: &mut CodeWarming,
    lines: impl Iterator<Item = Option<&'a str>>,
    deadline: Instant,
) -> WarmProgress {
    let mut lines = lines.skip(code.scanned);
    while code.glyphs.chars.len() < WARM_CODE_LIMIT {
        if Instant::now() >= deadline {
            return WarmProgress::More;
        }
        // Search nearby blocks for digits first. Once that scan completes, take
        // the other characters in the order their blocks were encountered.
        if code.pending.front().is_none_or(|ch| !ch.is_ascii_digit())
            && let Some(text) = lines.next()
        {
            code.scanned += 1;
            if let Some(text) = text {
                code.queue(text);
            }
            continue;
        }
        let Some(&ch) = code.pending.front() else {
            break;
        };
        // CodeEditor lays out each character on its own.
        let mut utf8 = [0; 4];
        let text = ch.encode_utf8(&mut utf8);
        let layout = draw.layout(cx, 0.0, 0.0, None, false, Align::default(), text);
        for glyph in layout.rows.iter().flat_map(|row| &row.glyphs) {
            if Instant::now() >= deadline {
                return WarmProgress::More;
            }
            if !glyph.prewarm() {
                return WarmProgress::QueueFull;
            }
        }
        code.pending.pop_front();
        code.glyphs.chars.insert(ch);
    }
    WarmProgress::Done
}

fn warm_body_glyphs<'a>(
    cx: &mut Cx2d,
    draw: &DrawText,
    body: &mut BodyWarming,
    lines: impl Iterator<Item = Option<&'a str>>,
    deadline: Instant,
) -> WarmProgress {
    let progress = body.submit(cx, draw, deadline);
    if progress != WarmProgress::Done || body.glyphs.chars.len() >= WARM_BODY_LIMIT {
        return progress;
    }
    let mut looked = 0;
    let mut batched = 0;
    for text in lines.skip(body.scanned) {
        let rest = text.unwrap_or("").get(body.offset..).unwrap_or("");
        for (at, ch) in rest.char_indices() {
            looked += 1;
            if looked % WARM_CHECK == 0 && Instant::now() >= deadline {
                body.offset += at;
                return WarmProgress::More;
            }
            if !warmable(ch) || body.glyphs.chars.contains(&ch) || body.batch.contains(ch) {
                continue;
            }
            body.batch.push(ch);
            batched += 1;
            if batched == WARM_BATCH || body.glyphs.chars.len() + batched >= WARM_BODY_LIMIT {
                let progress = body.submit(cx, draw, deadline);
                if progress != WarmProgress::Done {
                    body.offset += at + ch.len_utf8();
                    return progress;
                }
                if body.glyphs.chars.len() >= WARM_BODY_LIMIT {
                    return WarmProgress::Done;
                }
                batched = 0;
            }
        }
        body.scanned += 1;
        body.offset = 0;
    }
    body.submit(cx, draw, deadline)
}

/// Queue glyphs for the rows next to the viewport without drawing those rows.
fn warm_glyphs(
    cx: &mut Cx2d,
    body: &DrawText,
    code: &DrawText,
    warming: &mut Warming,
    rows: &Rows,
    items: &VecDeque<Item>,
    visible: Range<usize>,
) -> WarmProgress {
    let started = Instant::now();
    let body_lines = || {
        warm_order(visible.clone(), rows.lines.len())
            .take(WARM_LINES)
            .map(|index| line_text(rows, items, &rows.lines[index]).map(|(_, text)| text))
    };
    let body_progress = warm_body_glyphs(
        cx, body, &mut warming.body, body_lines(), started + WARM_BODY_BUDGET,
    );
    if body_progress == WarmProgress::QueueFull {
        return WarmProgress::QueueFull;
    }
    let code_lines = warm_order(visible.clone(), rows.lines.len())
        .take(WARM_CODE_LINES)
        .map(|index| match line_text(rows, items, &rows.lines[index]) {
            Some((ItemKind::AgentMessage { .. } | ItemKind::Reasoning { .. }, text)) => Some(text),
            _ => None,
        });
    let deadline = started + WARM_BUDGET;
    match warm_code_glyphs(cx, code, &mut warming.code, code_lines, deadline) {
        WarmProgress::Done if body_progress == WarmProgress::More => {
            warm_body_glyphs(cx, body, &mut warming.body, body_lines(), deadline)
        }
        progress => progress,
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
    let top = if first { 9.0 } else { line_gap(measure, cx) };
    let bottom = if last { 9.0 } else { 0.0 };
    let (joined_top, joined_bottom) = (f32::from(!first), f32::from(!last));
    let bubble = row.view(ids!(bubble));
    bubble.apply_over(
        cx,
        live! {
            padding: { top: (top), bottom: (bottom) }
            draw_bg: { joined_top: (joined_top), joined_bottom: (joined_bottom) }
        },
    );
    let (row_top, row_bottom) = (if first { 10.0 } else { 0.0 }, if last { 7.0 } else { 0.0 });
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

fn reply_padding(parts: &[String], part: usize) -> (f64, f64) {
    let joins = |at: usize| {
        at.checked_sub(1).and_then(|i| parts.get(i))
            .and_then(|s| s.lines().last()).is_some_and(|s| s.starts_with("- "))
            && parts.get(at).is_some_and(|s| s.starts_with("- "))
    };
    (if joins(part) { 0.0 } else { 9.0 }, if joins(part + 1) { 0.0 } else { 7.0 })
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
    row.view(ids!(picture_status)).set_visible(cx, false);
}

/// Lets go of a picture's texture: the image's own and the one its last draw handed to the
/// shader, which a hidden image never draws again to clear.
pub(crate) fn release_picture(cx: &mut Cx, image: &ImageRef) {
    image.set_texture(cx, None);
    if let Some(mut inner) = image.borrow_mut() {
        inner.draw_bg.draw_vars.empty_texture(0);
    }
}

fn load_diagram_fonts(
    cx: &Cx, head: &LiveDependency, tail: &LiveDependency, latin: &LiveDependency,
) -> Option<Arc<diagrams::Fonts>> {
    let head = cx.get_dependency(head.as_str()).ok()?;
    let tail = cx.get_dependency(tail.as_str()).ok()?;
    let latin = cx.get_dependency(latin.as_str()).ok()?;
    diagrams::Fonts::from_bytes([head.as_slice(), tail.as_slice()].concat(), latin.to_vec()).map(Arc::new)
}

fn fill_diagram(
    cx: &mut Cx2d,
    row: &WidgetRef,
    source: Option<(&str, &Arc<diagrams::Fonts>)>,
    room: f64,
    cache: &mut ImageCache,
) -> bool {
    let view = row.view(ids!(diagram));
    if source.is_none() && !view.visible() {
        return false;
    }
    let image = view.image(ids!(picture));
    let mut pending = false;
    let dpi = cx.current_dpi_factor().clamp(0.75, 4.0);
    let drawn = source.filter(|_| room >= 48.0).and_then(|(source, fonts)| {
        let width = ((room * dpi / 32.0).ceil() as usize * 32).min(2048);
        let dark = crate::style::is_dark();
        let density = (dpi * 100.0).round() as u32;
        let key = images::content_key(&format!("mermaid/{dark}/{width}/{density}"), source);
        let style = diagrams::Style { dark, width, dpi: density as f32 / 100.0 };
        let decoded = cache.get_diagram(&key, source, style, fonts.clone());
        pending = decoded.is_none() && cache.pending(&key);
        decoded
    });
    let visible = drawn.is_some() || pending;
    view.set_visible(cx, visible);
    view.view(ids!(waiting)).set_visible(cx, pending);
    if pending {
        crate::style::set_label(cx, &view.label(ids!(waiting.text)), tr!("正在绘图…", "Rendering diagram…"));
    }
    if let Some(decoded) = drawn {
        let width = (decoded.width as f64 / dpi).min(room);
        let height = width * decoded.height as f64 / decoded.width as f64;
        image.apply_over(cx, live! { width: (width), height: (height), visible: true });
        image.set_texture(cx, Some(decoded.texture));
    } else {
        image.apply_over(cx, live! { visible: false });
        release_picture(cx, &image);
    }
    visible
}

/// What a row says in place of a picture.
#[derive(Debug, Clone, Copy)]
struct Blank {
    waiting: bool,
    text: &'static str,
}

impl Blank {
    fn waiting(text: &'static str) -> Self {
        Self {
            waiting: true,
            text,
        }
    }

    fn failed(text: &'static str) -> Self {
        Self {
            waiting: false,
            text,
        }
    }
}

/// A picture at thumbnail size.
fn thumbnail<'a>(
    thumbs: &mut ImageCache,
    key: &str,
    data: impl FnOnce() -> Option<&'a str>,
) -> Result<Decoded, Blank> {
    match thumbs.get(key, images::THUMB_SIDE, data) {
        Some(decoded) => Ok(decoded),
        None if thumbs.pending(key) => {
            Err(Blank::waiting(tr!("正在加载图片…", "Loading picture…")))
        }
        None => Err(Blank::failed(tr!("图片无法预览", "Picture unavailable"))),
    }
}

/// Like [`thumbnail`], of a picture that the host sends on request.
fn requested_picture(
    session: &Session,
    key: &PictureKey,
    thumbs: &mut ImageCache,
) -> Result<Decoded, Blank> {
    let thread = session.thread.as_ref();
    let blank = match thread.and_then(|thread| thread.picture(key)) {
        Some(ChatPicture::Ready { id, data, .. }) => {
            return thumbnail(thumbs, &format!("requested/{id}"), || Some(data.as_ref()));
        }
        Some(ChatPicture::TooLarge) => Blank::failed(tr!(
            "图片过大，无法预览",
            "The picture is too large to preview"
        )),
        Some(ChatPicture::Missing) => Blank::failed(tr!("图片无法预览", "Picture unavailable")),
        None if !matches!(session.link(), Link::Ready) => {
            Blank::waiting(tr!("连接电脑后加载图片", "Connect to load the picture"))
        }
        Some(ChatPicture::Loading) | None => {
            Blank::waiting(tr!("正在读取图片…", "Loading picture…"))
        }
    };
    Err(blank)
}

/// The pictures on screen that the host sends on request, from top to bottom.
fn in_view(drawn: &HashMap<usize, DrawnRow>) -> Vec<PictureKey> {
    let mut rows: Vec<_> = drawn
        .iter()
        .filter(|(_, row)| !row.requested.is_empty())
        .collect();
    rows.sort_unstable_by_key(|(index, _)| **index);
    let mut pictures = Vec::new();
    for key in rows.into_iter().flat_map(|(_, row)| &row.requested) {
        if !pictures.contains(key) {
            pictures.push(key.clone());
        }
    }
    pictures
}

/// Split after a project image, before the following paragraph or table. Parsing the original
/// source keeps examples inside code out of the file reader.
fn reply_parts(
    body: &str,
    links: &mut Vec<(usize, String)>,
    inline_pictures: &mut Vec<(usize, usize)>,
    diagrams: &mut Vec<(usize, String)>,
) -> Vec<String> {
    use pulldown_cmark::{Event, Parser, Tag};
    // Strip the host's hidden citation trailer before it can occupy rows of its own.
    let body = if body.trim_end().ends_with("</oai-mem-citation>") {
        Parser::new(body)
            .into_offset_iter()
            .filter_map(|(event, span)| {
                matches!(event, Event::Html(html) if html.trim() == "<oai-mem-citation>")
                    .then(|| body[..span.start].trim_end())
            })
            .last()
            .unwrap_or(body)
    } else {
        body
    };
    let mut parts = Vec::new();
    let mut from = 0;
    enum Preview {
        Inline(usize),
        Project { href: String, caption: String },
        Diagram { source: String, code: String },
    }
    let mut previews: Vec<_> = media::markdown_image_spans(body)
        .into_iter()
        .filter(|span| media::data_uri(span.target).is_some())
        .enumerate()
        .map(|(i, span)| (span.start..span.end, Preview::Inline(i)))
        .collect();
    previews.extend(diagrams::fences(body).into_iter().map(|fence| {
        (fence.span, Preview::Diagram { source: fence.source, code: fence.code })
    }));
    if body.contains("](") {
        for (event, span) in Parser::new(body).into_offset_iter() {
            let Event::Start(tag) = event else { continue };
            let (dest_url, image) = match tag {
                Tag::Link { dest_url, .. } => (dest_url, false),
                Tag::Image { dest_url, .. } => (dest_url, true),
                _ => continue,
            };
            if dest_url.len() > 4096
                || dest_url.starts_with("data:")
                || dest_url.contains("://") && !dest_url.starts_with("file://")
            {
                continue;
            }
            let name = dest_url.split(['?', '#']).next().unwrap_or_default();
            if media::image_mime(name).is_none() {
                continue;
            }
            let Some((caption, _)) = body[span.clone()].split_once("](") else {
                continue;
            };
            let caption = if image {
                String::new()
            } else {
                caption.trim_start_matches('[').trim().to_owned()
            };
            previews.push((span, Preview::Project { href: dest_url.into_string(), caption }));
        }
    }
    previews.sort_unstable_by_key(|(span, _)| span.start);
    for (span, picture) in previews {
        if span.start < from {
            continue;
        }
        let previous = &body[from..span.start];
        match picture {
            Preview::Inline(i) => {
                if !previous.trim().is_empty() {
                    parts.extend(text::markdown_parts(&render::agent_markdown(previous)));
                }
                inline_pictures.push((parts.len(), i));
                parts.push(String::new());
            }
            Preview::Diagram { source, code } => {
                if !previous.trim().is_empty() {
                    parts.extend(text::markdown_parts(&render::agent_markdown(previous)));
                }
                diagrams.push((parts.len(), source));
                parts.push(code);
            }
            Preview::Project { href, caption } => {
                let section = format!("{previous}{caption}");
                let shaped = render::agent_markdown(section.trim_end());
                parts.extend(text::markdown_parts(&shaped));
                links.push((parts.len() - 1, href));
            }
        }
        from = span.end;
    }
    if from == 0 || !body[from..].trim().is_empty() {
        parts.extend(text::markdown_parts(&render::agent_markdown(&body[from..])));
    }
    parts
}

fn fill_project_picture(
    cx: &mut Cx2d,
    row: &WidgetRef,
    session: &Session,
    path_from_cwd: Option<impl FnOnce(&str) -> Option<String>>,
    width: f64,
    thumbs: &mut ImageCache,
) -> Option<String> {
    let container = row.view(ids!(project_picture));
    if path_from_cwd.is_none() && !container.visible() {
        return None;
    }
    container.set_visible(cx, path_from_cwd.is_some());
    let image = container.image(ids!(linked.image));
    let Some(path_from_cwd) = path_from_cwd else {
        release_picture(cx, &image);
        return None;
    };
    let thread = session.thread.as_ref()?;
    let path = thread
        .summary
        .as_ref()
        .and_then(|s| s.cwd.as_deref())
        .and_then(path_from_cwd);
    let picture = match &path {
        Some(path) => requested_picture(session, &PictureKey::Project(path.clone()), thumbs),
        None => Err(Blank::failed(tr!(
            "只能预览当前项目内的图片",
            "Only pictures in this project can be previewed"
        ))),
    };
    container
        .view(ids!(linked))
        .set_visible(cx, picture.is_ok());
    container.view(ids!(hint)).set_visible(cx, picture.is_err());
    match picture {
        Ok(decoded) => {
            let (w, h) = images::fit(decoded.width, decoded.height, width.max(1.), 360.);
            image.set_texture(cx, Some(decoded.texture));
            image.apply_over(cx, live! { width: (w), height: (h) });
        }
        Err(blank) => {
            release_picture(cx, &image);
            crate::style::set_label(cx, &container.label(ids!(hint.text)), blank.text);
        }
    }
    path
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
    let pictures: Vec<Option<String>> = media::item_images(item)
        .iter()
        .enumerate()
        .map(|(position, image)| {
            let key =
                || images::content_key(&format!("{scope}/{}/{position}", item.id), image.data);
            (!image.data.is_empty()).then(key)
        })
        .collect();
    let mut links = Vec::new();
    let mut inline_pictures = Vec::new();
    let mut diagrams = Vec::new();
    let mut stream = None;
    let mut questions = None;
    let (parts, files) = match &item.kind {
        ItemKind::UserMessage { content, from } => {
            if let Some(pairs) = render::question_answers(content) {
                let mut labels = Vec::new();
                let mut parts = Vec::new();
                for pair in pairs {
                    let mut prompts = text::plain_parts(pair.question.trim());
                    let question = prompts.pop().unwrap_or_default();
                    for prompt in prompts {
                        labels.push(prompt);
                        parts.push(String::new());
                    }
                    let mut answers = text::plain_parts(&pair.answer).into_iter();
                    labels.push(question);
                    parts.push(answers.next().unwrap_or_default());
                    for answer in answers {
                        labels.push(String::new());
                        parts.push(answer);
                    }
                }
                questions = Some(Rc::new(labels));
                (parts, String::new())
            } else {
                let (body, files) = render::user_content_for_transcript(content);
                // Blank lines at the ends would show as empty space inside the bubble.
                let body = body.trim_start_matches(['\n', '\r']).trim_end();
                let parts = match from {
                    _ if body.is_empty() => Vec::new(),
                    // It stands where the user's own messages do. A parent message names itself.
                    Some(MessageSource::Parent { .. }) => {
                        let whose = tr!("父会话", "Parent session");
                        text::plain_parts(&format!("{whose} · {body}"))
                    }
                    _ => text::plain_parts(body),
                };
                (parts, text::one_line(&files, 96))
            }
        }
        ItemKind::Plan { entries } => (render::plan_parts(entries), String::new()),
        ItemKind::Notice { text, detail, .. } => (
            text::plain_parts(&render::notice_text(text.trim(), detail.as_ref())),
            String::new(),
        ),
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
        ItemKind::AgentMessage { text, streaming: true } if render::can_append_reply(text, 0) => {
            let mut appender = Box::<text::MarkdownStream>::default();
            let mut parts = Vec::new();
            appender.append(&mut parts, text, 0);
            stream = Some(appender);
            (parts, String::new())
        }
        ItemKind::AgentMessage { text, .. } => (reply_parts(text, &mut links, &mut inline_pictures, &mut diagrams), String::new()),
        ItemKind::Reasoning { text, .. } if open => (
            text::markdown_parts(&render::agent_markdown(text)),
            String::new(),
        ),
        ItemKind::ToolCall(call) if open => (
            text::plain_parts(&render::tool_details_for_transcript(call)),
            String::new(),
        ),
        _ => (Vec::new(), String::new()),
    };
    ItemView {
        joins_work: render::joins_work(item),
        questions,
        stream,
        parts: Rc::new(parts),
        files: files.into(),
        pictures: Rc::new(pictures),
        links: Rc::new(links),
        inline_pictures: Rc::new(inline_pictures),
        diagrams: Rc::new(diagrams),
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

/// Puts declining and the first allowing choice in front, to stand side by side like the buttons
/// of a system dialog, with "yes" on the right. True when both are there and short enough.
fn beside(mut buttons: Vec<(String, bool, AppAction)>) -> (Vec<(String, bool, AppAction)>, bool) {
    let find = |declines: bool| buttons.iter().position(|(_, reject, _)| *reject == declines);
    let (Some(no), Some(yes)) = (find(true), find(false)) else {
        return (buttons, false);
    };
    let short = |index: usize| text::one_line(&buttons[index].0, 14) == buttons[index].0;
    if !short(no) || !short(yes) {
        return (buttons, false);
    }
    let no_button = buttons.remove(no);
    let yes_button = buttons.remove(if yes > no { yes - 1 } else { yes });
    buttons.splice(0..0, [no_button, yes_button]);
    (buttons, true)
}

fn tone_color(tone: Tone) -> Vec4 {
    match tone {
        Tone::Muted => rgb(crate::style::MUTED),
        Tone::Active => rgb(crate::style::BLUE),
        Tone::Danger => rgb(crate::style::RED),
    }
}

/// `0xRRGGBB` as an opaque color, like Moly Kit's `hex_rgb_color`.
fn rgb(hex: u32) -> Vec4 {
    crate::style::rgb(hex)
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
    fn warm_nearby_cjk_and_digits_without_touching_the_color_atlas() {
        for ch in ['汉', '。', 'か', '，', '你', '0', '9'] {
            assert!(warmable(ch), "{ch}");
        }
        // Skip ordinary letters and emoji.
        for ch in ['a', ' ', '😀', '✅', 'é'] {
            assert!(!warmable(ch), "{ch}");
        }
    }

    #[test]
    fn warm_code_uses_only_block_text_and_prioritizes_digits() {
        let mut code = CodeWarming::default();
        code.queue("prose 789 with `e6`");
        assert!(code.pending.is_empty());

        code.queue("prose 789 with `e6`\n\n> ~~~rust\n> a4a中文\n> ~~~\n\n    b2\n");
        code.queue("\tc3\n");
        code.queue("```sh\nd5\n```");
        assert_eq!(code.pending, ['5', '3', '2', '4', 'a', 'b', 'c', 'd']);
    }

    #[test]
    fn warm_code_rechecks_glyphs_in_the_new_window() {
        let mut warming = Warming::default();
        warming.body.glyphs.chars.insert('2');
        warming.code.glyphs.chars.insert('4');
        warming.code.scanned = 3;
        warming.code.queue("~~~\n24\n~~~");
        assert_eq!(warming.code.pending, ['2']);

        warming.rewind();
        assert!(warming.code.pending.is_empty());
        assert_eq!(warming.code.scanned, 0);

        warming.code.queue("~~~\n4\n~~~");
        assert_eq!(warming.code.pending, ['4']);
    }

    #[test]
    fn glyphs_are_warmed_alongside_the_drawn_range_with_older_rows_first() {
        assert_eq!(warm_order(3..5, 7).collect::<Vec<_>>(), [2, 5, 1, 6, 0]);
        assert_eq!(warm_order(0..1, 3).collect::<Vec<_>>(), [1, 2]);
        assert_eq!(warm_order(5..6, 3).collect::<Vec<_>>(), [2, 1, 0]);
        assert_eq!(warm_order(0..0, 0).count(), 0);
    }

    #[test]
    fn sample_stream_cost() {
        for (name, prefix) in [
            ("plain", "AB"),
            ("newline", "A\n"),
            ("hash", "A#"),
            ("markdown", "## 结果\n\n"),
        ] {
            for batch in [1u64, 8] {
                let mut reply = item(ItemKind::AgentMessage {
                    text: prefix.into(),
                    streaming: true,
                });
                reply.ordinal = 1;
                let mut warning = item(ItemKind::Notice {
                    level: NoticeLevel::Warning,
                    text: "Codex hook userPromptSubmit: completed".into(),
                    detail: None,
                });
                warning.id = "warning".into();
                warning.ordinal = 2;
                let mut timeline = Timeline::from_snapshot(vec![reply, warning], 0, true);
                let mut rows = Rows::default();
                let open = Rc::default();
                rows.sync(&timeline, &open, true, "h/t");

                let mut max_tail = 0;
                for n in 1..=256 {
                    let delta = if name == "markdown" {
                        format!("- 第{n:03}项 **状态**：已完成。请检查 \x60status\x60 和结果。\n")
                    } else {
                        "0123456789abcdef".repeat(4)
                    };
                    timeline.apply(n, &ThreadEvent::TextDelta { item_id: "i".into(), delta });
                    if n % batch == 0 {
                        let dirty = rows.sync(&timeline, &open, true, "h/t");
                        let end = 1 + rows.views["i"].parts.len();
                        max_tail = max_tail.max(end - dirty);
                    }
                }

                let ItemKind::AgentMessage { text, .. } = &timeline.items()[0].kind else {
                    panic!("missing sample reply");
                };
                let mut fresh = Rows::default();
                fresh.sync(&timeline, &open, true, "h/t");
                assert_eq!(rows.lines, fresh.lines);
                assert_eq!(rows.anchors, fresh.anchors);
                assert_eq!(*rows.views["i"].parts, reply_parts(text, &mut Vec::new(), &mut Vec::new(), &mut Vec::new()));
                assert!(rows.views["i"].stream.is_some());
                assert!(max_tail <= 8, "{name} batch={batch}: {max_tail} rows changed");
                assert!(rows.views["i"].parts.len() > max_tail * 5);
                println!(
                    "SAMPLE {name} bytes={} batch={batch} total_parts={} max_tail_parts={max_tail}",
                    text.len(),
                    rows.views["i"].parts.len(),
                );
            }
        }
    }

    #[test]
    fn context_sensitive_streaming_markdown_falls_back_to_full_replies() {
        for fragments in [
            vec!["\n| A | B |\n", "|---|---|\n| 示例 | ✅ |\n", "| 更新 | ❌ |\n"],
            vec!["\n\n\x60\x60", "\x60html\n![example](a.png)\n", "\x60\x60\x60\n"],
            vec!["\n\n[结果]", "(out/chart.png)\n\n", "末尾"],
            vec!["\n\n![", "](data:image/png;base64,AAAA)\n", "末尾"],
            vec!["\n\n<oai-mem-citation>\ntext\n</oai", "-mem-citation>", "\n"],
            vec!["\n\n##", "# 标题\n- [x]", " 完成\n"],
        ] {
            let reply = item(ItemKind::AgentMessage {
                text: "前面的长回复。\n\n".repeat(40),
                streaming: true,
            });
            let mut timeline = Timeline::from_snapshot(vec![reply], 0, false);
            let mut rows = Rows::default();
            let open = Rc::default();
            rows.sync(&timeline, &open, true, "h/t");
            for (n, delta) in fragments.into_iter().enumerate() {
                timeline.apply(n as u64 + 1, &ThreadEvent::TextDelta {
                    item_id: "i".into(),
                    delta: delta.into(),
                });
                rows.sync(&timeline, &open, true, "h/t");
                let ItemKind::AgentMessage { text, .. } = &timeline.items()[0].kind else {
                    panic!("missing streaming reply");
                };
                let mut links = Vec::new();
                let expected = reply_parts(text, &mut links, &mut Vec::new(), &mut Vec::new());
                assert_eq!(*rows.views["i"].parts, expected, "append {delta:?}");
                assert_eq!(*rows.views["i"].links, links);
                assert_eq!(
                    rows.views["i"].pictures.len(),
                    media::item_images(&timeline.items()[0]).len()
                );
                let mut fresh = Rows::default();
                fresh.sync(&timeline, &open, true, "h/t");
                assert_eq!(rows.lines, fresh.lines);
                assert_eq!(rows.anchors, fresh.anchors);
            }
        }
    }

    #[test]
    fn a_message_of_the_parent_session_names_it() {
        use arco_mobile_core::proto::ContentBlock;
        let shown = |from, text: &str| {
            let content = vec![ContentBlock::Text { text: text.into() }];
            let item = item(ItemKind::UserMessage { content, from });
            derive(&item, true, "h/t").parts.join("|")
        };
        let parent = || {
            Some(MessageSource::Parent {
                thread_id: "claude:parent".into(),
            })
        };
        assert_eq!(shown(None, "\nRun the tests\n"), "Run the tests");
        assert_eq!(shown(parent(), "Run the tests"), "父会话 · Run the tests");
        assert_eq!(shown(parent(), " \n"), "");
    }

    #[test]
    fn submit_notice_and_stream_update_the_same_running_tail() {
        let user = item(ItemKind::UserMessage {
            content: vec![ContentBlock::Text {
                text: "Hello".into(),
            }],
            from: None,
        });
        let mut timeline = Timeline::from_snapshot(vec![user], 0, false);
        let open = Rc::new(HashSet::new());
        let mut rows = Rows::default();
        rows.sync(&timeline, &open, true, "h/t");
        assert_eq!(rows.lines, [Line::Item(0), Line::Working]);
        let mut add = |n: u64, kind| {
            let mut next = item(kind);
            next.ordinal = n;
            next.id = n.to_string();
            timeline.apply(n, &ThreadEvent::ItemAdded { item: next });
            rows.sync(&timeline, &open, true, "h/t");
            let mut fresh = Rows::default();
            fresh.sync(&timeline, &open, true, "h/t");
            assert_eq!(rows.anchors, fresh.anchors);
            assert_eq!(rows.lines, fresh.lines);
            rows.lines.clone()
        };
        let notice = || ItemKind::Notice {
            level: arco_mobile_core::proto::NoticeLevel::Info,
            text: "Codex hook userPromptSubmit: completed".into(),
            detail: None,
        };
        assert_eq!(add(1, notice()), [Line::Item(0), Line::Working]);
        let reply = ItemKind::AgentMessage {
            text: "Hi".into(),
            streaming: true,
        };
        assert_eq!(add(2, reply), [Line::Item(0), Line::Item(2)]);
        assert_eq!(add(3, notice()), [Line::Item(0), Line::Item(2)]);
        rows.sync(&timeline, &open, false, "h/t");
        assert_eq!(rows.lines, [Line::Item(0), Line::Item(2)]);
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
    fn older_page_is_distinct_from_a_streaming_tail() {
        assert!(loaded_older_items(Some(8), Some(2)));
        assert!(!loaded_older_items(Some(8), Some(8)));
        assert!(!loaded_older_items(Some(8), Some(11)));
        assert!(!loaded_older_items(None, Some(1)));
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

    #[test]
    fn no_and_yes_stand_side_by_side_when_they_fit() {
        let button = |label: &str, reject| (label.to_owned(), reject, AppAction::None);
        let shown = |buttons: Vec<(String, bool, AppAction)>| {
            let (buttons, paired) = beside(buttons);
            let labels: Vec<String> = buttons.into_iter().map(|(label, ..)| label).collect();
            (labels.join("|"), paired)
        };
        assert_eq!(
            shown(vec![
                button("允许一次", false),
                button("本次会话都允许", false),
                button("拒绝", true),
            ]),
            ("拒绝|允许一次|本次会话都允许".to_owned(), true)
        );
        // Every action stays with its label.
        let (buttons, _) = beside(request_buttons(&request(3)));
        let chosen = |index: usize| match &buttons[index].2 {
            AppAction::Respond {
                resolution: RequestResolution::Selected { option_id },
                ..
            } => option_id.clone(),
            other => panic!("{other:?}"),
        };
        assert_eq!([chosen(0), chosen(1), chosen(2)], ["o2", "o0", "o1"]);
        let long = "Yes, and don't ask again for cargo test";
        assert_eq!(
            shown(vec![button(long, false), button("No", true)]),
            (format!("{long}|No"), false)
        );
        assert_eq!(
            shown(vec![button("Yes", false), button("Always", false)]),
            ("Yes|Always".to_owned(), false)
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
    fn all_reply_parts_keep_their_text_without_empty_citation_rows() {
        let table = "| 对比项 | 结果 |\n|---|---|\n| 位置 | **确定** |\n| 写入 | `PUT_END` |\n";
        let body = format!(
            "前言\n\n{table}\n{}\n\n末段",
            "需要换行的中文说明。".repeat(90)
        );
        let trailer = format!(
            "\n\n<oai-mem-citation>\n{}\n</oai-mem-citation>",
            "x".repeat(900)
        );
        let mut links = Vec::new();
        let parts = reply_parts(&body, &mut links, &mut Vec::new(), &mut Vec::new());
        assert!(parts.len() > 3);
        assert_eq!(reply_parts(&format!("{body}{trailer}"), &mut links, &mut Vec::new(), &mut Vec::new()), parts);
        let code = "```html\n<oai-mem-citation>\nexample\n</oai-mem-citation>";
        assert!(reply_parts(code, &mut links, &mut Vec::new(), &mut Vec::new()).concat().contains("example"));
        let items = VecDeque::from([item(ItemKind::AgentMessage {
            text: body,
            streaming: false,
        })]);
        let lines = render::lines(
            &items,
            false,
            false,
            &HashSet::new(),
            |_| parts.len(),
            |_| 1,
        );
        let drawn: Vec<_> = lines
            .iter()
            .map(|line| {
                let (_, part) = reply_part(*line, &items).unwrap();
                parts[part].as_str()
            })
            .collect();
        assert_eq!(drawn, parts);
        assert!(drawn.concat().contains("PUT_END"));
        assert!(drawn.last().unwrap().ends_with("末段"));
    }

    #[test]
    fn project_picture_appears_between_its_link_and_the_table() {
        let reply = item(ItemKind::AgentMessage {
            text: "ImageGen\n\n[查看高清对比图](C:/work/build/share/chart.png)\n\n|a|b|\n|---|---|\n|1|2|\n\n`![x](not.png)`\n\n![second](img.jpg)".into(),
            streaming: false,
        });
        let view = derive(&reply, false, "h/t");
        assert_eq!(
            view.links.as_slice(),
            [
                (0, "C:/work/build/share/chart.png".into()),
                (1, "img.jpg".into())
            ]
        );
        assert!(view.parts[0].ends_with("查看高清对比图"));
        assert!(view.parts[1].contains('1'));
        assert!(view.parts[1].contains("not.png"));
    }

    #[test]
    fn inline_pictures_stay_between_their_paragraphs() {
        let reply = item(ItemKind::AgentMessage {
            text: "Before\n\n![first](data:image/png;base64,AAAA)\n\nMiddle\n\n![second](data:image/png;base64,BBBB)\n\nAfter".into(),
            streaming: false,
        });
        let view = derive(&reply, false, "h/t");
        assert_eq!(view.inline_pictures.as_slice(), [(1, 0), (3, 1)]);
        assert_eq!(view.parts[0].trim(), "Before");
        assert!(view.parts[1].is_empty());
        assert_eq!(view.parts[2].trim(), "Middle");
        assert!(view.parts[3].is_empty());
        assert_eq!(view.parts[4].trim(), "After");
    }

    #[test]
    fn image_only_rows_keep_a_preview_without_a_duplicate_marker() {
        for (mime, data) in [("image/gif", "R0lGODlh"), ("image/webp", "UklGRg=="), ("image/png", "AAAA")] {
            let user = item(ItemKind::UserMessage {
                content: vec![ContentBlock::Image {
                    mime_type: mime.into(), data: Some(data.into()), uri: None,
                }],
                from: None,
            });
            let agent = item(ItemKind::AgentMessage {
                text: format!("![](data:{mime};base64,{data})"), streaming: false,
            });
            for row in [user, agent] {
                let view = derive(&row, false, "h/t");
                assert_eq!(view.pictures.len(), 1);
                assert!(view.parts.iter().all(String::is_empty));
            }
        }
    }

    #[test]
    fn pictures_left_out_of_a_page_are_asked_for_from_top_to_bottom() {
        let picture = |data: &str| ContentBlock::Image {
            mime_type: "image/png".into(),
            data: Some(data.into()),
            uri: None,
        };
        let user = item(ItemKind::UserMessage {
            content: vec![picture(""), picture("AAAA")],
            from: None,
        });
        let view = derive(&user, false, "h/t");
        assert_eq!(
            view.pictures
                .iter()
                .map(Option::is_some)
                .collect::<Vec<_>>(),
            [false, true]
        );

        let file = |path: &str| PictureKey::Project(path.into());
        let row = |paths: &[&str]| DrawnRow {
            requested: paths.iter().map(|path| file(path)).collect(),
            ..Default::default()
        };
        let drawn = HashMap::from([(9, row(&["c", "a"])), (5, row(&[])), (2, row(&["a", "b"]))]);
        assert_eq!(in_view(&drawn), ["a", "b", "c"].map(file));
    }

    #[test]
    fn user_bubble_wraps_before_the_first_character_leaves_the_screen() {
        assert!(fits_user_row(320., 32.));
        assert!(fits_user_row(320., 222.));
        assert!(!fits_user_row(320., 222.1));
        assert!(!fits_user_row(320., 430.53));
        assert!(fits_user_row(600., 430.53));
    }

    #[test]
    fn virtual_rows_do_not_split_list_spacing() {
        let parts = ["Summary\n\n- A".into(), "- B\n- C".into(), "Next".into()];
        assert_eq!(reply_padding(&parts, 0), (9., 0.));
        assert_eq!(reply_padding(&parts, 1), (0., 7.));
        assert_eq!(reply_padding(&parts, 2), (9., 7.));
    }

    #[test]
    fn split_user_messages_keep_the_first_middle_and_last_parts() {
        let body = "请核对项目里的设置，检查代码与设计是否一致。".repeat(21);
        let user = item(ItemKind::UserMessage {
            content: vec![ContentBlock::Text { text: body.clone() }],
            from: None,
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
