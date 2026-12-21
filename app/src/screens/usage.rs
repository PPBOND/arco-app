//! Usage, laid out like Kettu's usage page and its conversation info: each agent's rate limit
//! windows with how full they are and when they reset, where the readings came from and the
//! sign-in; and for the open conversation its context, tokens, output speed and limits.
//!
//! The phone shows what the paired-device protocol carries: the agents of `agents.list`, kept
//! current by the host's agent events, and the open thread's usage. The host's conversation
//! ledger (`conversations.usage`) answers only the desktop. Refresh is `agents.refresh`.
//!
//! The rows are built again only when the app, the session's controls (not streamed text) or
//! the minute changed, the minute for the relative times; a row is filled only when it is new on
//! screen or the rows were built again.

use arco_mobile_core::{
    now_ms,
    proto::{
        AgentInfo, AuthState, ConfigCategory, OutputSpeedBasis, RateLimit, ThreadUsage, TokenUsage,
    },
    session::{Link, OpenThread, Session},
    tr, trf,
};
use makepad_widgets::*;

use crate::{
    kit::prompt_input,
    screens::{
        hosts::rgb,
        threads::{fill_agent_mark, local_offset_ms},
    },
    state::{AppAction, AppState},
    style::set_label,
    text,
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::screens::threads::AgentMark;

    // A card made of list rows, so it holds any number of windows: the top row draws the top
    // edge, middle rows the sides and the bottom row the bottom edge. The box reaches past a row
    // where the card goes on, which leaves that edge out. `divider` draws Kettu's hairline
    // between two rows of a card.
    CardTop = <View> {
        width: Fill, height: Fit
        margin: {left: 14, right: 14, top: 10}
        show_bg: true
        draw_bg: {
            uniform above: 0.0
            uniform below: 20.0
            instance divider: 0.0
            uniform theme_surface_muted: (ARCO_SURFACE_MUTED)
            uniform theme_line: (ARCO_LINE)
            uniform theme_surface: (ARCO_SURFACE)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let height = self.rect_size.y - 1.0 + self.above + self.below;
                sdf.box(0.5, 0.5 - self.above, self.rect_size.x - 1.0, height, 7.0);
                sdf.fill_keep(self.theme_surface);
                sdf.stroke(self.theme_line, 1.0);
                if self.divider > 0.5 {
                    sdf.rect(16.0, 0.0, self.rect_size.x - 32.0, 1.0);
                    sdf.fill(self.theme_surface_muted);
                }
                return sdf.result;
            }
        }
    }

    CardMiddle = <CardTop> {
        margin: {left: 14, right: 14, top: 0, bottom: 0}
        draw_bg: { above: 20.0, below: 20.0 }
    }

    // Kettu's 8 dp bar, round at both ends, on a faint track.
    UsageBar = <View> {
        width: Fill, height: 8
        show_bg: true
        draw_bg: {
            instance share: 0.0
            color: (ARCO_LIMIT_OK)
            uniform theme_hairline: (ARCO_HAIRLINE)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let radius = self.rect_size.y * 0.25;
                sdf.box(0.0, 0.0, self.rect_size.x, self.rect_size.y, radius);
                sdf.fill(self.theme_hairline);
                if self.share > 0.0 {
                    sdf.box(0.0, 0.0, self.rect_size.x * self.share, self.rect_size.y, radius);
                    sdf.fill(self.color);
                }
                return sdf.result;
            }
        }
    }

    // Kettu's greeting: the fullest window, or why there is none.
    UsageHello = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 4
        padding: {left: 20, right: 20, top: 8, bottom: 4}
        headline = <StrongText> { width: Fill }
        line_box = <View> {
            width: Fill, height: Fit
            line = <Label> {
                width: Fill
                padding: 0
                draw_text: { color: (ARCO_TEXT2), text_style: <ConversationBody> { font_size: 9.75, line_spacing: 1.35 } }
            }
        }
    }

    UsageSection = <View> {
        width: Fill, height: Fit
        padding: {left: 22, right: 22, top: 14, bottom: 4}
        spacing: 6
        align: {y: 0.5}
        title = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ConversationStrong> { font_size: 9.5 } }
        }
        count = <Label> {
            padding: 0
            draw_text: { color: (ARCO_FAINT), text_style: <ConversationBody> { font_size: 9.5 } }
        }
        <View> { width: Fill, height: 1 }
        note = <Label> {
            padding: 0
            draw_text: { color: (ARCO_FAINT), text_style: <ConversationBody> { font_size: 8.5 } }
        }
    }

    // The top of an agent's card: its mark, name and plan, then the sign-in.
    UsageAgent = <CardTop> {
        flow: Down, spacing: 7
        padding: {left: 14, right: 14, top: 12, bottom: 7}
        <View> {
            width: Fill, height: Fit
            spacing: 8
            align: {y: 0.5}
            mark = <AgentMark> { width: 20, height: 20 }
            name = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT), text_style: <ConversationStrong> { font_size: 11.5 } }
            }
            plan = <Tag> {}
        }
        <View> {
            width: Fill, height: Fit
            spacing: 6
            align: {y: 0.5}
            padding: {left: 28}
            dot = <Dot> { width: 7, height: 7 }
            <View> {
                width: Fill, height: Fit
                status = <Label> {
                    width: Fill
                    padding: 0
                    draw_text: { color: (ARCO_TEXT2), text_style: <ConversationBody> { font_size: 9.0, line_spacing: 1.3 } }
                }
            }
        }
    }

    // The top of another card: what it shows, and a note on the right.
    UsageHead = <CardTop> {
        padding: {left: 16, right: 16, top: 14, bottom: 6}
        spacing: 8
        align: {y: 0.5}
        <View> {
            width: Fill, height: Fit
            title = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT), text_style: <ConversationStrong> { font_size: 11.0 } }
            }
        }
        detail = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: 9.0 } }
        }
    }

    // One rate limit window, Kettu's detail row: the label with a state tag, the share used,
    // the bar, when it resets and the agent's note.
    UsageWindow = <CardMiddle> {
        flow: Down, spacing: 6
        padding: {left: 16, right: 16, top: 12, bottom: 12}
        <View> {
            width: Fill, height: Fit
            spacing: 8
            align: {y: 0.5}
            <View> {
                width: Fill, height: Fit
                spacing: 6
                align: {y: 0.5}
                label = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_TEXT), text_style: <ConversationBody> { font_size: 11.0 } }
                }
                reached = <Tag> {
                    visible: false
                    draw_bg: { color: (ARCO_DANGER_SOFT) }
                    text = { draw_text: { color: (ARCO_DANGER) } }
                }
                turned = <Tag> {
                    visible: false
                    draw_bg: { color: (ARCO_SUCCESS_TINT) }
                    text = { draw_text: { color: (ARCO_SUCCESS) } }
                }
            }
            percent = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT), text_style: <ConversationStrong> { font_size: 11.0 } }
            }
        }
        bar = <UsageBar> {}
        reset_box = <View> {
            width: Fill, height: Fit
            reset = <Label> {
                width: Fill
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: 9.0, line_spacing: 1.3 } }
            }
        }
        detail_box = <View> {
            width: Fill, height: Fit
            detail = <Label> {
                width: Fill
                padding: 0
                draw_text: { color: (ARCO_FAINT), text_style: <ConversationBody> { font_size: 8.5, line_spacing: 1.3 } }
            }
        }
    }

    // The context in use, Kettu's 9 dp bar.
    UsageMeter = <CardMiddle> {
        padding: {left: 16, right: 16, top: 4, bottom: 8}
        bar = <UsageBar> { height: 9 }
    }

    // Kettu's metric tile: what, how much, and the last turn under it.
    UsageTile = <RoundedView> {
        width: Fill, height: Fit
        flow: Down, spacing: 2
        padding: {left: 12, right: 12, top: 10, bottom: 10}
        draw_bg: { color: (ARCO_SUBTLE), border_radius: 5.0 }
        label = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: 8.5 } }
        }
        value = <Label> {
            padding: 0
            draw_text: { color: (ARCO_TEXT), text_style: <ConversationStrong> { font_size: 14.0 } }
        }
        sub_box = <View> {
            width: Fit, height: Fit
            sub = <Label> {
                padding: 0
                draw_text: { color: (ARCO_FAINT), text_style: <ConversationBody> { font_size: 8.5 } }
            }
        }
    }

    UsageTiles = <CardMiddle> {
        padding: {left: 16, right: 16, top: 4, bottom: 6}
        spacing: 10
        left = <UsageTile> {}
        right = <UsageTile> {}
        // Keeps a lone tile at half the width.
        filler = <View> { visible: false, width: Fill, height: 1 }
    }

    UsageSpeed = <CardMiddle> {
        flow: Down, spacing: 3
        padding: {left: 16, right: 16, top: 2, bottom: 6}
        <View> {
            width: Fill, height: Fit
            spacing: 5
            align: {y: 1.0}
            value = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT), text_style: <ConversationStrong> { font_size: 19.5 } }
            }
            unit = <Label> {
                padding: {bottom: 3}
                draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: 9.75 } }
            }
        }
        sub = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ConversationBody> { font_size: 9.0 } }
        }
        <View> {
            width: Fill, height: Fit
            hint = <Label> {
                width: Fill
                padding: 0
                draw_text: { color: (ARCO_FAINT), text_style: <ConversationBody> { font_size: 8.5, line_spacing: 1.3 } }
            }
        }
    }

    // Small print inside a card: when and where the readings came from.
    UsageMeta = <CardMiddle> {
        padding: {left: 16, right: 16, top: 2, bottom: 0}
        <View> {
            width: Fill, height: Fit
            text = <Label> {
                width: Fill
                padding: 0
                draw_text: { color: (ARCO_FAINT), text_style: <ConversationBody> { font_size: 8.5, line_spacing: 1.3 } }
            }
        }
    }

    UsageEnd = <CardTop> {
        height: 14
        margin: {left: 14, right: 14, top: 0, bottom: 0}
        draw_bg: { above: 20.0, below: 0.0 }
    }

    UsageNote = <View> {
        width: Fill, height: Fit
        padding: {left: 22, right: 22, top: 10, bottom: 4}
        text = <MutedText> { width: Fill }
    }

    // Opens every agent's limits, from the conversation's usage.
    UsageLink = <View> {
        width: Fill, height: Fit
        margin: {left: 14, right: 14, top: 12}
        padding: {left: 16, right: 12, top: 13, bottom: 13}
        spacing: 8
        align: {y: 0.5}
        cursor: Hand
        show_bg: true
        draw_bg: {
            uniform theme_line: (ARCO_LINE)
            uniform theme_surface: (ARCO_SURFACE)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                sdf.box(0.5, 0.5, self.rect_size.x - 1.0, self.rect_size.y - 1.0, 7.0);
                sdf.fill_keep(self.theme_surface);
                sdf.stroke(self.theme_line, 1.0);
                return sdf.result;
            }
        }
        <View> {
            width: Fill, height: Fit
            text = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT), text_style: <ConversationBody> { font_size: 11.0 } }
            }
        }
        <Icon> {
            icon_walk: { width: 12, height: 12 }
            draw_icon: { svg_file: dep("crate://self/resources/icons/next.svg"), color: (ARCO_FAINT) }
        }
    }

    // Room for the last cards above the dock when the page is its tab.
    UsageTail = <View> { width: Fill, height: 96 }

    // Every agent's limits, or with `thread: true` the open conversation's usage.
    pub UsageScreen = {{UsageScreen}} {
        show_bg: true, draw_bg: {color: (ARCO_DESK)}
        width: Fill, height: Fill
        flow: Down
        tab_title = <PageTitleRow> {
            visible: false
            caption = <LargeTitle> {}
        }
        list = <PortalList> {
            width: Fill, height: Fill
            Hello = <UsageHello> {}
            Section = <UsageSection> {}
            Agent = <UsageAgent> {}
            Head = <UsageHead> {}
            Window = <UsageWindow> {}
            Meter = <UsageMeter> {}
            Tiles = <UsageTiles> {}
            Speed = <UsageSpeed> {}
            Meta = <UsageMeta> {}
            End = <UsageEnd> {}
            Note = <UsageNote> {}
            Link = <UsageLink> {}
            Tail = <UsageTail> {}
        }
    }
}

