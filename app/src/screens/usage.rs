//! Usage, laid out like Kettu's usage page and its conversation info. The page of every agent has
//! the day at a glance, a ring for each rate limit window with when it resets, and what the
//! computer counted in tokens: over time, by model, project and agent, and by day of the last
//! year. The page of the open conversation has its context, tokens, output speed and limits.
//!
//! The limits come with the agents of `agents.list`, kept current by the host's agent events;
//! refresh is `agents.refresh`. The tokens are `usage.summary`, see `usage_tokens`.
//!
//! The rows are built again only when the app, the session's controls (not streamed text), what
//! the user points at or the minute changed, the minute for the relative times; a row is filled
//! only when it is new on screen or the rows were built again.

use arco_mobile_core::{
    now_ms,
    proto::{
        AgentInfo, AuthState, ConfigCategory, OutputSpeedBasis, RateLimit, ThreadUsage, TokenUsage,
    },
    session::{Link, OpenThread, Session},
    tr, trf,
    usage::Period,
};
use makepad_widgets::*;

use super::{
    usage_text::{
        MINUTE, clock, compact, countdown, day_name, fullest, one_decimal, percent, used_up_in,
        weekday_name, window_label,
    },
    usage_tokens::{self, By, Mark, Part, by_name, period_name},
};
use crate::{
    kit::{
        agent_mark::AgentMarkWidgetRefExt,
        charts::{Bars, DayGridWidgetRefExt, Days, UsageChartWidgetRefExt},
    },
    plan_limits,
    prefs::Pref,
    screens::{hosts::rgb, threads::local_offset_ms},
    state::{AppAction, AppState},
    style::{self, set_label},
    text,
    workbench::WorkAction,
};

