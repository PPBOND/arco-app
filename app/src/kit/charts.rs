//! The two charts of the usage page: stacked bars over time and a calendar of days. Both take their
//! numbers ready to draw and say what the user points at; the page around them puts it in words.
//!
//! A finger that moves up or down on a chart scrolls the page. Sideways it goes along the bars, or
//! moves the calendar to earlier weeks.

use std::time::Instant;

use makepad_widgets::*;

use super::motion::Motion;
use crate::style;

live_design! {
    link widgets;
    use link::theme::*;
    use link::shaders::*;
    use link::arco_palette::*;
    use crate::style::*;

    DrawBlock = {{DrawBlock}} {
        // A box whose upper and lower corners round on their own.
        fn pixel(self) -> vec4 {
            let size = self.rect_size;
            let p = self.pos * size - size * 0.5;
            let r = min(mix(self.top, self.bottom, step(0.0, p.y)), min(size.x, size.y) * 0.5);
            let q = abs(p) - size * 0.5 + vec2(r, r);
            let edge = min(max(q.x, q.y), 0.0) + length(max(q, vec2(0.0, 0.0))) - r;
            let aa = 1.0 / max(length(vec2(dFdx(p.x), dFdy(p.y))) * 0.7071, 0.001);
            let fill = clamp(0.5 - edge * aa, 0.0, 1.0);
            let hole = clamp(0.5 - (edge + self.ring) * aa, 0.0, 1.0) * step(0.001, self.ring);
            let a = (fill - hole) * self.color.w;
            return vec4(self.color.xyz * a, a);
        }
    }

    ChartText = <ArcoRegular> { font_size: (ARCO_SIZE_TAG) }

    pub UsageChart = {{UsageChart}} {
        width: Fill, height: 170
        draw_ground: { fn pixel(self) -> vec4 { return #0000; } }
        draw_block: <DrawBlock> {}
        draw_text: { color: (ARCO_MUTED), text_style: <ChartText> {} }
    }

    pub DayGrid = {{DayGrid}} {
        width: Fill, height: Fit
        draw_ground: { fn pixel(self) -> vec4 { return #0000; } }
        draw_block: <DrawBlock> {}
        draw_text: { color: (ARCO_MUTED), text_style: <ChartText> {} }
    }
}

/// How far a finger goes, in layout units, before it means more than a tap.
const SLOP: f64 = 8.0;
/// Room for the times under the bars and for the amounts beside them.
const FOOT: f64 = 20.0;
const SIDE: f64 = 38.0;
/// How long new bars take to grow.
const GROW_SECONDS: f64 = 0.38;

#[derive(Live, LiveHook, LiveRegister)]
#[repr(C)]
pub struct DrawBlock {
    #[deref]
    draw_super: DrawQuad,
    #[live]
    color: Vec4,
    /// The radius of the upper corners, and of the lower ones.
    #[live]
    top: f32,
    #[live]
    bottom: f32,
    /// Draws only the outline, this thick.
    #[live]
    ring: f32,
}

impl DrawBlock {
    fn block(&mut self, cx: &mut Cx2d, rect: Rect, color: Vec4, top: f64, bottom: f64) {
        self.color = color;
        self.top = top as f32;
        self.bottom = bottom as f32;
        self.ring = 0.0;
        self.draw_abs(cx, rect);
    }
}

/// How a finger that went down on a chart is used.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Finger {
    /// It may still become a tap.
    Down(Vec2d),
    Sideways(f64),
}

/// What a move of `by` means for a finger that has not decided yet.
fn sideways(by: Vec2d) -> Option<bool> {
    let (along, across) = (by.x.abs(), by.y.abs());
    if along.max(across) <= SLOP {
        None
    } else {
        Some(along >= across)
    }
}

/// What the user points at: a bar or a day by its index, or nothing any more.
#[derive(Clone, Debug, DefaultNone)]
pub enum ChartAction {
    Focus(Option<usize>),
    None,
}

fn focused(uid: WidgetUid, actions: &Actions) -> Option<Option<usize>> {
    actions
        .filter_widget_actions(uid)
        .filter_map(|action| match action.cast::<ChartAction>() {
            ChartAction::Focus(index) => Some(index),
            ChartAction::None => None,
        })
        .last()
}

// --- bars ------------------------------------------------------------------------------------

/// Bars over time, ready to draw.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bars {
    /// The parts of each bar, from the bottom up.
    pub parts: Vec<Vec<u64>>,
    /// The color of each part, the same in every bar.
    pub colors: Vec<Vec4>,
    /// Bars from here on have not begun yet.
    pub ahead: usize,
    /// Texts under the bars, by bar.
    pub times: Vec<(usize, String)>,
    /// The amount at the top, and the lines to draw with their texts.
    pub top: u64,
    pub lines: Vec<(u64, String)>,
    /// A line across at this amount.
    pub average: Option<u64>,
}

/// A round amount that no bar is higher than, and half of it: 1, 2, 3, 4, 5, 6 or 8 times a power
/// of ten.
pub fn round_scale(highest: u64) -> (u64, u64) {
    let highest = highest.max(10);
    let mut unit = 1u64;
    while unit <= highest / 10 {
        unit *= 10;
    }
    let top = [1, 2, 3, 4, 5, 6, 8, 10]
        .into_iter()
        .map(|times| unit.saturating_mul(times))
        .find(|top| *top >= highest)
        .unwrap_or(highest);
    (top, top / 2)
}

/// Which of `count` bars is at `x` of a chart `width` wide.
fn bar_at(x: f64, width: f64, count: usize) -> Option<usize> {
    let room = width - SIDE;
    if count == 0 || room <= 0.0 {
        return None;
    }
    let index = (x.clamp(0.0, room - 0.01) / room * count as f64) as usize;
    Some(index.min(count - 1))
}

#[derive(Live, LiveHook, Widget)]
pub struct UsageChart {
    #[redraw]
    #[live]
    draw_ground: DrawQuad,
    #[live]
    draw_block: DrawBlock,
    #[live]
    draw_text: DrawText,
    #[walk]
    walk: Walk,
    #[layout]
    layout: Layout,
    #[rust]
    bars: Bars,
    #[rust]
    focus: Option<usize>,
    #[rust]
    finger: Option<Finger>,
    /// How much of their height the bars have, while they grow.
    #[rust(1.0)]
    grown: f64,
    #[rust]
    since: Option<f64>,
    #[rust]
    next_frame: NextFrame,
}

impl UsageChart {
    fn point(&mut self, cx: &mut Cx, scope: &Scope, focus: Option<usize>) {
        if self.focus != focus {
            self.focus = focus;
            self.draw_ground.redraw(cx);
            cx.widget_action(self.widget_uid(), &scope.path, ChartAction::Focus(focus));
        }
    }

    /// The bar under the finger. One that has not begun gives the last that has.
    fn under(&self, cx: &Cx, abs: Vec2d) -> Option<usize> {
        let rect = self.draw_ground.area().rect(cx);
        let bar = bar_at(abs.x - rect.pos.x, rect.size.x, self.bars.parts.len())?;
        Some(bar.min(self.bars.ahead.saturating_sub(1)))
    }

    fn width_of(&self, cx: &mut Cx, text: &str) -> f64 {
        let text = self
            .draw_text
            .layout(cx, 0.0, 0.0, None, false, Align::default(), text);
        f64::from(text.size_in_lpxs.width)
    }
}

impl Widget for UsageChart {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        if let Some(frame) = self.next_frame.is_event(event) {
            let since = *self.since.get_or_insert(frame.time);
            let part = ((frame.time - since) / GROW_SECONDS).clamp(0.0, 1.0);
            self.grown = Ease::OutCubic.map(part);
            self.draw_ground.redraw(cx);
            if part < 1.0 {
                self.next_frame = cx.new_next_frame();
            }
        }
        match event.hits_with_capture_overload(cx, self.draw_ground.area(), true) {
            Hit::FingerDown(finger) if finger.is_primary_hit() => {
                self.finger = Some(Finger::Down(finger.abs));
            }
            Hit::FingerMove(finger) => {
                if let Some(Finger::Down(start)) = self.finger {
                    self.finger = match sideways(finger.abs - start) {
                        None => return,
                        Some(true) => Some(Finger::Sideways(finger.abs.x)),
                        Some(false) => None,
                    };
                }
                if self.finger.is_some() {
                    let focus = self.under(cx, finger.abs);
                    self.point(cx, scope, focus);
                }
            }
            Hit::FingerUp(finger) => {
                if let Some(Finger::Down(_)) = self.finger.take() {
                    let focus = self.under(cx, finger.abs);
                    // The same bar once more goes back to the whole.
                    let focus = focus.filter(|bar| self.focus != Some(*bar));
                    self.point(cx, scope, focus);
                }
            }
            _ => {}
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, _: &mut Scope, walk: Walk) -> DrawStep {
        let rect = self.draw_ground.draw_walk(cx, walk);
        let bars = std::mem::take(&mut self.bars);
        let count = bars.parts.len();
        let (width, height) = (rect.size.x - SIDE, rect.size.y - FOOT - 6.0);
        if count > 0 && width > 0.0 && height > 0.0 {
            let floor = rect.pos.y + 6.0 + height;
            let scale = height / bars.top.max(1) as f64;
            let pixel = 1.0 / cx.current_dpi_factor().max(1.0);
            let hair = style::rgba(style::GRAY, 0.24);
            for (amount, text) in &bars.lines {
                let y = floor - *amount as f64 * scale;
                let line = Rect {
                    pos: dvec2(rect.pos.x, y - pixel),
                    size: dvec2(width, pixel),
                };
                self.draw_block.block(cx, line, hair, 0.0, 0.0);
                self.draw_text
                    .draw_abs(cx, dvec2(rect.pos.x + width + 6.0, y - 6.0), text);
            }
            let slot = width / count as f64;
            let thick = (slot * 0.62).clamp(2.0, 24.0);
            let corner = (thick * 0.32).min(5.0);
            for (index, parts) in bars.parts.iter().enumerate() {
                let left = rect.pos.x + slot * (index as f64 + 0.5) - thick * 0.5;
                let faint = self.focus.is_some_and(|focus| focus != index);
                let sum: u64 = parts.iter().sum();
                if sum == 0 {
                    // A quiet mark, so that a time without use is not a hole.
                    let alpha = if index < bars.ahead { 0.34 } else { 0.14 };
                    let mark = Rect {
                        pos: dvec2(left, floor - 2.0),
                        size: dvec2(thick, 2.0),
                    };
                    self.draw_block
                        .block(cx, mark, style::rgba(style::GRAY, alpha), 1.0, 1.0);
                    continue;
                }
                let full = (sum as f64 * scale * self.grown).max(3.0);
                let last = parts.iter().rposition(|part| *part > 0).unwrap_or(0);
                let mut low = floor;
                for (series, part) in parts.iter().enumerate().filter(|(_, part)| **part > 0) {
                    let tall = full * *part as f64 / sum as f64;
                    let mut color = bars.colors.get(series).copied().unwrap_or(hair);
                    color.w = if faint { 0.3 } else { 1.0 };
                    let piece = Rect {
                        pos: dvec2(left, low - tall),
                        size: dvec2(thick, tall),
                    };
                    let round = if series == last { corner } else { 0.0 };
                    self.draw_block.block(cx, piece, color, round, 0.0);
                    low -= tall;
                }
            }
            if let Some(average) = bars.average.filter(|average| *average > 0) {
                let y = floor - average as f64 * scale;
                let color = style::rgb(style::GREEN);
                let dashes = (width / 7.0) as usize;
                for dash in 0..dashes {
                    let dash = Rect {
                        pos: dvec2(rect.pos.x + dash as f64 * 7.0, y - 0.5),
                        size: dvec2(4.0, 1.2),
                    };
                    self.draw_block.block(cx, dash, color, 0.5, 0.5);
                }
            }
            for (index, text) in &bars.times {
                let wide = self.width_of(cx, text);
                let middle = rect.pos.x + slot * (*index as f64 + 0.5);
                let x = (middle - wide * 0.5).clamp(rect.pos.x, rect.pos.x + width - wide * 0.5);
                self.draw_text.draw_abs(cx, dvec2(x, floor + 6.0), text);
            }
        }
        self.bars = bars;
        DrawStep::done()
    }
}

impl UsageChartRef {
    /// Shows `bars`. Those of another period (`anew`) grow from the ground.
    pub fn set(&self, cx: &mut Cx, bars: &Bars, focus: Option<usize>, anew: bool) {
        let Some(mut inner) = self.borrow_mut() else {
            return;
        };
        if anew {
            inner.finger = None;
            inner.since = None;
            inner.grown = 0.0;
            inner.next_frame = cx.new_next_frame();
        }
        if inner.bars != *bars || inner.focus != focus {
            inner.bars = bars.clone();
            inner.focus = focus;
            inner.draw_ground.redraw(cx);
        }
    }

    pub fn focused(&self, actions: &Actions) -> Option<Option<usize>> {
        focused(self.widget_uid(), actions)
    }
}

// --- days ------------------------------------------------------------------------------------

/// Weeks that fit side by side on a phone.
const WEEKS_SHOWN: f64 = 26.0;
const HEAD: f64 = 17.0;

/// A calendar of days from a Monday, a week to a column.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Days {
    /// 0 for a day without use, then 1 to 4.
    pub levels: Vec<u8>,
    /// Texts over the weeks, by week.
    pub months: Vec<(usize, String)>,
}

/// The distance from one day to the next in a grid `width` wide.
fn pitch(width: f64) -> f64 {
    (width / WEEKS_SHOWN).clamp(9.0, 16.0)
}

/// The day at a point of the grid, whose weeks are moved `back` to the right.
fn day_at(at: Vec2d, width: f64, back: f64, days: usize) -> Option<usize> {
    let pitch = pitch(width);
    let weeks = days.div_ceil(7);
    let row = ((at.y - HEAD) / pitch).floor();
    if days == 0 || !(0.0..7.0).contains(&row) || !(0.0..=width).contains(&at.x) {
        return None;
    }
    let from_end = ((width - at.x + back) / pitch).floor() as usize;
    let week = weeks.checked_sub(1 + from_end)?;
    Some(week * 7 + row as usize).filter(|day| *day < days)
}

#[derive(Live, LiveHook, Widget)]
pub struct DayGrid {
    #[redraw]
    #[live]
    draw_ground: DrawQuad,
    #[live]
    draw_block: DrawBlock,
    #[live]
    draw_text: DrawText,
    #[walk]
    walk: Walk,
    #[layout]
    layout: Layout,
    #[rust]
    days: Days,
    #[rust]
    focus: Option<usize>,
    /// How far the weeks are moved to the right, to show earlier ones.
    #[rust]
    back: f64,
    #[rust]
    finger: Option<Finger>,
    #[rust]
    motion: Motion,
    #[rust]
    next_frame: NextFrame,
}

impl DayGrid {
    /// Moves the weeks with the finger and returns how far they went.
    fn follow(&mut self, cx: &mut Cx, distance: f64) -> f64 {
        let width = self.draw_ground.area().rect(cx).size.x;
        let all = self.days.levels.len().div_ceil(7) as f64 * pitch(width);
        let before = self.back;
        self.back = (before + distance).clamp(0.0, (all - width).max(0.0));
        if self.back != before {
            self.draw_ground.redraw(cx);
        }
        self.back - before
    }
}

impl Widget for DayGrid {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        if self.next_frame.is_event(event).is_some()
            && let Some(distance) = self.motion.step(Instant::now())
        {
            let went = self.follow(cx, distance);
            if self.motion.coasting() && went.abs() > 0.0 {
                self.next_frame = cx.new_next_frame();
            } else {
                self.motion = Motion::default();
            }
        }
        match event.hits_with_capture_overload(cx, self.draw_ground.area(), true) {
            Hit::FingerDown(finger) if finger.is_primary_hit() => {
                self.motion.begin(finger.time);
                self.finger = Some(Finger::Down(finger.abs));
            }
            Hit::FingerMove(finger) => match self.finger {
                Some(Finger::Down(start)) => match sideways(finger.abs - start) {
                    None => {}
                    Some(true) => self.finger = Some(Finger::Sideways(finger.abs.x)),
                    Some(false) => self.finger = None,
                },
                Some(Finger::Sideways(last)) => {
                    self.finger = Some(Finger::Sideways(finger.abs.x));
                    let went = self.follow(cx, finger.abs.x - last);
                    self.motion.moved(finger.time, went);
                }
                None => {}
            },
            Hit::FingerUp(finger) => match self.finger.take() {
                Some(Finger::Down(_)) => {
                    let rect = self.draw_ground.area().rect(cx);
                    let days = self.days.levels.len();
                    let day = day_at(finger.abs - rect.pos, rect.size.x, self.back, days);
                    let day = day.filter(|day| self.focus != Some(*day));
                    if self.focus != day {
                        self.focus = day;
                        self.draw_ground.redraw(cx);
                        let action = ChartAction::Focus(day);
                        cx.widget_action(self.widget_uid(), &scope.path, action);
                    }
                }
                Some(Finger::Sideways(_))
                    if self.motion.release(finger.time, Instant::now()) =>
                {
                    self.next_frame = cx.new_next_frame();
                }
                _ => {}
            },
            _ => {}
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, _: &mut Scope, mut walk: Walk) -> DrawStep {
        let width = cx.peek_walk_turtle(walk).size.x;
        let pitch = pitch(width);
        walk.height = Size::Fixed(HEAD + pitch * 7.0);
        let rect = self.draw_ground.draw_walk(cx, walk);
        let days = std::mem::take(&mut self.days);
        let side = pitch * 0.8;
        let weeks = days.levels.len().div_ceil(7);
        let week_x = |week: usize| {
            rect.pos.x + rect.size.x + self.back - (weeks - week) as f64 * pitch + (pitch - side)
        };
        let inside = |x: f64, wide: f64| {
            x > rect.pos.x - 1.0 && x + wide < rect.pos.x + rect.size.x + 1.0
        };
        for (week, text) in &days.months {
            let x = week_x(*week);
            if inside(x, 22.0) {
                self.draw_text.draw_abs(cx, dvec2(x, rect.pos.y), text);
            }
        }
        for (day, level) in days.levels.iter().enumerate() {
            let x = week_x(day / 7);
            if !inside(x, side) {
                continue;
            }
            let y = rect.pos.y + HEAD + (day % 7) as f64 * pitch;
            let color = match level {
                0 => style::rgba(style::GRAY, 0.16),
                1 => style::rgba(style::BLUE, 0.3),
                2 => style::rgba(style::BLUE, 0.52),
                3 => style::rgba(style::BLUE, 0.76),
                _ => style::rgb(style::BLUE),
            };
            let place = Rect {
                pos: dvec2(x, y),
                size: dvec2(side, side),
            };
            let corner = side * 0.26;
            self.draw_block.block(cx, place, color, corner, corner);
            if self.focus == Some(day) {
                self.draw_block.color = style::rgb(style::LABEL);
                self.draw_block.ring = 1.4;
                self.draw_block.draw_abs(
                    cx,
                    Rect {
                        pos: place.pos - dvec2(1.2, 1.2),
                        size: place.size + dvec2(2.4, 2.4),
                    },
                );
            }
        }
        self.days = days;
        DrawStep::done()
    }
}

impl DayGridRef {
    pub fn set(&self, cx: &mut Cx, days: &Days, focus: Option<usize>) {
        let Some(mut inner) = self.borrow_mut() else {
            return;
        };
        if inner.days != *days || inner.focus != focus {
            inner.days = days.clone();
            inner.focus = focus;
            inner.draw_ground.redraw(cx);
        }
    }

    pub fn focused(&self, actions: &Actions) -> Option<Option<usize>> {
        focused(self.widget_uid(), actions)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scale_is_round_and_holds_every_bar() {
        assert_eq!(round_scale(0), (10, 5));
        assert_eq!(round_scale(10), (10, 5));
        assert_eq!(round_scale(11), (20, 10));
        assert_eq!(round_scale(640_035_311), (800_000_000, 400_000_000));
        assert_eq!(round_scale(1_960_540_798), (2_000_000_000, 1_000_000_000));
        assert_eq!(round_scale(901), (1000, 500));
        let (top, _) = round_scale(u64::MAX);
        assert_eq!(top, u64::MAX);
    }

    #[test]
    fn a_finger_finds_its_bar_and_its_day() {
        let width = 7.0 * 40.0 + SIDE;
        assert_eq!(bar_at(-5.0, width, 7), Some(0));
        assert_eq!(bar_at(39.0, width, 7), Some(0));
        assert_eq!(bar_at(41.0, width, 7), Some(1));
        // Beside the amounts it still means the last one.
        assert_eq!(bar_at(width, width, 7), Some(6));
        assert_eq!(bar_at(3.0, width, 0), None);

        // 260 wide, so ten to a day; four weeks and three days.
        let day = |x: f64, y: f64, back: f64| day_at(dvec2(x, HEAD + y), 260.0, back, 31);
        assert_eq!(day(255.0, 5.0, 0.0), Some(28));
        assert_eq!(day(255.0, 25.0, 0.0), Some(30));
        // The rest of this week is still to come.
        assert_eq!(day(255.0, 35.0, 0.0), None);
        assert_eq!(day(245.0, 65.0, 0.0), Some(27));
        assert_eq!(day(255.0, 5.0, 10.0), Some(21));
        assert_eq!(day(5.0, 5.0, 0.0), None);
        assert_eq!(day(255.0, -4.0, 0.0), None);
    }

    #[test]
    fn only_a_sideways_finger_belongs_to_the_chart() {
        assert_eq!(sideways(dvec2(5.0, -6.0)), None);
        assert_eq!(sideways(dvec2(-12.0, 4.0)), Some(true));
        assert_eq!(sideways(dvec2(3.0, 12.0)), Some(false));
    }
}