const MINUTE: i64 = 60_000;
const DAY: i64 = 86_400_000;
/// The list's width before it was first drawn.
const FALLBACK_WIDTH: f64 = 360.0;

/// What the rows are built for: the time for the relative times, the phone's offset from UTC
/// for the clock times, and the list's width for how much of a window label fits.
#[derive(Debug, Clone, Copy)]
struct Frame {
    now: i64,
    offset: i64,
    width: f64,
}

#[derive(Live, LiveHook, Widget)]
pub struct UsageScreen {
    #[deref]
    view: View,
    /// This instance shows the open conversation's usage instead of every agent's limits.
    #[live]
    thread: bool,
    #[rust]
    rows: Vec<Row>,
    /// The app revision, the session's controls revision, the minute and the list's width the
    /// rows were built at.
    #[rust]
    built: Option<(u64, u64, i64, i64)>,
    /// The rows were built again since the list was drawn, so rows on screen fill again too.
    #[rust]
    rebuilt: bool,
    /// The conversation the rows were built for, so another one starts at the top.
    #[rust]
    shown: Option<String>,
    /// Wakes the screen when the minute turns, for the relative times.
    #[rust]
    tick: Timer,
}

impl Widget for UsageScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        if self.tick.is_event(event).is_some() {
            self.tick = Timer::default();
            // A hidden screen rebuilds when it is drawn again.
            if self.view.visible {
                self.view.redraw(cx);
            }
        }
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let list = self.portal_list(ids!(list));
        let all = super::tapped_rows(&list, actions)
            .iter()
            .any(|(index, _)| matches!(self.rows.get(*index), Some(Row::AllLimits)));
        if all {
            let action = AppAction::Work(WorkAction::OpenUsage);
            cx.widget_action(self.widget_uid(), &scope.path, action);
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let as_tab = scope.data.get::<AppState>().is_some_and(|s| s.tab()==Some(crate::state::Tab::Usage));
        self.view(ids!(tab_title)).set_visible(cx,as_tab);
        if as_tab {set_label(cx,&self.label(ids!(tab_title.caption)),tr!("用量","Usage"));}
        let list_uid = self.portal_list(ids!(list)).widget_uid();
        while let Some(widget) = self.view.draw_walk(cx, scope, walk).step() {
            if widget.widget_uid() != list_uid {
                continue;
            }
            if let Some(state) = scope.data.get::<AppState>() {
                // The list's width now, so a turned phone builds the labels again.
                let width = cx.turtle().inner_rect().size.x;
                self.build(cx, state, width);
            }
            self.draw_rows(cx, &widget);
        }
        DrawStep::done()
    }
}

impl UsageScreen {
    /// Builds the rows again when the app, the session's controls, the minute or the width
    /// changed.
    fn build(&mut self, cx: &mut Cx2d, state: &AppState, width: f64) {
        let now = now_ms();
        let session = state.session();
        let key = (
            state.revision,
            session.map_or(0, Session::controls_revision),
            now.div_euclid(MINUTE),
            width.round() as i64,
        );
        if self.built == Some(key) {
            return;
        }
        self.built = Some(key);
        self.rebuilt = true;
        let frame = Frame {
            now,
            offset: local_offset_ms(now),
            width: if width > 0.0 { width } else { FALLBACK_WIDTH },
        };
        self.rows = if self.thread {
            thread_rows(state, frame)
        } else {
            usage_rows(state, frame)
        };
        if self.thread {
            let shown = session
                .and_then(|session| session.thread.as_ref())
                .map(|thread| thread.id.as_str());
            if shown != self.shown.as_deref() {
                self.shown = shown.map(str::to_owned);
                self.portal_list(ids!(list)).set_first_id_and_scroll(0, 0.0);
            }
        }
        if self.tick.is_empty() {
            let wait = (MINUTE - now.rem_euclid(MINUTE)) as f64 / 1000.0;
            self.tick = cx.start_timeout(wait + 0.05);
        }
    }

    /// Fills a row only when it is new on screen or the rows were built again.
    fn draw_rows(&mut self, cx: &mut Cx2d, widget: &WidgetRef) {
        let list = widget.as_portal_list();
        let Some(mut list) = list.borrow_mut() else {
            return;
        };
        list.set_item_range(cx, 0, self.rows.len());
        while let Some(index) = list.next_visible_item(cx) {
            let Some(row) = self.rows.get(index) else {
                continue;
            };
            let (item, existed) = list.item_with_existed(cx, index, row.template());
            if !existed || self.rebuilt {
                fill(cx, &item, row);
            }
            item.draw_all(cx, &mut Scope::empty());
        }
        self.rebuilt = false;
    }
}