live_design! {
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;
    use crate::kit::agent_mark::*;
    use crate::kit::charts::*;
    use crate::screens::threads::*;

    // A card made of list rows, so it holds any number of windows: the top row rounds the top,
    // `UsageEnd` the bottom. `divider` draws a hairline between two rows of a card.
    CardTop = <GroupRow> {
        margin: {top: 0}
        align: {y: 0.0}
        draw_bg: {
            last: 0.0
            instance divider: 0.0
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size;
                let px = self.px_size(p);
                let above = self.corner * 3.0 * (1.0 - self.first);
                let below = self.corner * 3.0 * (1.0 - self.last);
                let edge = self.shape(p + vec2(0.0, above), size + vec2(0.0, above + below), self.corner);
                let part = step(p.y, px) * step(self.inset, p.x) * self.divider * self.line.w;
                let a = clamp(0.5 - edge / px, 0.0, 1.0) * self.color.w;
                return vec4(mix(self.color.xyz, self.line.xyz, part) * a, a);
            }
        }
    }

    CardMiddle = <CardTop> { draw_bg: { first: 0.0 } }

    UsageText = <Label> {
        width: Fill
        padding: 0
        draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS), line_spacing: 1.32 } }
    }

    // The fullest window, or why there is none.
    UsageHello = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 3
        padding: {left: 20, right: 20, top: 2, bottom: 2}
        headline = <ArcoText> { width: Fill, draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_TITLE) } } }
        line_box = <View> {
            width: Fill, height: Fit
            line = <UsageText> { draw_text: { text_style: { font_size: (ARCO_SIZE_SUB) } } }
        }
    }

    UsageSection = <View> {
        width: Fill, height: Fit
        padding: {left: 32, right: 32, top: 16, bottom: 7}
        spacing: 6
        align: {y: 0.5}
        title = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SECTION) } }
        }
        count = <Label> {
            padding: 0
            draw_text: { color: (ARCO_FAINT), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SECTION) } }
        }
        <View> { width: Fill, height: 1 }
        note = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_META) } }
        }
    }

    // The top of an agent's card: its mark, name and plan, with the sign-in under the name.
    UsageAgent = <CardTop> {
        padding: {left: 14, right: 16, top: 13, bottom: 8}
        spacing: 11
        align: {y: 0.5}
        mark = <AgentMark> { width: 34, height: 34 }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 1
            name = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_BODY) } } }
            status_box = <View> {
                width: Fill, height: Fit
                spacing: 6
                align: {y: 0.5}
                dot = <Dot> { width: 7, height: 7 }
                status = <UsageText> {}
            }
        }
        plan = <Tag> {}
    }

    // The top of another card: what it shows, and a note on the right.
    UsageHead = <CardTop> {
        padding: {left: 16, right: 16, top: 14, bottom: 6}
        spacing: 8
        align: {y: 0.5}
        title = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_BODY) } } }
        detail = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } }
        }
    }

    // One rate limit window: how much of it is used around the share, and beside it when it
    // resets and how long that is, or how soon it is used up at this pace.
    UsageGauge = <View> {
        width: Fill, height: Fit
        spacing: 9
        align: {y: 0.5}
        <View> {
            width: 54, height: 54
            flow: Overlay
            align: {x: 0.5, y: 0.5}
            ring = <LimitRing> { width: 54, height: 54, draw_bg: { stroke: 5.3, track: 0.15 } }
            share = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT), text_style: <ArcoStrong> { font_size: 10.5 } }
            }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 2
            label = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_SUB) } } }
            when = <UsageText> { draw_text: { text_style: { font_size: (ARCO_SIZE_META) } } }
            rest = <UsageText> { draw_text: { text_style: { font_size: (ARCO_SIZE_META) } } }
        }
    }

    UsageGauges = <CardMiddle> {
        padding: {left: 16, right: 6, top: 5, bottom: 4}
        spacing: 6
        left = <UsageGauge> {}
        right = <UsageGauge> {}
        // Keeps the last of an odd number at half the width.
        filler = <View> { visible: false, width: Fill, height: 1 }
    }

    // An agent without readings: one line.
    UsageQuiet = <GroupRow> {
        padding: {left: 14, right: 16, top: 9, bottom: 9}
        spacing: 11
        draw_bg: { inset: 55.0 }
        mark = <AgentMark> { width: 30, height: 30 }
        name = <LineText> {}
        dot = <Dot> { width: 7, height: 7 }
        status = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } }
        }
    }

    // The page's answer to "how much, and how much is left", side by side.
    GlanceTile = <GroupCard> {
        padding: {left: 16, right: 12, top: 13, bottom: 13}
        spacing: 3
        label = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: { font_size: (ARCO_SIZE_FACTS) } } }
        <View> {
            width: Fill, height: Fit
            spacing: 4
            align: {y: 1.0}
            value = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT), text_style: <ArcoStrong> { font_size: 18.0 } }
            }
            unit = <Label> {
                padding: {bottom: 3}
                draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } }
            }
        }
        note = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: { font_size: (ARCO_SIZE_META) } } }
    }

    UsageGlance = <View> {
        width: Fill, height: Fit
        padding: {left: 16, right: 16, top: 2, bottom: 2}
        spacing: 11
        left = <GlanceTile> {}
        right = <GlanceTile> {}
    }

    // The heading over the limits, and whether they read as used or as left.
    LimitsHead = <View> {
        width: Fill, height: Fit
        padding: {left: 32, right: 16, top: 14, bottom: 8}
        spacing: 6
        align: {y: 0.5}
        title = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SECTION) } }
        }
        note = <Label> {
            padding: 0
            draw_text: { color: (ARCO_FAINT), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_META) } }
        }
        <View> { width: Fill, height: 1 }
        <SegmentTrack> {
            width: 128
            used_tab = <SegmentButton> { height: 27, draw_text: { text_style: { font_size: (ARCO_SIZE_META) } } }
            left_tab = <SegmentButton> { height: 27, draw_text: { text_style: { font_size: (ARCO_SIZE_META) } } }
        }
    }

    UsagePeriods = <View> {
        width: Fill, height: Fit
        padding: {left: 16, right: 16, top: 1, bottom: 11}
        <SegmentTrack> {
            tab0 = <SegmentButton> {}
            tab1 = <SegmentButton> {}
            tab2 = <SegmentButton> {}
            tab3 = <SegmentButton> {}
        }
    }

    // The top of the card over time: what is counted, the sum and what it compares with.
    UsageFigure = <CardTop> {
        flow: Down, spacing: 1
        padding: {left: 16, right: 16, top: 15, bottom: 9}
        caption = <UsageText> {}
        <View> {
            width: Fill, height: Fit
            spacing: 6
            align: {y: 1.0}
            value = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT), text_style: <ArcoStrong> { font_size: 23.25 } }
            }
            unit = <Label> {
                padding: {bottom: 4}
                draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB) } }
            }
        }
        note = <UsageText> {}
    }

    UsageBars = <CardMiddle> {
        padding: {left: 16, right: 6, top: 2, bottom: 6}
        chart = <UsageChart> {}
    }

    LegendItem = <View> {
        width: Fit, height: Fit
        spacing: 5
        margin: {right: 14, bottom: 5}
        align: {y: 0.5}
        dot = <Dot> {}
        name = <Label> {
            padding: 0
            draw_text: { color: (ARCO_TEXT2), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } }
        }
        value = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } }
        }
    }

    UsageLegend = <CardMiddle> {
        flow: RightWrap, spacing: 0
        padding: {left: 16, right: 6, top: 0, bottom: 5}
        item0 = <LegendItem> {}
        item1 = <LegendItem> {}
        item2 = <LegendItem> {}
        item3 = <LegendItem> {}
        item4 = <LegendItem> {}
        item5 = <LegendItem> {}
    }

    // The first count of a computer takes a while.
    UsageReading = <CardMiddle> {
        flow: Down, spacing: 6
        padding: {left: 16, right: 16, top: 0, bottom: 10}
        text = <UsageText> { draw_text: { text_style: { font_size: (ARCO_SIZE_META) } } }
        bar = <ShareBar> { height: 4 }
    }

    UsageSplits = <CardTop> {
        padding: {left: 14, right: 14, top: 13, bottom: 4}
        <SegmentTrack> {
            split0 = <SegmentButton> { height: 31 }
            split1 = <SegmentButton> { height: 31 }
            split2 = <SegmentButton> { height: 31 }
        }
    }

    // One share: what took it, how much, and how it compares with the largest.
    UsagePart = <CardMiddle> {
        padding: {left: 14, right: 16, top: 10, bottom: 10}
        spacing: 11
        align: {y: 0.5}
        draw_bg: { inset: 55.0 }
        <View> {
            width: 30, height: 30
            flow: Overlay
            align: {x: 0.5, y: 0.5}
            mark_box = <View> {
                width: Fit, height: Fit
                mark = <AgentMark> { width: 30, height: 30 }
            }
            folder = <SymbolTile> {
                visible: false
                draw_bg: { color: (ARCO_FOLDER) }
                icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/folder.svg") } }
            }
            others = <SymbolTile> {
                visible: false
                draw_bg: { color: (ARCO_FILL) }
                icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/more.svg"), color: (ARCO_ICON) } }
            }
        }
        <View> {
            width: Fill, height: Fit
            flow: Down, spacing: 6
            <View> {
                width: Fill, height: Fit
                spacing: 8
                align: {y: 0.5}
                name = <LineText> { draw_text: { text_style: { font_size: (ARCO_SIZE_PILL) } } }
                value = <Label> {
                    padding: 0
                    draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_FACTS) } }
                }
                percent = <Label> {
                    width: 38
                    align: {x: 1.0}
                    padding: 0
                    draw_text: { color: (ARCO_TEXT), text_style: <ArcoStrong> { font_size: (ARCO_SIZE_SUB) } }
                }
            }
            bar = <ShareBar> { height: 4 }
        }
    }

    UsageDays = <CardMiddle> {
        padding: {left: 16, right: 16, top: 5, bottom: 9}
        days = <DayGrid> {}
    }

    UsageFact = <View> {
        width: Fill, height: Fit
        flow: Down, spacing: 2
        value = <LineText> { draw_text: { text_style: <ArcoStrong> { font_size: (ARCO_SIZE_PILL) } } }
        label = <LineText> { draw_text: { color: (ARCO_MUTED), text_style: { font_size: (ARCO_SIZE_TAG) } } }
    }

    UsageFacts = <CardMiddle> {
        padding: {left: 16, right: 10, top: 3, bottom: 1}
        spacing: 6
        fact0 = <UsageFact> {}
        fact1 = <UsageFact> {}
        fact2 = <UsageFact> {}
        fact3 = <UsageFact> {}
    }

    // A computer whose Arco cannot count yet.
    UsageMissing = <View> {
        width: Fill, height: Fit
        padding: {left: 16, right: 16, top: 0, bottom: 8}
        <GroupCard> {
            flow: Right
            padding: {left: 14, right: 16, top: 14, bottom: 15}
            spacing: 13
            <SymbolTile> {
                width: 38, height: 38
                draw_bg: { color: (ARCO_BLUE), corner: 11.0 }
                icon = {
                    icon_walk: { width: 23, height: 23 }
                    draw_icon: { svg_file: dep("crate://self/resources/icons/tab-usage-on.svg") }
                }
            }
            <View> {
                width: Fill, height: Fit
                flow: Down, spacing: 3
                title = <StrongText> { width: Fill }
                text = <UsageText> { draw_text: { text_style: { font_size: (ARCO_SIZE_SUB) } } }
            }
        }
    }

    // The context in use.
    UsageMeter = <CardMiddle> {
        padding: {left: 16, right: 16, top: 4, bottom: 6}
        bar = <ShareBar> { height: 8 }
    }

    // What, how much, and the last turn under it.
    UsageTile = <SmoothView> {
        width: Fill, height: Fit
        flow: Down, spacing: 2
        padding: {left: 13, right: 12, top: 10, bottom: 11}
        draw_bg: { color: (ARCO_FILL), corner: (ARCO_CORNER_FIELD) }
        label = <Label> {
            padding: 0
            draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_META) } }
        }
        value = <Label> {
            padding: 0
            draw_text: { color: (ARCO_TEXT), text_style: <ArcoStrong> { font_size: 14.25 } }
        }
        sub_box = <View> {
            width: Fit, height: Fit
            sub = <Label> {
                padding: 0
                draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_TAG) } }
            }
        }
    }

    UsageTiles = <CardMiddle> {
        padding: {left: 14, right: 14, top: 4, bottom: 6}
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
                draw_text: { color: (ARCO_TEXT), text_style: <ArcoStrong> { font_size: 21.0 } }
            }
            unit = <Label> {
                padding: {bottom: 4}
                draw_text: { color: (ARCO_MUTED), text_style: <ArcoRegular> { font_size: (ARCO_SIZE_SUB) } }
            }
        }
        sub = <UsageText> {}
        hint = <UsageText> { draw_text: { text_style: { font_size: (ARCO_SIZE_META) } } }
    }

    // Small print inside a card: when and where the readings came from.
    UsageMeta = <CardMiddle> {
        padding: {left: 16, right: 16, top: 0, bottom: 0}
        text = <UsageText> { draw_text: { text_style: { font_size: (ARCO_SIZE_META) } } }
    }

    // The bottom of a card, and the gap to the next one.
    UsageEnd = <View> {
        width: Fill, height: Fit
        padding: {bottom: 12}
        <CardMiddle> {
            height: 14
            padding: 0
            draw_bg: { last: 1.0 }
        }
    }

    UsageNote = <View> {
        width: Fill, height: Fit
        padding: {left: 32, right: 32, top: 6, bottom: 6}
        text = <MutedText> { width: Fill }
    }

    // Opens every agent's limits, from the conversation's usage.
    UsageLink = <TapGroupRow> {
        padding: {left: 16, right: 12, top: 13, bottom: 13}
        text = <LineText> {}
        <ChevronMark> {}
    }

    // Room for the last cards above the dock when the page is its tab.
    UsageTail = <View> { width: Fill, height: 100 }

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
            scroll_bar: { bar_size: 0.0 }
            Hello = <UsageHello> {}
            Section = <UsageSection> {}
            Agent = <UsageAgent> {}
            Head = <UsageHead> {}
            Glance = <UsageGlance> {}
            Limits = <LimitsHead> {}
            Gauges = <UsageGauges> {}
            Quiet = <UsageQuiet> {}
            Periods = <UsagePeriods> {}
            Figure = <UsageFigure> {}
            Bars = <UsageBars> {}
            Legend = <UsageLegend> {}
            Reading = <UsageReading> {}
            Splits = <UsageSplits> {}
            Part = <UsagePart> {}
            Days = <UsageDays> {}
            Facts = <UsageFacts> {}
            Missing = <UsageMissing> {}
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