// --- rows -----------------------------------------------------------------------------------

/// How full a window is, by Kettu's marks: amber from 70 % used, red from 90 %.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Level {
    Low,
    High,
    Full,
}

impl Level {
    fn of(percent: u32) -> Self {
        match percent {
            90.. => Self::Full,
            70.. => Self::High,
            _ => Self::Low,
        }
    }

    fn bar(self) -> u32 {
        match self {
            Self::Low => 0x2A78D6,
            Self::High => 0xE5A000,
            Self::Full => 0xDC3F3A,
        }
    }

    fn ink(self) -> u32 {
        match self {
            Self::Low => 0x1F1F1F,
            Self::High => 0x936600,
            Self::Full => 0xAC3B2D,
        }
    }
}

/// The color of the sign-in dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tone {
    Good,
    Warn,
    Bad,
    Quiet,
}

impl Tone {
    fn color(self) -> u32 {
        match self {
            Self::Good => 0x22A06B,
            Self::Warn => 0xE5A000,
            Self::Bad => 0xDC3F3A,
            Self::Quiet => 0x9A9A9A,
        }
    }
}

/// Where a window stands now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Open,
    /// Used up until it resets.
    Reached,
    /// It reset after it was read, so the share is the old one.
    Turned,
}

#[derive(Debug, Clone, PartialEq)]
struct Window {
    label: String,
    percent: String,
    share: f64,
    level: Level,
    phase: Phase,
    reset: String,
    detail: String,
    /// A hairline separates it from the window above.
    divider: bool,
}

#[derive(Debug, Clone, PartialEq)]
struct Tile {
    label: String,
    value: String,
    sub: String,
}

/// One row of the list, with its text ready.
#[derive(Debug, Clone, PartialEq)]
enum Row {
    Hello {
        headline: String,
        line: String,
        muted: bool,
    },
    Section {
        title: String,
        count: String,
        note: String,
    },
    Agent {
        id: String,
        name: String,
        plan: String,
        status: String,
        tone: Tone,
    },
    Head {
        title: String,
        detail: String,
    },
    Window(Window),
    Meter {
        share: f64,
        color: u32,
    },
    Tiles(Tile, Option<Tile>),
    Speed {
        value: String,
        sub: String,
        hint: String,
    },
    Meta(String),
    End,
    Note(String),
    AllLimits,
    Tail,
}

impl Row {
    fn template(&self) -> LiveId {
        match self {
            Self::Hello { .. } => live_id!(Hello),
            Self::Section { .. } => live_id!(Section),
            Self::Agent { .. } => live_id!(Agent),
            Self::Head { .. } => live_id!(Head),
            Self::Window(_) => live_id!(Window),
            Self::Meter { .. } => live_id!(Meter),
            Self::Tiles(..) => live_id!(Tiles),
            Self::Speed { .. } => live_id!(Speed),
            Self::Meta(_) => live_id!(Meta),
            Self::End => live_id!(End),
            Self::Note(_) => live_id!(Note),
            Self::AllLimits => live_id!(Link),
            Self::Tail => live_id!(Tail),
        }
    }
}

/// Every installed agent's card, those with readings first, under a greeting with the fullest
/// window.
fn usage_rows(state: &AppState, frame: Frame) -> Vec<Row> {
    let Some(session) = state.session() else {
        return vec![Row::Note(
            tr!("没有连接电脑。", "No computer is connected.").to_owned(),
        )];
    };
    let mut agents: Vec<&AgentInfo> = session
        .agents
        .iter()
        .filter(|agent| agent.installed)
        .collect();
    // A stable sort keeps the host's order within each group.
    agents.sort_by_key(|agent| agent.rate_limits.is_empty());
    let mut rows = vec![usage_hello(session, &agents, frame.now)];
    if agents.is_empty() {
        return rows;
    }
    let read = agents
        .iter()
        .filter_map(|agent| agent.rate_limits_updated_at)
        .max();
    rows.push(Row::Section {
        title: tr!("智能体额度", "Agent limits").to_owned(),
        count: agents.len().to_string(),
        note: read.map_or_else(String::new, |at| {
            trf!("读取于 {}", "Read at {}", clock(at, frame.offset))
        }),
    });
    for agent in agents {
        let source = source_text(agent, false);
        agent_card(&mut rows, agent, &agent.rate_limits, source, frame);
    }
    rows.push(Row::Tail);
    rows
}

fn usage_hello(session: &Session, agents: &[&AgentInfo], now: i64) -> Row {
    if session.link() != &Link::Ready {
        return offline(session.link(), !agents.is_empty());
    }
    let muted = |headline: &str, line: &str| Row::Hello {
        headline: headline.to_owned(),
        line: line.to_owned(),
        muted: true,
    };
    if agents.is_empty() {
        return if session.loading_agents() {
            muted(tr!("正在读取智能体…", "Reading the agents…"), "")
        } else {
            muted(
                tr!("电脑上没有可用的智能体", "No agents on this computer"),
                "",
            )
        };
    }
    if let Some((agent, limit)) = fullest(agents, now) {
        let used = percent(limit);
        let window = window_label(&limit.label, &agent.id, &agent.name);
        let line = match limit.resets_at {
            Some(at) => trf!(
                "{window} · {}后重置",
                "{window} · resets in {}",
                countdown(at - now)
            ),
            None => window,
        };
        return Row::Hello {
            headline: trf!("{} 已用 {used}%", "{} at {used}%", agent.name),
            line,
            muted: false,
        };
    }
    if agents.iter().any(|agent| !agent.rate_limits.is_empty()) {
        return muted(
            tr!("额度窗口都已重置", "Every window reset since it was read"),
            tr!(
                "点右上角的刷新读取最新额度。",
                "Refresh at the top right reads them again."
            ),
        );
    }
    muted(
        tr!("还没有额度数据", "No rate limits yet"),
        tr!(
            "智能体上报额度后会显示在这里。刷新会让电脑重新检测智能体。",
            "They show here once an agent reports them. Refresh has the computer detect its agents again."
        ),
    )
}

/// What the greeting says while the computer cannot be reached: never a spinner, and whether
/// what follows was read before.
fn offline(link: &Link, known: bool) -> Row {
    let (headline, reason) = match link {
        Link::Connecting { attempt: 0 } => (tr!("正在连接电脑…", "Connecting…"), ""),
        Link::Connecting { .. } => (tr!("正在重新连接…", "Reconnecting…"), ""),
        Link::Offline { reason } => (tr!("电脑离线", "The computer is offline"), reason.as_str()),
        Link::Rejected => (
            tr!("电脑不再接受这台设备", "The computer refused this device"),
            tr!("请移除后重新配对。", "Remove it and pair again."),
        ),
        Link::Ready => (tr!("已连接", "Connected"), ""),
    };
    let data = if known {
        tr!(
            "下面是断开前读到的数据。",
            "Below is what was read before the connection dropped."
        )
    } else {
        tr!("连上电脑后会显示用量。", "Usage shows once connected.")
    };
    let line = if reason.is_empty() {
        data.to_owned()
    } else {
        format!("{reason}\n{data}")
    };
    Row::Hello {
        headline: headline.to_owned(),
        line,
        muted: true,
    }
}

/// The open conversation: its context, tokens and output speed, then its agent's limits.
fn thread_rows(state: &AppState, frame: Frame) -> Vec<Row> {
    let Some(session) = state.session() else {
        return vec![Row::Note(
            tr!("没有连接电脑。", "No computer is connected.").to_owned(),
        )];
    };
    let Some(thread) = session.thread.as_ref() else {
        return vec![Row::Note(
            tr!("这个会话已关闭。", "This conversation is closed.").to_owned(),
        )];
    };
    let agent = thread.summary.as_ref().and_then(|summary| {
        session
            .agents
            .iter()
            .find(|agent| agent.id == summary.agent_id)
    });
    let ready = session.link() == &Link::Ready;
    let mut rows = Vec::new();
    if !ready {
        rows.push(offline(session.link(), true));
    }
    rows.push(Row::Section {
        title: tr!("本会话", "This conversation").to_owned(),
        count: String::new(),
        note: text::one_line(&about(thread, agent), 36),
    });
    let shown = rows.len();
    let usage = &thread.usage;
    context_card(&mut rows, usage);
    token_card(&mut rows, usage);
    speed_card(&mut rows, usage);
    if rows.len() == shown {
        let note = if ready && thread.timeline.is_none() {
            tr!("正在读取会话…", "Reading the conversation…")
        } else {
            tr!(
                "这个会话还没有用量数据，一轮结束后就会显示。",
                "No usage yet; it shows once a turn ends."
            )
        };
        rows.push(Row::Note(note.to_owned()));
    }
    // The limits wait for the conversation, which names its agent.
    if thread.summary.is_some() {
        rows.push(Row::Section {
            title: tr!("额度", "Rate limits").to_owned(),
            count: String::new(),
            note: String::new(),
        });
        match agent {
            Some(agent) => {
                let (limits, live) = prompt_input::conversation_limits(Some(usage), Some(agent));
                let source = source_text(agent, live);
                agent_card(&mut rows, agent, limits, source, frame);
            }
            None => {
                let id = thread
                    .summary
                    .as_ref()
                    .map_or("", |summary| summary.agent_id.as_str());
                unlisted_limits(&mut rows, usage, id, frame);
            }
        }
    }
    rows.push(Row::AllLimits);
    rows.push(Row::Tail);
    rows
}

/// The limits of a conversation whose agent the computer does not list: those the conversation
/// reported, as the tray shows them, or a note when it reported none.
fn unlisted_limits(rows: &mut Vec<Row>, usage: &ThreadUsage, id: &str, frame: Frame) {
    let (limits, _) = prompt_input::conversation_limits(Some(usage), None);
    let unlisted = tr!(
        "电脑没有列出这个会话的智能体。",
        "The computer does not list this conversation's agent."
    );
    if limits.is_empty() {
        rows.push(Row::Note(unlisted.to_owned()));
        return;
    }
    rows.push(Row::Head {
        title: id.to_owned(),
        detail: String::new(),
    });
    for (index, limit) in limits.iter().enumerate() {
        rows.push(Row::Window(window(limit, id, id, frame, index > 0)));
    }
    rows.push(Row::Meta(trf!(
        "这个会话报告的额度。{unlisted}",
        "Limits this conversation reported. {unlisted}"
    )));
    rows.push(Row::End);
}

/// "Codex · GPT-5": the agent and the model the conversation uses.
fn about(thread: &OpenThread, agent: Option<&AgentInfo>) -> String {
    let summary = thread.summary.as_ref();
    let model = thread
        .options
        .iter()
        .find(|option| option.category == ConfigCategory::Model)
        .map(|option| {
            option
                .choices
                .iter()
                .find(|choice| choice.value == option.current_value)
                .map_or(option.current_value.as_str(), |choice| choice.name.as_str())
        })
        .or_else(|| summary.and_then(|summary| summary.model.as_deref()));
    let agent = agent
        .map(|agent| agent.name.as_str())
        .or_else(|| summary.map(|summary| summary.agent_id.as_str()));
    [agent, model]
        .into_iter()
        .flatten()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" · ")
}

fn context_card(rows: &mut Vec<Row>, usage: &ThreadUsage) {
    let (Some((used, window)), Some(percent)) = (
        prompt_input::context_tokens(usage),
        prompt_input::context_percent(usage),
    ) else {
        return;
    };
    let share = (used as f64 / window as f64).min(1.0);
    rows.push(Row::Head {
        title: tr!("上下文", "Context").to_owned(),
        detail: format!("{} / {} · {percent}%", compact(used), compact(window)),
    });
    // Kettu's context colors: green, blue from half, orange from 80 %, red from 95 %.
    let color = match percent {
        95.. => 0xDC3F3A,
        80.. => 0xD46A00,
        50.. => 0x2A78D6,
        _ => 0x2B9A3F,
    };
    rows.push(Row::Meter { share, color });
    rows.push(Row::End);
}

fn token_card(rows: &mut Vec<Row>, usage: &ThreadUsage) {
    let total = usage.total.as_ref();
    let tiles = token_tiles(total, usage.last_turn.as_ref());
    if tiles.is_empty() {
        return;
    }
    let detail = if total.is_some() {
        tr!("累计", "In total")
    } else {
        tr!("最近一轮", "Last turn")
    };
    rows.push(Row::Head {
        title: tr!("Token", "Tokens").to_owned(),
        detail: detail.to_owned(),
    });
    let mut tiles = tiles.into_iter();
    while let Some(left) = tiles.next() {
        rows.push(Row::Tiles(left, tiles.next()));
    }
    rows.push(Row::End);
}

/// Kettu's metric tiles for what the agent counted: the totals with the last turn under them,
/// or the last turn alone. The input includes the cached tokens, so the cache is a share of it.
fn token_tiles(total: Option<&TokenUsage>, last: Option<&TokenUsage>) -> Vec<Tile> {
    let Some(shown) = total.or(last) else {
        return Vec::new();
    };
    let beside = total.and(last);
    let counted = |label: &str, pick: fn(&TokenUsage) -> Option<u64>| {
        pick(shown).map(|value| Tile {
            label: label.to_owned(),
            value: compact(value),
            sub: beside.and_then(pick).map_or_else(String::new, |turn| {
                trf!("最近一轮 {}", "Last turn {}", compact(turn))
            }),
        })
    };
    let mut tiles: Vec<Tile> = [
        counted(tr!("输入", "Input"), |usage| usage.input),
        counted(tr!("输出", "Output"), |usage| usage.output),
    ]
    .into_iter()
    .flatten()
    .collect();
    if let (Some(cached), Some(input)) =
        (shown.cached_input, shown.input.filter(|input| *input > 0))
    {
        let rate = (cached as f64 / input as f64 * 100.0).round().min(100.0) as u32;
        tiles.push(Tile {
            label: tr!("缓存命中率", "Cache hit rate").to_owned(),
            value: format!("{rate}%"),
            sub: trf!("命中 {}", "{} read", compact(cached)),
        });
    }
    tiles.extend(counted(tr!("推理", "Reasoning"), |usage| usage.reasoning));
    tiles
}

fn speed_card(rows: &mut Vec<Row>, usage: &ThreadUsage) {
    let Some(speed) = usage.output_speed else {
        return;
    };
    let Some(rate) = speed.per_second() else {
        return;
    };
    // The desktop's notes on how the agent's output was timed.
    let (detail, hint) = match speed.basis {
        Some(OutputSpeedBasis::CounterWindow) => (
            tr!("观测速率", "Observed rate"),
            tr!(
                "原生输出 token 的增量除以对应的观测时段，可能包含推理和工具参数，按收到输出的时间估算。",
                "The native output-token increase over its counter window. It may include reasoning and tool arguments; the timing is where the output arrived."
            ),
        ),
        Some(OutputSpeedBasis::TurnAverage) => (
            tr!("本轮均速", "Turn average"),
            tr!(
                "本轮输出 token 的增量除以整轮耗时（含等待和工具执行），不是纯解码速度。",
                "The turn's output-token increase over the whole turn, waiting and tools included; not the decoding speed alone."
            ),
        ),
        None if speed.approximate => (
            tr!("估算", "Estimated"),
            tr!(
                "按请求发出到结束估算的输出速率。",
                "Estimated from the request's start to its end."
            ),
        ),
        None => (
            tr!("流式统计", "Streamed"),
            tr!(
                "从第一段流式输出到请求结束的速率。",
                "From the first streamed output to the end of the request."
            ),
        ),
    };
    let micros = speed
        .elapsed_micros
        .unwrap_or_else(|| speed.ms.saturating_mul(1000));
    let approximate = if speed.approximate { "≈" } else { "" };
    rows.push(Row::Head {
        title: tr!("输出速度", "Output speed").to_owned(),
        detail: detail.to_owned(),
    });
    rows.push(Row::Speed {
        value: format!("{approximate}{}", one_decimal(rate)),
        sub: trf!(
            "{} token，用时 {} 秒",
            "{} tokens in {} s",
            compact(speed.tokens),
            one_decimal(micros as f64 / 1_000_000.0)
        ),
        hint: hint.to_owned(),
    });
    rows.push(Row::End);
}