/// The list's width before it was first drawn.
const FALLBACK_WIDTH: f64 = 360.0;

/// What the rows are built for: the time for the relative times, the phone's offset from UTC
/// for the clock times, and the list's width for how much of a window label fits.
#[derive(Debug, Clone, Copy)]
struct Frame {
    now: i64,
    offset: i64,
    width: f64,
    /// Limits read as what is left instead of what is used.
    left: bool,
    /// What is shown of the tokens.
    view: usage_tokens::View,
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
    /// Asks again while the computer still counts.
    #[rust]
    poll: Timer,
    /// The bar and the day the user points at.
    #[rust]
    bar: Option<usize>,
    #[rust]
    day: Option<usize>,
    /// The period whose bars were drawn last.
    #[rust]
    drawn: Option<Period>,
}

/// The computer reads a few hundred records in this time.
const POLL_SECONDS: f64 = 1.2;

impl Widget for UsageScreen {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        if self.tick.is_event(event).is_some() {
            self.tick = Timer::default();
            // A hidden screen rebuilds when it is drawn again.
            if self.view.visible {
                self.view.redraw(cx);
                self.ask_again(cx, scope);
            }
        }
        if self.poll.is_event(event).is_some() {
            self.poll = Timer::default();
            if self.view.visible {
                self.ask_again(cx, scope);
            }
        }
        self.view.handle_event(cx, event, scope);
        let Event::Actions(actions) = event else {
            return;
        };
        let list = self.portal_list(ids!(list));
        let mut intents = Vec::new();
        for (index, item) in list.items_with_actions(actions) {
            match self.rows.get(index) {
                Some(Row::Limits { .. }) => {
                    for (tab, left) in [(ids!(used_tab), false), (ids!(left_tab), true)] {
                        if item.button(tab).clicked(actions) {
                            intents.push(AppAction::Set(Pref::LimitsLeft(left)));
                        }
                    }
                }
                Some(Row::Periods(_)) => {
                    for (tab, period) in TABS.into_iter().zip(Period::ALL) {
                        if item.button(tab).clicked(actions) {
                            self.bar = None;
                            intents.push(AppAction::Work(WorkAction::UsagePeriod(period)));
                        }
                    }
                }
                Some(Row::Splits(_)) => {
                    for (tab, by) in SPLITS.into_iter().zip(By::ALL) {
                        if item.button(tab).clicked(actions) {
                            intents.push(AppAction::Work(WorkAction::UsageBy(by)));
                        }
                    }
                }
                Some(Row::Chart { .. }) => {
                    if let Some(bar) = item.usage_chart(ids!(chart)).focused(actions) {
                        self.bar = bar;
                        self.built = None;
                        self.view.redraw(cx);
                    }
                }
                Some(Row::Days { .. }) => {
                    if let Some(day) = item.day_grid(ids!(days)).focused(actions) {
                        self.day = day;
                        self.built = None;
                        self.view.redraw(cx);
                    }
                }
                _ => {}
            }
        }
        let all = super::tapped_rows(&list, actions)
            .iter()
            .any(|(index, _)| matches!(self.rows.get(*index), Some(Row::AllLimits)));
        if all {
            intents.push(AppAction::Work(WorkAction::OpenUsage));
        }
        for intent in intents {
            cx.widget_action(self.widget_uid(), &scope.path, intent);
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

const TABS: [&[LiveId]; 4] = [ids!(tab0), ids!(tab1), ids!(tab2), ids!(tab3)];
const SPLITS: [&[LiveId]; 3] = [ids!(split0), ids!(split1), ids!(split2)];

impl UsageScreen {
    /// What agents use goes on while the page is open.
    fn ask_again(&self, cx: &mut Cx, scope: &Scope) {
        if !self.thread {
            let action = AppAction::Work(WorkAction::PollUsage);
            cx.widget_action(self.widget_uid(), &scope.path, action);
        }
    }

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
        if self
            .drawn
            .is_some_and(|period| period != state.work.usage_period)
        {
            self.bar = None;
        }
        let frame = Frame {
            now,
            offset: local_offset_ms(now),
            width: if width > 0.0 { width } else { FALLBACK_WIDTH },
            left: state.work.prefs.limits_left,
            view: usage_tokens::View {
                period: state.work.usage_period,
                by: state.work.usage_by,
                bar: self.bar,
                day: self.day,
                anew: self.drawn != Some(state.work.usage_period),
            },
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
        if let Some(Row::Chart { .. }) = self
            .rows
            .iter()
            .find(|row| matches!(row, Row::Chart { .. }))
        {
            self.drawn = Some(state.work.usage_period);
        }
        let reading = session.is_some_and(|session| session.usage.reading.is_some());
        if reading && !self.thread && self.poll.is_empty() {
            self.poll = cx.start_timeout(POLL_SECONDS);
        }
        if self.tick.is_empty() {
            let wait = (MINUTE - now.rem_euclid(MINUTE)) as f64 / 1000.0;
            self.tick = cx.start_timeout(wait + 0.05);
        }
    }

    /// Fills a row only when it is new on screen or the rows were built again.
    fn draw_rows(&mut self, cx: &mut Cx2d, widget: &WidgetRef) {
        let list = widget.as_portal_list();
        super::keep_in_range(&list, self.rows.len());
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
pub(super) enum Level {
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
            Self::Low => crate::style::BLUE,
            Self::High => crate::style::ORANGE,
            Self::Full => crate::style::RED,
        }
    }

    fn ink(self) -> u32 {
        match self {
            Self::Low => crate::style::LABEL,
            Self::High => crate::style::ORANGE_INK,
            Self::Full => crate::style::RED_INK,
        }
    }
}

/// The color of the sign-in dot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Tone {
    Good,
    Warn,
    Bad,
    Quiet,
}

impl Tone {
    fn color(self) -> u32 {
        match self {
            Self::Good => crate::style::GREEN,
            Self::Warn => crate::style::ORANGE,
            Self::Bad => crate::style::RED,
            Self::Quiet => crate::style::GRAY,
        }
    }
}

/// Where a window stands now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Phase {
    Open,
    /// Used up until it resets.
    Reached,
    /// It reset after it was read, so nothing of it is used as far as anyone knows.
    Turned,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Gauge {
    label: String,
    /// "82%", used or left.
    text: String,
    /// How much of the ring is drawn.
    share: f64,
    level: Level,
    phase: Phase,
    when: String,
    rest: String,
    /// `rest` warns that the window will not last until it resets.
    short: bool,
}

/// One answer at the top of the page.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Glance {
    label: String,
    value: String,
    unit: String,
    note: String,
    level: Level,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct Tile {
    pub label: String,
    pub value: String,
    pub sub: String,
}

/// One row of the list, with its text ready.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Row {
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
    Glance(Option<Glance>, Option<Glance>),
    /// The heading over the limits, which read as left or as used.
    Limits {
        left: bool,
        /// When the readings were taken.
        note: String,
    },
    Gauges(Gauge, Option<Gauge>),
    /// An agent without readings.
    Quiet {
        id: String,
        name: String,
        status: String,
        tone: Tone,
        first: bool,
        last: bool,
    },
    Periods(Period),
    Figure {
        caption: String,
        value: String,
        note: String,
    },
    Chart {
        bars: Bars,
        focus: Option<usize>,
        /// Another period than before.
        anew: bool,
    },
    /// Color, name and amount of each agent.
    Legend(Vec<(Vec4, String, String)>),
    Reading {
        text: String,
        share: f64,
    },
    Splits(By),
    Part(Part),
    Days {
        days: Days,
        focus: Option<usize>,
    },
    /// Four labels with their values.
    Facts([(String, String); 4]),
    /// The computer's Arco cannot count tokens.
    Missing,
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
            Self::Glance(..) => live_id!(Glance),
            Self::Limits { .. } => live_id!(Limits),
            Self::Gauges(..) => live_id!(Gauges),
            Self::Quiet { .. } => live_id!(Quiet),
            Self::Periods(_) => live_id!(Periods),
            Self::Figure { .. } => live_id!(Figure),
            Self::Chart { .. } => live_id!(Bars),
            Self::Legend(_) => live_id!(Legend),
            Self::Reading { .. } => live_id!(Reading),
            Self::Splits(_) => live_id!(Splits),
            Self::Part(_) => live_id!(Part),
            Self::Days { .. } => live_id!(Days),
            Self::Facts(_) => live_id!(Facts),
            Self::Missing => live_id!(Missing),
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

/// The page of every agent: the answers at the top, the limits, the tokens, and the agents that
/// report no limits.
fn usage_rows(state: &AppState, frame: Frame) -> Vec<Row> {
    let Some(session) = state.session() else {
        return vec![Row::Note(
            tr!("没有连接电脑。", "No computer is connected.").to_owned(),
        )];
    };
    let installed = session.agents.iter().filter(|agent| agent.installed);
    let (read, quiet): (Vec<&AgentInfo>, Vec<&AgentInfo>) =
        installed.partition(|agent| !agent.rate_limits.is_empty());
    let mut rows = Vec::new();
    rows.extend(trouble(session, read.is_empty() && quiet.is_empty()));
    if rows.is_empty() {
        rows.extend(glance(session, &read, frame));
    }
    if !read.is_empty() {
        let times = read.iter().filter_map(|agent| agent.rate_limits_updated_at);
        let newest = times.max();
        rows.push(Row::Limits {
            left: frame.left,
            note: newest.map_or_else(String::new, updated),
        });
        for agent in &read {
            let source = source_note(agent, newest);
            agent_card(&mut rows, agent, &agent.rate_limits, source, frame);
        }
    }
    usage_tokens::token_rows(&mut rows, session, frame.view, frame.now, local_offset_ms);
    if !quiet.is_empty() {
        rows.push(Row::Section {
            title: if read.is_empty() {
                tr!("智能体", "Agents").to_owned()
            } else {
                tr!("没有额度信息的智能体", "Agents without limits").to_owned()
            },
            count: quiet.len().to_string(),
            note: String::new(),
        });
        let last = quiet.len() - 1;
        for (index, agent) in quiet.into_iter().enumerate() {
            let (status, tone) = sign_in(agent);
            rows.push(Row::Quiet {
                id: agent.id.clone(),
                name: agent.name.clone(),
                status: text::one_line(&status, 24),
                tone,
                first: index == 0,
                last: index == last,
            });
        }
    }
    rows.push(Row::Tail);
    rows
}

/// Why the page may be old or empty.
fn trouble(session: &Session, no_agents: bool) -> Option<Row> {
    if session.link() != &Link::Ready {
        return Some(offline(session.link(), !no_agents));
    }
    let headline = if !no_agents {
        return None;
    } else if session.loading_agents() {
        tr!("正在读取智能体…", "Reading the agents…")
    } else {
        tr!("电脑上没有可用的智能体", "No agents on this computer")
    };
    Some(Row::Hello {
        headline: headline.to_owned(),
        line: String::new(),
        muted: true,
    })
}

/// The tokens of today and the limit closest to its end.
fn glance(session: &Session, agents: &[&AgentInfo], frame: Frame) -> Option<Row> {
    let today = session.usage.today().map(|tokens| Glance {
        label: tr!("今天", "Today").to_owned(),
        value: compact(tokens),
        unit: tr!("token", "tokens").to_owned(),
        note: usage_tokens::today_note(session, frame.now),
        level: Level::Low,
    });
    let tightest = fullest(agents, frame.now).map(|(agent, limit)| {
        let used = percent(limit);
        let window = window_label(&limit.label, &agent.id, &agent.name);
        Glance {
            label: tr!("最紧张的额度", "Tightest limit").to_owned(),
            value: format!("{}%", if frame.left { 100 - used } else { used }),
            unit: if frame.left {
                tr!("剩余", "left").to_owned()
            } else {
                tr!("已用", "used").to_owned()
            },
            note: format!("{} · {window}", agent.name),
            level: Level::of(used),
        }
    });
    match (today, tightest) {
        (None, None) => None,
        (Some(today), tightest) => Some(Row::Glance(Some(today), tightest)),
        (None, tightest) => Some(Row::Glance(tightest, None)),
    }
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
                let (limits, live) = plan_limits::conversation_limits(Some(usage), Some(agent));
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
    let (limits, _) = plan_limits::conversation_limits(Some(usage), None);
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
    gauges(rows, limits, (id, id), None, frame);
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
        plan_limits::context_tokens(usage),
        plan_limits::context_percent(usage),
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
        95.. => crate::style::RED,
        80.. => crate::style::ORANGE,
        50.. => crate::style::BLUE,
        _ => crate::style::GREEN,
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
    let read_at = agent.rate_limits_updated_at;
    gauges(rows, limits, (&agent.id, &agent.name), read_at, frame);
    let note = if limits.is_empty() {
        tr!("还没有读到额度。", "No rate limit readings yet.").to_owned()
    } else {
        source
    };
    if !note.is_empty() {
        rows.push(Row::Meta(note));
    }
    rows.push(Row::End);
}

/// The windows of an agent, two in a row, and what the agent says about them.
fn gauges(
    rows: &mut Vec<Row>,
    limits: &[RateLimit],
    agent: (&str, &str),
    read_at: Option<i64>,
    frame: Frame,
) {
    let gauges: Vec<Gauge> = limits
        .iter()
        .map(|limit| gauge(limit, agent, read_at, frame))
        .collect();
    for pair in gauges.chunks(2) {
        rows.push(Row::Gauges(pair[0].clone(), pair.get(1).cloned()));
    }
    for limit in limits {
        if let Some(detail) = limit
            .detail
            .as_ref()
            .filter(|detail| !detail.trim().is_empty())
        {
            rows.push(Row::Meta(detail.clone()));
        }
    }
}

/// One limit window of the agent with this ID and name.
fn gauge(limit: &RateLimit, (id, name): (&str, &str), read_at: Option<i64>, frame: Frame) -> Gauge {
    let now = frame.now;
    let phase = if limit.resets_at.is_some_and(|at| at <= now) {
        Phase::Turned
    } else if percent(limit) >= 100 {
        Phase::Reached
    } else {
        Phase::Open
    };
    let used = if phase == Phase::Turned {
        0
    } else {
        percent(limit)
    };
    let shown = if frame.left { 100 - used } else { used };
    // Beside the ring: half the card without its padding, the ring and the gap.
    let columns = text::columns((frame.width - 60.0) / 2.0 - 63.0, 10.5).max(6);
    let ends = (phase == Phase::Open)
        .then(|| used_up_in(limit, read_at.unwrap_or(now), now))
        .flatten();
    Gauge {
        label: text::one_line(&window_label(&limit.label, id, name), columns),
        text: format!("{shown}%"),
        // A sliver for any use at all.
        share: if shown == 0 {
            0.0
        } else {
            (f64::from(shown) / 100.0).max(0.02)
        },
        level: Level::of(used),
        phase,
        when: match limit.resets_at {
            Some(at) if phase != Phase::Turned => {
                trf!(
                    "{}重置",
                    "until {}",
                    tight(reset_time(at, now, frame.offset))
                )
            }
            _ => String::new(),
        },
        rest: match (phase, limit.resets_at, ends) {
            (Phase::Turned, ..) => tr!("已重置，等待新读数", "Reset, not read since").to_owned(),
            (_, _, Some(ends)) => {
                trf!(
                    "照这样约{}后用完",
                    "gone in about {}",
                    tight(countdown(ends))
                )
            }
            (_, Some(at), None) => trf!("{}后", "{} left", tight(countdown(at - now))),
            (_, None, None) => String::new(),
        },
        short: ends.is_some(),
    }
}

/// A time without its spaces, which a narrow column has no room for in Chinese.
fn tight(text: String) -> String {
    if arco_mobile_core::i18n::is_english() {
        text
    } else {
        text.replace(' ', "")
    }
}

/// When a window resets: "20:09" today, else "周日 17:55" or "12月27日 周日".
fn reset_time(at: i64, now: i64, offset: i64) -> String {
    let day = |ms: i64| (ms + offset).div_euclid(super::usage_text::DAY);
    let time = clock(at, offset);
    match day(at) - day(now) {
        0 => time,
        1..7 => format!("{} {time}", weekday_name(day(at))),
        _ => day_name(day(at)),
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

/// "3 分钟前更新", or nothing for a time that is not known.
fn updated(at: i64) -> String {
    let ago = super::ago(at);
    if ago.is_empty() {
        ago
    } else {
        trf!("{ago}更新", "updated {ago}")
    }
}

/// What to know about an agent's readings beside the time in the heading: that they are older than
/// the others', or that something else than the agent took them.
fn source_note(agent: &AgentInfo, newest: Option<i64>) -> String {
    const APART: i64 = 10 * MINUTE;
    let old = agent
        .rate_limits_updated_at
        .zip(newest)
        .is_some_and(|(at, newest)| newest - at > APART);
    let provider = agent.auth.provider.as_deref().map(str::trim);
    let routed = provider.filter(|provider| !provider.is_empty());
    if agent.rate_limits_external {
        return source_text(agent, false);
    }
    let old = agent.rate_limits_updated_at.filter(|_| old).map(updated);
    let routed = routed.map(|provider| {
        trf!(
            "请求经由 {provider}，额度只反映本机登录的账号",
            "Requests go through {provider}; the limits are the local account's"
        )
    });
    let parts: Vec<String> = [old, routed].into_iter().flatten().collect();
    parts.join(" · ")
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
            let ink = rgb(if *muted {
                crate::style::MUTED
            } else {
                crate::style::LABEL
            });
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
            item.agent_mark(ids!(mark)).set(cx, id);
            set_label(cx, &item.label(ids!(name)), name);
            item.view(ids!(plan)).set_visible(cx, !plan.is_empty());
            set_label(cx, &item.label(ids!(plan.text)), plan);
            set_label(cx, &item.label(ids!(status)), status);
            item.view(ids!(status_box))
                .set_visible(cx, *tone != Tone::Good);
            let dot = rgb(tone.color());
            item.view(ids!(dot))
                .apply_over(cx, live! { draw_bg: { color: (dot) } });
        }
        Row::Head { title, detail } => {
            set_label(cx, &item.label(ids!(title)), title);
            set_label(cx, &item.label(ids!(detail)), detail);
        }
        Row::Glance(left, right) => {
            for (tile, glance) in [(ids!(left), left), (ids!(right), right)] {
                let view = item.widget(tile);
                view.set_visible(cx, glance.is_some());
                let Some(glance) = glance else {
                    continue;
                };
                set_label(cx, &view.label(ids!(label)), &glance.label);
                let value = view.label(ids!(value));
                set_label(cx, &value, &glance.value);
                let ink = rgb(glance.level.ink());
                value.apply_over(cx, live! { draw_text: { color: (ink) } });
                set_label(cx, &view.label(ids!(unit)), &glance.unit);
                set_label(cx, &view.label(ids!(note)), &glance.note);
            }
        }
        Row::Limits { left, note } => {
            set_label(cx, &item.label(ids!(title)), tr!("额度", "Limits"));
            set_label(cx, &item.label(ids!(note)), note);
            choose(cx, item, ids!(used_tab), tr!("已用", "Used"), !left);
            choose(cx, item, ids!(left_tab), tr!("剩余", "Left"), *left);
        }
        Row::Gauges(left, right) => {
            fill_gauge(cx, &item.view(ids!(left)), left);
            let view = item.view(ids!(right));
            view.set_visible(cx, right.is_some());
            item.view(ids!(filler)).set_visible(cx, right.is_none());
            if let Some(right) = right {
                fill_gauge(cx, &view, right);
            }
        }
        Row::Quiet {
            id,
            name,
            status,
            tone,
            first,
            last,
        } => {
            style::place_in_group(cx, item, *first, *last);
            item.agent_mark(ids!(mark)).set(cx, id);
            set_label(cx, &item.label(ids!(name)), name);
            set_label(cx, &item.label(ids!(status)), status);
            let dot = rgb(tone.color());
            item.view(ids!(dot))
                .apply_over(cx, live! { draw_bg: { color: (dot) } });
        }
        Row::Periods(chosen) => {
            for (tab, period) in TABS.into_iter().zip(Period::ALL) {
                choose(cx, item, tab, period_name(period), period == *chosen);
            }
        }
        Row::Figure {
            caption,
            value,
            note,
        } => {
            set_label(cx, &item.label(ids!(caption)), caption);
            set_label(cx, &item.label(ids!(value)), value);
            set_label(cx, &item.label(ids!(unit)), tr!("token", "tokens"));
            // It keeps its line, so the chart stays where it is while the user points at bars.
            set_label(
                cx,
                &item.label(ids!(note)),
                if note.is_empty() { " " } else { note },
            );
        }
        Row::Chart { bars, focus, anew } => {
            item.usage_chart(ids!(chart)).set(cx, bars, *focus, *anew);
        }
        Row::Legend(agents) => {
            const ITEMS: [&[LiveId]; 6] = [
                ids!(item0),
                ids!(item1),
                ids!(item2),
                ids!(item3),
                ids!(item4),
                ids!(item5),
            ];
            for (index, id) in ITEMS.into_iter().enumerate() {
                let view = item.view(id);
                let agent = agents.get(index);
                view.set_visible(cx, agent.is_some());
                if let Some((color, name, value)) = agent {
                    let color = *color;
                    view.view(ids!(dot))
                        .apply_over(cx, live! { draw_bg: { color: (color) } });
                    set_label(cx, &view.label(ids!(name)), name);
                    set_label(cx, &view.label(ids!(value)), value);
                }
            }
        }
        Row::Reading { text, share } => {
            set_label(cx, &item.label(ids!(text)), text);
            let share = *share;
            item.view(ids!(bar))
                .apply_over(cx, live! { draw_bg: { share: (share) } });
        }
        Row::Splits(chosen) => {
            for (tab, by) in SPLITS.into_iter().zip(By::ALL) {
                choose(cx, item, tab, by_name(by), by == *chosen);
            }
        }
        Row::Part(part) => fill_part(cx, item, part),
        Row::Days { days, focus } => item.day_grid(ids!(days)).set(cx, days, *focus),
        Row::Facts(facts) => {
            const ITEMS: [&[LiveId]; 4] = [ids!(fact0), ids!(fact1), ids!(fact2), ids!(fact3)];
            for (id, (label, value)) in ITEMS.into_iter().zip(facts) {
                let view = item.view(id);
                set_label(cx, &view.label(ids!(label)), label);
                set_label(cx, &view.label(ids!(value)), value);
            }
        }
        Row::Missing => {
            set_label(
                cx,
                &item.label(ids!(title)),
                tr!(
                    "电脑端还不能统计 token",
                    "The computer cannot count tokens yet"
                ),
            );
            set_label(
                cx,
                &item.label(ids!(text)),
                tr!(
                    "更新电脑上的 Arco 后，这里会显示每天的用量和趋势、各模型和项目的占比，以及过去一年的日历。",
                    "Update Arco on the computer to see what each day used, the share of every model and project, and a calendar of the last year."
                ),
            );
        }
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

/// Names a segment and raises it when it is the chosen one.
fn choose(cx: &mut Cx2d, item: &WidgetRef, tab: &[LiveId], name: &str, chosen: bool) {
    let button = item.button(tab);
    style::set_button(cx, &button, name);
    let chosen = f64::from(chosen);
    button.apply_over(cx, live! { draw_bg: { chosen: (chosen) } });
}

fn fill_gauge(cx: &mut Cx2d, view: &ViewRef, gauge: &Gauge) {
    set_label(cx, &view.label(ids!(label)), &gauge.label);
    set_label(cx, &view.label(ids!(share)), &gauge.text);
    let (share, tone) = (gauge.share, rgb(gauge.level.bar()));
    view.view(ids!(ring))
        .apply_over(cx, live! { draw_bg: { share: (share), tone: (tone) } });
    set_label(cx, &view.label(ids!(when)), &gauge.when);
    let rest = view.label(ids!(rest));
    set_label(cx, &rest, &gauge.rest);
    let ink = rgb(if gauge.short {
        crate::style::ORANGE_INK
    } else {
        crate::style::MUTED
    });
    rest.apply_over(cx, live! { draw_text: { color: (ink) } });
}

fn fill_part(cx: &mut Cx2d, item: &WidgetRef, part: &Part) {
    let divider = f64::from(part.divider);
    item.apply_over(cx, live! { draw_bg: { divider: (divider) } });
    let logo = matches!(part.mark, Mark::Logo(_));
    item.view(ids!(mark_box)).set_visible(cx, logo);
    item.view(ids!(folder))
        .set_visible(cx, part.mark == Mark::Folder);
    item.view(ids!(others))
        .set_visible(cx, part.mark == Mark::Rest);
    if let Mark::Logo(id) = &part.mark {
        item.agent_mark(ids!(mark)).set(cx, id);
    }
    set_label(cx, &item.label(ids!(name)), &part.name);
    set_label(cx, &item.label(ids!(value)), &part.value);
    set_label(cx, &item.label(ids!(percent)), &part.percent);
    let share = part.share;
    item.view(ids!(bar))
        .apply_over(cx, live! { draw_bg: { share: (share) } });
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

    use super::{super::usage_text::DAY, *};
    use crate::state::Active;

    const NOW: i64 = 1_765_900_800_000; // 2025-12-16 16:00 UTC, a Tuesday

    fn agent(id: &str, limits: Vec<RateLimit>) -> AgentInfo {
        AgentInfo {
            id: id.into(),
            name: id.into(),
            kind: AgentKind::Acp,
            installed: true,
            path: None,
            folder: None,
            version: None,
            auth: AgentAuth {
                state: AuthState::Ok,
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
            left: false,
            view: Default::default(),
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
                content_connections: false,
                full_access: true,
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
                result: Ok(Reply::Agents(AgentsResult {
                    agents,
                    sign_ins: Vec::new(),
                })),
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
        assert_eq!(clock(NOW + 5 * MINUTE, 0), "16:05");
        // The time alone within a day, then the weekday, then the date.
        let hour = 60 * MINUTE;
        assert_eq!(reset_time(NOW + 90 * MINUTE, NOW, 0), "17:30");
        assert_eq!(reset_time(NOW + 9 * hour, NOW, 0), "周三 01:00");
        assert_eq!(reset_time(NOW + 7 * DAY, NOW, 0), "12月23日 周二");
        // Singapore time, eight hours ahead, is already Wednesday.
        assert_eq!(reset_time(NOW + 90 * MINUTE, NOW, 8 * hour), "01:30");
    }

    #[test]
    fn a_window_that_will_not_last_says_when_it_ends() {
        let hour = 60 * MINUTE;
        let window = |used, resets_in| limit("codex (5h)", used, Some(NOW + resets_in));
        // Three hours in with 75 % used: a quarter lasts another hour, and the reset is in two.
        assert_eq!(used_up_in(&window(75.0, 2 * hour), NOW, NOW), Some(hour));
        // Read half an hour ago, at the pace it had then.
        let read = NOW - hour / 2;
        assert_eq!(
            used_up_in(&window(75.0, 2 * hour), read, NOW),
            Some(hour / 3)
        );
        // It lasts, it has just begun, hardly anything is used, or nothing is known of its length.
        assert_eq!(used_up_in(&window(40.0, 2 * hour), NOW, NOW), None);
        assert_eq!(used_up_in(&window(30.0, 5 * hour - MINUTE), NOW, NOW), None);
        assert_eq!(used_up_in(&window(9.0, 4 * hour), NOW, NOW), None);
        let other = limit("overage", 75.0, Some(NOW + hour));
        assert_eq!(used_up_in(&other, NOW, NOW), None);

        let shown = gauge(
            &window(75.0, 2 * hour),
            ("codex", "Codex"),
            Some(NOW),
            frame(),
        );
        assert!(shown.short);
        assert_eq!(shown.rest, "照这样约1小时0分后用完");
    }

    #[test]
    fn counts_and_rates_are_short() {
        assert_eq!(compact(980), "980");
        assert_eq!(compact(14_200), "14.2k");
        assert_eq!(compact(999_949), "999.9k");
        assert_eq!(compact(999_950), "1.00M");
        assert_eq!(compact(1_250_000), "1.25M");
        assert_eq!(compact(12_340_000), "12.3M");
        assert_eq!(compact(376_310_000), "376M");
        assert_eq!(compact(999_600_000), "1.00B");
        assert_eq!(compact(3_100_000_000), "3.10B");
        assert_eq!(one_decimal(42.04), "42");
        assert_eq!(one_decimal(42.26), "42.3");
        assert_eq!(one_decimal(-3.0), "0");
    }

    #[test]
    fn windows_show_their_share_state_and_reset() {
        let shown = |label: &str, used, resets_at, frame| {
            gauge(
                &limit(label, used, resets_at),
                ("codex", "Codex"),
                None,
                frame,
            )
        };
        let open = shown("five_hour", 12.4, Some(NOW + 90 * MINUTE), frame());
        assert_eq!((open.label.as_str(), open.text.as_str()), ("5 小时", "12%"));
        assert_eq!((open.phase, open.level), (Phase::Open, Level::Low));
        assert!((open.share - 0.12).abs() < 1e-9);
        assert_eq!(open.when, "17:30重置");
        assert_eq!(open.rest, "1小时30分后");
        assert!(!open.short);
        let left = Frame {
            left: true,
            ..frame()
        };
        let open = shown("five_hour", 82.0, None, left);
        assert_eq!(open.text, "18%");
        // The color warns about what is used, whatever the ring shows.
        assert_eq!(open.level, Level::High);
        assert_eq!((open.when.as_str(), open.rest.as_str()), ("", ""));

        let full = shown("weekly", 100.0, Some(NOW + DAY), frame());
        assert_eq!((full.phase, full.level), (Phase::Reached, Level::Full));
        // What was read before a reset no longer counts.
        let turned = shown("weekly", 100.0, Some(NOW - 1), frame());
        assert_eq!((turned.phase, turned.level), (Phase::Turned, Level::Low));
        assert_eq!((turned.text.as_str(), turned.when.as_str()), ("0%", ""));
        assert!(turned.rest.starts_with("已重置"));

        assert!(shown("weekly", 0.4, None, frame()).share.abs() < 1e-9);
        assert!((shown("weekly", 1.0, None, frame()).share - 0.02).abs() < 1e-9);
        assert_eq!(Level::of(69), Level::Low);
        assert_eq!(Level::of(70), Level::High);
        assert_eq!(Level::of(90), Level::Full);
        // A long label is cut on a narrow phone and whole on a wide screen.
        let narrow = shown("Gemini Models (7d)", 10.0, None, frame());
        assert!(narrow.label.ends_with('…'), "{}", narrow.label);
        let wide = Frame {
            width: 700.0,
            ..frame()
        };
        let wide = shown("Gemini Models (7d)", 10.0, None, wide);
        assert_eq!(wide.label, "Gemini Models · 7 天");
    }

    #[test]
    fn the_top_names_the_tightest_window_that_has_not_reset() {
        let claude = agent(
            "claude",
            vec![
                limit("five_hour", 30.0, Some(NOW + 60 * MINUTE)),
                // Read before it reset: no longer the fullest.
                limit("seven_day", 95.0, Some(NOW - MINUTE)),
            ],
        );
        let codex = agent("codex", vec![limit("codex (7d)", 64.0, Some(NOW + DAY))]);
        let state = connected(Some(vec![claude, codex]));
        let rows = usage_rows(&state, frame());
        let Row::Glance(Some(tightest), None) = &rows[0] else {
            panic!("{:?}", rows[0]);
        };
        assert_eq!(tightest.value, "64%");
        assert_eq!(tightest.note, "codex · 7 天");
        let left = Frame {
            left: true,
            ..frame()
        };
        assert!(matches!(&usage_rows(&state, left)[0],
            Row::Glance(Some(tightest), None) if tightest.value == "36%" && tightest.unit == "剩余"));
    }

    #[test]
    fn agents_with_readings_get_a_card_and_the_others_a_line() {
        let mut idle = agent("acp", Vec::new());
        idle.auth.state = AuthState::Required;
        let mut missing = agent("gone", vec![limit("five_hour", 10.0, None)]);
        missing.installed = false;
        let three =
            ["five_hour", "seven_day", "seven_day_opus"].map(|label| limit(label, 91.0, None));
        let mut claude = agent("claude", three.into());
        claude.auth.account = Some("Max".into());
        claude.rate_limits_updated_at = Some(NOW - 5 * MINUTE);
        claude.rate_limits_external = true;
        claude.rate_limits_source = Some("Team feed".into());
        let state = connected(Some(vec![idle, missing, claude]));
        let rows = usage_rows(&state, frame());
        let cards: Vec<&str> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Agent { id, .. } | Row::Quiet { id, .. } => Some(id.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(cards, ["claude", "acp"]);
        assert!(rows.iter().any(|row| matches!(row,
            Row::Agent { plan, tone: Tone::Good, .. } if plan == "Max")));
        assert!(rows.iter().any(|row| matches!(row,
            Row::Quiet { status, tone: Tone::Warn, first: true, last: true, .. }
                if status.starts_with("需要登录"))));
        // Two windows to a row, and the last one alone.
        let pairs: Vec<bool> = rows
            .iter()
            .filter_map(|row| match row {
                Row::Gauges(_, right) => Some(right.is_some()),
                _ => None,
            })
            .collect();
        assert_eq!(pairs, [true, false]);
        assert!(rows.iter().any(|row| matches!(row,
            Row::Meta(text) if text.ends_with("外部数据源：Team feed"))));
    }

    #[test]
    fn a_card_says_when_its_readings_are_older_than_the_others() {
        let read = |minutes: i64| {
            let mut agent = agent("codex", vec![limit("codex (5h)", 1.0, None)]);
            agent.rate_limits_updated_at = Some(now_ms() - minutes * MINUTE);
            agent
        };
        let newest = read(3).rate_limits_updated_at;
        assert_eq!(source_note(&read(3), newest), "");
        assert_eq!(source_note(&read(9), newest), "");
        assert_eq!(source_note(&read(40), newest), "40 分钟前更新");
        let mut routed = read(3);
        routed.auth.provider = Some("magpie".into());
        assert_eq!(
            source_note(&routed, newest),
            "请求经由 magpie，额度只反映本机登录的账号"
        );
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
        assert!(rows.iter().any(|row| matches!(row, Row::Gauges(..))));
        // A host with nothing read yet says what will happen, not that it is reading.
        let mut state = connected(None);
        state.session_mut().unwrap().on_net(NetEvent::Offline {
            reason: "gone".into(),
            retry_in: std::time::Duration::from_secs(1),
        });
        let rows = usage_rows(&state, frame());
        assert_eq!(hello(&rows).1, "gone\n连上电脑后会显示用量。");
        assert!(matches!(&rows[1..], [Row::Tail]));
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
        // Without readings the agents are still there, each on its line.
        let state = connected(Some(vec![agent("codex", Vec::new())]));
        assert!(matches!(&usage_rows(&state, frame())[..],
            [Row::Section { title, .. }, Row::Quiet { .. }, Row::Tail] if title == "智能体"));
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
        assert_eq!(plan_limits::context_tokens(&usage), Some((14_200, 272_000)));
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
        let (limits, live) = plan_limits::conversation_limits(Some(&usage), Some(&codex));
        assert!(live);
        assert!((limits[0].used_percent - 12.0).abs() < f64::EPSILON);
        // The external feed wins over the conversation's copy, as on the desktop.
        let mut external = codex.clone();
        external.rate_limits_external = true;
        let (limits, live) = plan_limits::conversation_limits(Some(&usage), Some(&external));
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
        assert!(matches!(&rows[1], Row::Gauges(gauge, None) if gauge.text == "30%"));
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