/// An agent's card: sign-in and plan, each window, and where the readings came from.
fn agent_card(
    rows: &mut Vec<Row>,
    agent: &AgentInfo,
    limits: &[RateLimit],
    source: String,
    frame: Frame,
) {
    let (status, tone) = sign_in(agent);
    rows.push(Row::Agent {
        id: agent.id.clone(),
        name: agent.name.clone(),
        plan: agent.auth.account.clone().unwrap_or_default(),
        status,
        tone,
    });
    for (index, limit) in limits.iter().enumerate() {
        rows.push(Row::Window(window(limit, &agent.id, &agent.name, frame, index > 0)));
    }
    rows.push(Row::Meta(if limits.is_empty() {
        tr!("还没有读到额度。", "No rate limit readings yet.").to_owned()
    } else {
        source
    }));
    rows.push(Row::End);
}

/// One limit window of the agent `id` named `name`.
fn window(limit: &RateLimit, id: &str, name: &str, frame: Frame, divider: bool) -> Window {
    let used = percent(limit);
    let phase = if limit.resets_at.is_some_and(|at| at <= frame.now) {
        Phase::Turned
    } else if used >= 100 {
        Phase::Reached
    } else {
        Phase::Open
    };
    // The card's margins and padding take 60, the share at most 80 ("100% used") and a tag 90
    // ("Limit reached").
    let tag = if phase == Phase::Open { 0.0 } else { 90.0 };
    let columns = text::columns(frame.width - 140.0 - tag, 11.0).max(8);
    Window {
        label: text::one_line(&window_label(&limit.label, id, name), columns),
        percent: trf!("已用 {used}%", "{used}% used"),
        // Kettu keeps a sliver of the bar for any use at all.
        share: if used == 0 {
            0.0
        } else {
            (f64::from(used) / 100.0).max(0.02)
        },
        level: Level::of(used),
        phase,
        reset: limit
            .resets_at
            .map_or_else(String::new, |at| reset_text(at, frame.now, frame.offset)),
        detail: limit.detail.clone().unwrap_or_default(),
        divider,
    }
}

/// The sign-in as the agent reports it, and why the agent cannot work, if it cannot.
fn sign_in(agent: &AgentInfo) -> (String, Tone) {
    let (text, tone) = match agent.auth.state {
        AuthState::Ok => (tr!("已登录", "Signed in"), Tone::Good),
        AuthState::Required => (
            tr!(
                "需要登录，请在电脑上登录",
                "Needs a sign-in on the computer"
            ),
            Tone::Warn,
        ),
        AuthState::Unknown => (tr!("登录状态未知", "Sign-in unknown"), Tone::Quiet),
    };
    match agent
        .error
        .as_deref()
        .filter(|error| !error.trim().is_empty())
    {
        Some(error) => (format!("{text} · {error}"), Tone::Bad),
        None => (text.to_owned(), tone),
    }
}

/// When the readings were taken and where they came from: the agent itself, possibly through
/// a gateway that only shows the local account, or the core's external feed.
fn source_text(agent: &AgentInfo, live: bool) -> String {
    let mut parts = Vec::new();
    if live {
        parts.push(tr!("这个会话里的实时数据", "Live from this conversation").to_owned());
    } else if let Some(at) = agent.rate_limits_updated_at {
        let ago = super::ago(at);
        if !ago.is_empty() {
            parts.push(trf!("{ago}更新", "Updated {ago}"));
        }
    }
    if agent.rate_limits_external {
        let source = agent
            .rate_limits_source
            .as_deref()
            .filter(|source| !source.trim().is_empty());
        parts.push(match source {
            Some(source) => trf!("外部数据源：{source}", "External source: {source}"),
            None => tr!("外部数据源", "External source").to_owned(),
        });
    } else {
        parts.push(trf!("由 {} 上报", "Reported by {}", agent.name));
        if let Some(provider) = agent
            .auth
            .provider
            .as_deref()
            .filter(|provider| !provider.trim().is_empty())
        {
            parts.push(trf!(
                "经由 {provider} 路由，只反映本机登录的账号",
                "Routed via {provider}; the local account only"
            ));
        }
    }
    parts.join(" · ")
}

/// The window closest to its limit that has not reset since it was read.
fn fullest<'a>(agents: &[&'a AgentInfo], now: i64) -> Option<(&'a AgentInfo, &'a RateLimit)> {
    let mut best: Option<(&AgentInfo, &RateLimit)> = None;
    for &agent in agents {
        for limit in &agent.rate_limits {
            if limit.resets_at.is_some_and(|at| at <= now) {
                continue;
            }
            if best.is_none_or(|(_, known)| percent(limit) > percent(known)) {
                best = Some((agent, limit));
            }
        }
    }
    best
}

/// The share used, rounded and kept within 0 to 100 like the desktop's.
fn percent(limit: &RateLimit) -> u32 {
    limit.used_percent.clamp(0.0, 100.0).round() as u32
}

/// A window as people say it: "five_hour" reads "5 小时", "seven_day_opus" "7 天 · Opus",
/// "Gemini Models (7d)" "Gemini Models · 7 天", and "codex (5h)" "5 小时" on Codex's own card.
/// Anything else stays as the agent wrote it.
fn window_label(label: &str, id: &str, name: &str) -> String {
    let label = label.trim();
    let (group, inner) = match label
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
    {
        Some((group, inner)) => (Some(group.trim()), inner.trim()),
        None => (None, label),
    };
    let Some(span) = span(inner) else {
        return label.to_owned();
    };
    let own = |group: &str| group.eq_ignore_ascii_case(id) || group.eq_ignore_ascii_case(name);
    match group.filter(|group| !group.is_empty() && !own(group)) {
        Some(group) => format!("{group} · {span}"),
        None => span,
    }
}

/// "five_hour", "5h", "7 days", "weekly_opus" and the like in the interface's words, with what
/// follows the length (a model) after it; `None` for anything else.
fn span(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let mut words = lower.split(['_', ' ', '-']).filter(|word| !word.is_empty());
    let first = words.next()?;
    let length = match first {
        "weekly" => trf!("{} 天", "{}-day", 7),
        "daily" => tr!("每日", "Daily").to_owned(),
        "monthly" => tr!("每月", "Monthly").to_owned(),
        _ => {
            let (count, unit) = match number(first) {
                Some(count) => (count, unit(words.next()?)?),
                None => {
                    let digits = first.find(|ch: char| !ch.is_ascii_digit())?;
                    let (count, unit_text) = first.split_at(digits);
                    (count.parse().ok()?, unit(unit_text)?)
                }
            };
            match unit {
                'm' => trf!("{count} 分钟", "{count}-minute"),
                'h' => trf!("{count} 小时", "{count}-hour"),
                'd' => trf!("{count} 天", "{count}-day"),
                _ => trf!("{count} 周", "{count}-week"),
            }
        }
    };
    let scope: Vec<String> = words.map(capitalized).collect();
    if scope.is_empty() {
        Some(length)
    } else {
        Some(format!("{length} · {}", scope.join(" ")))
    }
}

/// "five" or "5" as a count of window lengths.
fn number(word: &str) -> Option<u32> {
    const WORDS: [&str; 12] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
        "twelve",
    ];
    if let Some(index) = WORDS.iter().position(|known| *known == word) {
        return Some(index as u32 + 1);
    }
    word.parse().ok()
}

fn unit(word: &str) -> Option<char> {
    match word {
        "m" | "min" | "mins" | "minute" | "minutes" => Some('m'),
        "h" | "hr" | "hrs" | "hour" | "hours" => Some('h'),
        "d" | "day" | "days" => Some('d'),
        "w" | "wk" | "week" | "weeks" => Some('w'),
        _ => None,
    }
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// "2 小时 14 分后重置 · 12月16日 周二 18:00", or when a window that already reset did.
fn reset_text(resets_at: i64, now: i64, offset: i64) -> String {
    let when = moment(resets_at, offset);
    if resets_at <= now {
        return trf!("已于 {when} 重置", "Reset at {when}");
    }
    trf!(
        "{}后重置 · {when}",
        "Resets in {} · {when}",
        countdown(resets_at - now)
    )
}

/// Time left, to the minute and rounded up so it never reads zero: "1 天 3 小时", "2 小时
/// 14 分", "5 分钟".
fn countdown(ms: i64) -> String {
    let minutes = ms.max(1).unsigned_abs().div_ceil(MINUTE as u64);
    let (days, hours, rest) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
    if days > 0 {
        trf!("{days} 天 {hours} 小时", "{days}d {hours}h")
    } else if hours > 0 {
        trf!("{hours} 小时 {rest} 分", "{hours}h {rest}m")
    } else {
        trf!("{rest} 分钟", "{rest}m")
    }
}

/// A local date and time like Kettu's: "12月16日 周二 18:00", "Tue, Dec 16 · 18:00".
fn moment(ms: i64, offset: i64) -> String {
    let days = (ms + offset).div_euclid(DAY);
    let (month, day) = month_day(days);
    // 1970-01-01 was a Thursday.
    let weekday = match (days + 4).rem_euclid(7) {
        0 => tr!("周日", "Sun"),
        1 => tr!("周一", "Mon"),
        2 => tr!("周二", "Tue"),
        3 => tr!("周三", "Wed"),
        4 => tr!("周四", "Thu"),
        5 => tr!("周五", "Fri"),
        _ => tr!("周六", "Sat"),
    };
    let month = match month {
        1 => tr!("1月", "Jan"),
        2 => tr!("2月", "Feb"),
        3 => tr!("3月", "Mar"),
        4 => tr!("4月", "Apr"),
        5 => tr!("5月", "May"),
        6 => tr!("6月", "Jun"),
        7 => tr!("7月", "Jul"),
        8 => tr!("8月", "Aug"),
        9 => tr!("9月", "Sep"),
        10 => tr!("10月", "Oct"),
        11 => tr!("11月", "Nov"),
        _ => tr!("12月", "Dec"),
    };
    let clock = clock(ms, offset);
    trf!(
        "{month}{day}日 {weekday} {clock}",
        "{weekday}, {month} {day} · {clock}"
    )
}

/// The local time of day, "18:05".
fn clock(ms: i64, offset: i64) -> String {
    let minutes = (ms + offset).rem_euclid(DAY) / MINUTE;
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// The month and day of a day counted from 1970-01-01.
fn month_day(days: i64) -> (u32, u32) {
    let z = days + 719_468;
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (month, day)
}

/// Kettu's short token counts: 980, 14.2k, 1.25M, 3.10B.
fn compact(count: u64) -> String {
    match count {
        0..1_000 => count.to_string(),
        1_000..999_950 => format!("{:.1}k", count as f64 / 1e3),
        999_950..999_995_000 => format!("{:.2}M", count as f64 / 1e6),
        _ => format!("{:.2}B", count as f64 / 1e9),
    }
}

/// At most one decimal, like the desktop's rates: 42, 42.3.
fn one_decimal(value: f64) -> String {
    let tenths = (value.max(0.0) * 10.0).round() as u64;
    if tenths.is_multiple_of(10) {
        (tenths / 10).to_string()
    } else {
        format!("{}.{}", tenths / 10, tenths % 10)
    }
}

// --- drawing --------------------------------------------------------------------------------

fn fill(cx: &mut Cx2d, item: &WidgetRef, row: &Row) {
    match row {
        Row::Hello {
            headline,
            line,
            muted,
        } => {
            let title = item.label(ids!(headline));
            set_label(cx, &title, headline);
            let ink = rgb(if *muted { 0x6E6E6E } else { 0x1F1F1F });
            title.apply_over(cx, live! { draw_text: { color: (ink) } });
            set_label(cx, &item.label(ids!(line)), line);
            item.view(ids!(line_box)).set_visible(cx, !line.is_empty());
        }
        Row::Section { title, count, note } => {
            set_label(cx, &item.label(ids!(title)), title);
            set_label(cx, &item.label(ids!(count)), count);
            set_label(cx, &item.label(ids!(note)), note);
        }
        Row::Agent {
            id,
            name,
            plan,
            status,
            tone,
        } => {
            fill_agent_mark(cx, &item.view(ids!(mark)), id);
            set_label(cx, &item.label(ids!(name)), name);
            item.view(ids!(plan)).set_visible(cx, !plan.is_empty());
            set_label(cx, &item.label(ids!(plan.text)), plan);
            set_label(cx, &item.label(ids!(status)), status);
            let dot = rgb(tone.color());
            item.view(ids!(dot))
                .apply_over(cx, live! { draw_bg: { color: (dot) } });
        }
        Row::Head { title, detail } => {
            set_label(cx, &item.label(ids!(title)), title);
            set_label(cx, &item.label(ids!(detail)), detail);
        }
        Row::Window(window) => fill_window(cx, item, window),
        Row::Meter { share, color } => {
            let (share, color) = (*share, rgb(*color));
            item.view(ids!(bar))
                .apply_over(cx, live! { draw_bg: { share: (share), color: (color) } });
        }
        Row::Tiles(left, right) => {
            fill_tile(cx, &item.view(ids!(left)), left);
            let view = item.view(ids!(right));
            view.set_visible(cx, right.is_some());
            item.view(ids!(filler)).set_visible(cx, right.is_none());
            if let Some(right) = right {
                fill_tile(cx, &view, right);
            }
        }
        Row::Speed { value, sub, hint } => {
            set_label(cx, &item.label(ids!(value)), value);
            set_label(cx, &item.label(ids!(unit)), tr!("tok/s", "tok/s"));
            set_label(cx, &item.label(ids!(sub)), sub);
            set_label(cx, &item.label(ids!(hint)), hint);
        }
        Row::Meta(text) | Row::Note(text) => set_label(cx, &item.label(ids!(text)), text),
        Row::AllLimits => set_label(
            cx,
            &item.label(ids!(text)),
            tr!("所有智能体的额度", "Every agent's limits"),
        ),
        Row::End | Row::Tail => {}
    }
}

fn fill_window(cx: &mut Cx2d, item: &WidgetRef, window: &Window) {
    let divider = if window.divider { 1.0 } else { 0.0 };
    item.apply_over(cx, live! { draw_bg: { divider: (divider) } });
    set_label(cx, &item.label(ids!(label)), &window.label);
    item.view(ids!(reached))
        .set_visible(cx, window.phase == Phase::Reached);
    set_label(
        cx,
        &item.label(ids!(reached.text)),
        tr!("已达上限", "Limit reached"),
    );
    item.view(ids!(turned))
        .set_visible(cx, window.phase == Phase::Turned);
    set_label(cx, &item.label(ids!(turned.text)), tr!("已重置", "Reset"));
    let percent = item.label(ids!(percent));
    set_label(cx, &percent, &window.percent);
    let ink = rgb(window.level.ink());
    percent.apply_over(cx, live! { draw_text: { color: (ink) } });
    let (share, bar) = (window.share, rgb(window.level.bar()));
    item.view(ids!(bar))
        .apply_over(cx, live! { draw_bg: { share: (share), color: (bar) } });
    set_label(cx, &item.label(ids!(reset)), &window.reset);
    item.view(ids!(reset_box))
        .set_visible(cx, !window.reset.is_empty());
    set_label(cx, &item.label(ids!(detail)), &window.detail);
    item.view(ids!(detail_box))
        .set_visible(cx, !window.detail.is_empty());
}

fn fill_tile(cx: &mut Cx2d, view: &ViewRef, tile: &Tile) {
    set_label(cx, &view.label(ids!(label)), &tile.label);
    set_label(cx, &view.label(ids!(value)), &tile.value);
    set_label(cx, &view.label(ids!(sub)), &tile.sub);
    view.view(ids!(sub_box))
        .set_visible(cx, !tile.sub.is_empty());
}

#[cfg(test)]
mod tests {
    use arco_mobile_core::{
        hosts::HostRecord,
        net::NetEvent,
        pairing::HostOrigin,
        proto::{
            AgentAuth, AgentCapabilities, AgentKind, OutputSpeed,
            rpc::{AgentsResult, AppInfo},
        },
        rpc::Reply,
    };

    use super::*;
    use crate::state::Active;

    const NOW: i64 = 1_765_900_800_000; // 2025-12-16 16:00 UTC, a Tuesday

    fn agent(id: &str, limits: Vec<RateLimit>) -> AgentInfo {
        AgentInfo {
            id: id.into(),
            name: id.into(),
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
            capabilities: AgentCapabilities::default(),
            error: None,
            rate_limits: limits,
            rate_limits_updated_at: None,
            rate_limits_source: None,
            rate_limits_external: false,
        }
    }

    fn limit(label: &str, used_percent: f64, resets_at: Option<i64>) -> RateLimit {
        RateLimit {
            label: label.into(),
            used_percent,
            resets_at,
            detail: None,
        }
    }

    /// A phone screen at [`NOW`] in UTC.
    fn frame() -> Frame {
        Frame {
            now: NOW,
            offset: 0,
            width: FALLBACK_WIDTH,
        }
    }

    /// The app connected to a host, with the agents list answered when `agents` is given.
    fn connected(agents: Option<Vec<AgentInfo>>) -> AppState {
        let mut session = Session::new("device");
        session.on_net(NetEvent::Ready {
            info: AppInfo {
                relay_actions_v1: false,
                version: "1.1.5".into(),
                protocol_version: 1,
                platform: "windows".into(),
                hostname: "desk".into(),
                home_dir: "C:/Users/me".into(),
                data_dir: "C:/Users/me/.arco".into(),
                remote_client: true,
            },
            device_id: None,
        });
        let outbox = session.take_outbox();
        if let Some(agents) = agents {
            let id = outbox
                .iter()
                .find(|outgoing| outgoing.method == "agents.list")
                .unwrap()
                .id;
            session.on_net(NetEvent::Reply {
                id,
                result: Ok(Reply::Agents(AgentsResult { agents })),
            });
        }
        let record = HostRecord {
            id: "host".into(),
            origin: HostOrigin::parse("https://desk.example.test").unwrap(),
            relay: None,
            label: "desk".into(),
            device_name: "Phone".into(),
            device_id: "d".repeat(32),
            paired_at: 1,
            last_connected_at: None,
        };
        AppState {
            active: Some(Active { record, session }),
            ..Default::default()
        }
    }

    fn hello(rows: &[Row]) -> (&str, &str, bool) {
        match &rows[0] {
            Row::Hello {
                headline,
                line,
                muted,
            } => (headline, line, *muted),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn window_labels_read_like_people_say_them() {
        let codex = agent("codex", Vec::new());
        let cases = [
            ("five_hour", "5 小时"),
            ("seven_day", "7 天"),
            ("seven_day_opus", "7 天 · Opus"),
            ("weekly", "7 天"),
            ("codex (5h)", "5 小时"),
            ("Codex (7d)", "7 天"),
            ("Gemini Models (7d)", "Gemini Models · 7 天"),
            ("30m", "30 分钟"),
            ("2-week", "2 周"),
            ("Monthly", "每月"),
            // Unknown labels stay as the agent wrote them.
            ("overage", "overage"),
            ("Requests (team)", "Requests (team)"),
            ("", ""),
        ];
        for (label, expected) in cases {
            assert_eq!(window_label(label, &codex.id, &codex.name), expected, "{label}");
        }
    }

    #[test]
    fn times_count_down_and_read_in_local_time() {
        assert_eq!(countdown(1), "1 分钟");
        assert_eq!(countdown(5 * MINUTE), "5 分钟");
        assert_eq!(
            countdown(2 * 60 * MINUTE + 13 * MINUTE + 30_000),
            "2 小时 14 分"
        );
        assert_eq!(countdown(DAY + 3 * 60 * MINUTE), "1 天 3 小时");
        assert_eq!(moment(NOW, 0), "12月16日 周二 16:00");
        // Singapore time, eight hours ahead, is already Wednesday.
        let offset = 8 * 60 * MINUTE;
        assert_eq!(moment(NOW + 9 * 60 * MINUTE, offset), "12月17日 周三 09:00");
        assert_eq!(clock(NOW + 5 * MINUTE, 0), "16:05");
        assert_eq!(month_day(0), (1, 1));
        assert_eq!(month_day(-1), (12, 31));
        assert_eq!(
            reset_text(NOW + 90 * MINUTE, NOW, 0),
            "1 小时 30 分后重置 · 12月16日 周二 17:30"
        );
        assert_eq!(
            reset_text(NOW - MINUTE, NOW, 0),
            "已于 12月16日 周二 15:59 重置"
        );
    }

    #[test]
    fn counts_and_rates_are_short() {
        assert_eq!(compact(980), "980");
        assert_eq!(compact(14_200), "14.2k");
        assert_eq!(compact(999_949), "999.9k");
        assert_eq!(compact(999_950), "1.00M");
        assert_eq!(compact(1_250_000), "1.25M");
        assert_eq!(compact(3_100_000_000), "3.10B");
        assert_eq!(one_decimal(42.04), "42");
        assert_eq!(one_decimal(42.26), "42.3");
        assert_eq!(one_decimal(-3.0), "0");
    }

    #[test]
    fn windows_show_their_share_state_and_reset() {
        let codex = agent("codex", Vec::new());
        let open = window(
            &limit("five_hour", 42.4, Some(NOW + 90 * MINUTE)),
            &codex.id,
            &codex.name,
            frame(),
            false,
        );
        assert_eq!(open.label, "5 小时");
        assert_eq!(open.percent, "已用 42%");
        assert_eq!(open.phase, Phase::Open);
        assert_eq!(open.level, Level::Low);
        assert!((open.share - 0.42).abs() < 1e-9);
        assert_eq!(open.reset, "1 小时 30 分后重置 · 12月16日 周二 17:30");
        let full = window(
            &limit("weekly", 100.0, Some(NOW + DAY)),
            &codex.id,
            &codex.name,
            frame(),
            true,
        );
        assert_eq!((full.phase, full.level), (Phase::Reached, Level::Full));
        assert!(full.divider);
        let turned = window(
            &limit("weekly", 100.0, Some(NOW - 1)),
            &codex.id,
            &codex.name,
            frame(),
            false,
        );
        assert_eq!(turned.phase, Phase::Turned);
        let tiny = window(&limit("weekly", 0.4, None), &codex.id, &codex.name, frame(), false);
        assert!(tiny.share.abs() < 1e-9);
        assert_eq!(tiny.reset, "");
        let sliver = window(&limit("weekly", 1.0, None), &codex.id, &codex.name, frame(), false);
        assert!((sliver.share - 0.02).abs() < 1e-9);
        assert_eq!(Level::of(69), Level::Low);
        assert_eq!(Level::of(70), Level::High);
        assert_eq!(Level::of(90), Level::Full);
        // Beside its tag, a long label is cut on a narrow phone and whole on a wide screen.
        let gemini = limit("Gemini Models (7d)", 100.0, Some(NOW + DAY));
        let narrow = window(&gemini, &codex.id, &codex.name, frame(), false);
        assert!(narrow.label.ends_with('…'), "{}", narrow.label);
        let wide = Frame {
            width: 600.0,
            ..frame()
        };
        assert_eq!(
            window(&gemini, &codex.id, &codex.name, wide, false).label,
            "Gemini Models · 7 天"
        );
    }

    #[test]
    fn the_greeting_names_the_fullest_window_that_has_not_reset() {
        let claude = agent(
            "claude",
            vec![
                limit("five_hour", 30.0, Some(NOW + 60 * MINUTE)),
                // Read before it reset: no longer the fullest.
                limit("seven_day", 95.0, Some(NOW - MINUTE)),
            ],
        );
        let codex = agent("codex", vec![limit("codex (7d)", 64.0, Some(NOW + DAY))]);
        let agents = [&claude, &codex];
        let (agent, window) = fullest(&agents, NOW).unwrap();
        assert_eq!(
            (agent.id.as_str(), window.label.as_str()),
            ("codex", "codex (7d)")
        );
        let state = connected(Some(vec![claude.clone(), codex.clone()]));
        let rows = usage_rows(&state, frame());
        let (headline, line, muted) = hello(&rows);
        assert_eq!(headline, "codex 已用 64%");
        assert_eq!(line, "7 天 · 1 天 0 小时后重置");
        assert!(!muted);
    }

    #[test]
    fn every_installed_agent_gets_a_card_those_with_readings_first() {
        let mut idle = agent("acp", Vec::new());
        idle.auth.state = AuthState::Required;
        let mut missing = agent("gone", vec![limit("five_hour", 10.0, None)]);
        missing.installed = false;
        let mut claude = agent("claude", vec![limit("five_hour", 91.0, None)]);
        claude.auth.account = Some("Max".into());
        claude.rate_limits_updated_at = Some(NOW - 5 * MINUTE);
        claude.rate_limits_external = true;
        claude.rate_limits_source = Some("Team feed".into());
        let state = connected(Some(vec![idle, missing, claude]));
        let rows = usage_rows(&state, frame());
        let cards: Vec<&str> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Agent { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(cards, ["claude", "acp"]);
        assert!(rows.iter().any(|row| matches!(row,
            Row::Agent { plan, status, tone: Tone::Good, .. } if plan == "Max" && status == "已登录")));
        assert!(rows.iter().any(|row| matches!(row,
            Row::Agent { status, tone: Tone::Warn, .. } if status.starts_with("需要登录"))));
        assert!(rows.iter().any(|row| matches!(row,
            Row::Meta(text) if text.ends_with("外部数据源：Team feed"))));
        assert!(rows.iter().any(|row| matches!(row,
            Row::Meta(text) if text == "还没有读到额度。")));
        // Each card closes, so the next one starts on its own.
        let ends = rows.iter().filter(|row| **row == Row::End).count();
        assert_eq!(ends, 2);
        assert!(matches!(&rows[1], Row::Section { count, .. } if count == "2"));
    }

    #[test]
    fn the_source_says_where_readings_came_from() {
        let mut codex = agent("codex", vec![limit("codex (5h)", 1.0, None)]);
        assert_eq!(
            source_text(&codex, true),
            "这个会话里的实时数据 · 由 codex 上报"
        );
        codex.auth.provider = Some("magpie".into());
        assert_eq!(
            source_text(&codex, false),
            "由 codex 上报 · 经由 magpie 路由，只反映本机登录的账号"
        );
        codex.rate_limits_external = true;
        assert_eq!(source_text(&codex, false), "外部数据源");
        codex.error = Some("Disabled".into());
        assert_eq!(sign_in(&codex), ("已登录 · Disabled".to_owned(), Tone::Bad));
    }

    #[test]
    fn offline_says_so_instead_of_waiting() {
        let mut state = connected(None);
        let session = state.session_mut().unwrap();
        session.agents = vec![agent("codex", vec![limit("codex (5h)", 50.0, None)])];
        session.on_net(NetEvent::Offline {
            reason: "connection refused".into(),
            retry_in: std::time::Duration::from_secs(1),
        });
        let rows = usage_rows(&state, frame());
        let (headline, line, muted) = hello(&rows);
        assert_eq!(headline, "电脑离线");
        assert!(line.starts_with("connection refused\n下面是断开前读到的数据"));
        assert!(muted);
        // What was read before still shows.
        assert!(rows.iter().any(|row| matches!(row, Row::Window(_))));
        // A host with nothing read yet says what will happen, not that it is reading.
        let mut state = connected(None);
        state.session_mut().unwrap().on_net(NetEvent::Offline {
            reason: "gone".into(),
            retry_in: std::time::Duration::from_secs(1),
        });
        let rows = usage_rows(&state, frame());
        assert_eq!(hello(&rows).1, "gone\n连上电脑后会显示用量。");
        assert_eq!(rows.len(), 1);
    }

    #[test]
    fn a_connected_host_reads_its_agents_once() {
        let state = connected(None);
        assert_eq!(hello(&usage_rows(&state, frame())).0, "正在读取智能体…");
        let state = connected(Some(Vec::new()));
        assert_eq!(
            hello(&usage_rows(&state, frame())).0,
            "电脑上没有可用的智能体"
        );
        let state = connected(Some(vec![agent("codex", Vec::new())]));
        assert_eq!(hello(&usage_rows(&state, frame())).0, "还没有额度数据");
        let turned = agent("codex", vec![limit("codex (5h)", 80.0, Some(NOW - 1))]);
        let state = connected(Some(vec![turned]));
        assert_eq!(hello(&usage_rows(&state, frame())).0, "额度窗口都已重置");
    }

    #[test]
    fn the_conversation_shows_its_context_tokens_speed_and_live_limits() {
        let usage = ThreadUsage {
            last_turn: Some(TokenUsage {
                input: Some(14_200),
                cached_input: Some(9_800),
                output: Some(420),
                reasoning: Some(120),
                context_used: None,
                context_window: None,
            }),
            total: Some(TokenUsage {
                input: Some(1_250_000),
                cached_input: Some(900_000),
                output: Some(32_100),
                reasoning: None,
                context_used: None,
                context_window: Some(272_000),
            }),
            rate_limits: vec![limit("codex (5h)", 12.0, None)],
            output_speed: Some(OutputSpeed {
                tokens: 1_200,
                ms: 28_300,
                approximate: true,
                basis: None,
                elapsed_micros: None,
            }),
        };
        // Without a context count of its own, the last turn's input fills the context.
        assert_eq!(prompt_input::context_tokens(&usage), Some((14_200, 272_000)));
        let tiles = token_tiles(usage.total.as_ref(), usage.last_turn.as_ref());
        let shown: Vec<(&str, &str, &str)> = tiles
            .iter()
            .map(|tile| (tile.label.as_str(), tile.value.as_str(), tile.sub.as_str()))
            .collect();
        assert_eq!(
            shown,
            [
                ("输入", "1.25M", "最近一轮 14.2k"),
                ("输出", "32.1k", "最近一轮 420"),
                ("缓存命中率", "72%", "命中 900.0k"),
            ]
        );
        // Only the last turn known: its own figures, reasoning included.
        let last = token_tiles(None, usage.last_turn.as_ref());
        assert_eq!(last.len(), 4);
        assert_eq!((last[3].label.as_str(), last[3].sub.as_str()), ("推理", ""));

        let mut rows = Vec::new();
        speed_card(&mut rows, &usage);
        assert!(matches!(&rows[1],
            Row::Speed { value, sub, .. } if value == "≈42.4" && sub == "1.2k token，用时 28.3 秒"));

        let codex = agent("codex", vec![limit("codex (5h)", 40.0, None)]);
        let (limits, live) = prompt_input::conversation_limits(Some(&usage), Some(&codex));
        assert!(live);
        assert!((limits[0].used_percent - 12.0).abs() < f64::EPSILON);
        // The external feed wins over the conversation's copy, as on the desktop.
        let mut external = codex.clone();
        external.rate_limits_external = true;
        let (limits, live) = prompt_input::conversation_limits(Some(&usage), Some(&external));
        assert!(!live);
        assert!((limits[0].used_percent - 40.0).abs() < f64::EPSILON);
    }

    /// A conversation whose agent the computer does not list still shows the limits it
    /// reported, like the tray; without any it says why there are none.
    #[test]
    fn an_unlisted_agent_shows_the_limits_its_conversation_reported() {
        let usage = ThreadUsage {
            rate_limits: vec![limit("five_hour", 30.0, None)],
            ..Default::default()
        };
        let mut rows = Vec::new();
        unlisted_limits(&mut rows, &usage, "fake", frame());
        assert!(matches!(&rows[0], Row::Head { title, .. } if title == "fake"));
        assert!(matches!(&rows[1], Row::Window(window) if window.percent == "已用 30%"));
        let mut rows = Vec::new();
        unlisted_limits(&mut rows, &ThreadUsage::default(), "fake", frame());
        assert!(matches!(&rows[..], [Row::Note(text)] if text.contains("没有列出")));
    }

    #[test]
    fn the_conversation_page_follows_the_open_thread() {
        let mut state = connected(Some(vec![agent("fake", Vec::new())]));
        assert!(matches!(&thread_rows(&state, frame())[..],
            [Row::Note(text)] if text == "这个会话已关闭。"));
        let session = state.session_mut().unwrap();
        session.open_thread("fake:a");
        session.take_outbox();
        let rows = thread_rows(&state, frame());
        assert!(
            rows.iter()
                .any(|row| matches!(row, Row::Note(text) if text == "正在读取会话…"))
        );
        assert!(rows.iter().any(|row| matches!(row, Row::AllLimits)));
        // Offline, the page says so and nothing reads as still loading.
        state.session_mut().unwrap().on_net(NetEvent::Offline {
            reason: "gone".into(),
            retry_in: std::time::Duration::from_secs(1),
        });
        let rows = thread_rows(&state, frame());
        assert_eq!(hello(&rows).0, "电脑离线");
        assert!(
            !rows
                .iter()
                .any(|row| matches!(row, Row::Note(text) if text == "正在读取会话…"))
        );
    }
}
