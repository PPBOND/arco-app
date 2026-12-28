//! A row of a list that a finger moves to the left, to uncover what can be done with it. However far
//! it goes, nothing happens before one of the buttons is tapped.
//!
//! The ground of the row stays, so the card keeps its shape; only what is on it moves away. One row
//! is open at a time: the next press anywhere closes it and does nothing else. A page with such rows
//! hands its events on through [`steady`].

use arco_mobile_core::{i18n::is_english, tr};
use makepad_platform::event::{MouseButton, TouchState};
use makepad_widgets::*;

use super::touch_scroll::released_away;
use crate::style::{self, set_label};

live_design! {
    link widgets;
    use link::theme::*;
    use link::arco_palette::*;
    use link::shaders::*;
    use link::widgets::*;
    use crate::style::*;

    SwipeButton = <View> {
        width: 58, height: Fill
        flow: Down, spacing: 2
        align: {x: 0.5, y: 0.5}
        cursor: Hand
        disc = <View> {
            width: 34, height: 34
            align: {x: 0.5, y: 0.5}
            show_bg: true
            draw_bg: {
                color: (ARCO_ORANGE)
                fn pixel(self) -> vec4 {
                    let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                    let r = self.rect_size.x * 0.5;
                    sdf.circle(r, r, r - 0.5);
                    sdf.fill(self.color);
                    return sdf.result;
                }
            }
            // Drawn after every disc, not with the symbols the list has drawn before.
            icon = <Symbol> {
                icon_walk: { width: 20, height: 20 }
                draw_icon: { color: #FFFFFF, draw_call_group: on_disc }
            }
        }
        // Low rows have no room for it.
        caption_box = <View> {
            width: Fit, height: Fit
            caption = <Label> {
                padding: 0
                draw_text: { color: (ARCO_TEXT2), text_style: <ArcoStrong> { font_size: 7.9 } }
            }
        }
    }

    // `row` is what the list shows, a `TapGroupRow`.
    pub SwipeRow = {{SwipeRow}} {
        width: Fill, height: Fit
        actions: <View> {
            width: Fill, height: Fill
            padding: {left: 2, right: 6}
            pin = <SwipeButton> {}
            archive = <SwipeButton> {
                disc = {
                    draw_bg: { color: (ARCO_INDIGO) }
                    icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/archive.svg") } }
                }
            }
            remove = <SwipeButton> {
                disc = {
                    draw_bg: { color: (ARCO_RED) }
                    icon = { draw_icon: { svg_file: dep("crate://self/resources/icons/remove.svg") } }
                }
            }
        }
    }
}

/// What the buttons of a row ask for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, DefaultNone)]
pub enum SwipeRowAction {
    None,
    Pin,
    Archive,
    Delete,
}

/// How far a finger goes, in layout units, before it moves the row instead of tapping it.
const SLOP: f64 = 10.0;
/// The buttons with the space beside them.
const OPEN: f64 = 3.0 * 58.0 + 8.0;
/// A finger faster than this, in layout units per second, decides by its direction.
const FLICK: f64 = 350.0;
/// How fast the row goes where it belongs.
const PACE: f64 = 16.0;
/// A row at least this high has room for the names of its buttons.
const NAMED: f64 = 56.0;

/// A finger on the row.
#[derive(Debug, Clone, Copy)]
struct Press {
    start: Vec2d,
    /// How far the row was moved as it began.
    offset: f64,
    moves: bool,
    /// When and where it was last, and its speed since the time before.
    last: (f64, f64),
    speed: f64,
}

/// What the rows on screen know of each other.
#[derive(Debug, Default)]
struct Shared {
    /// How far down the finger was as it began to move a row.
    level: Option<f64>,
    /// Where the open row was drawn last. One that is gone is nowhere, and does not count.
    open: Option<Area>,
    /// The press under way began while a row was open.
    closes: bool,
    /// Counts the pages shown: a row opened on an earlier one is closed by now.
    page: u64,
}

/// Another page is on screen: what was open on the last one closes.
pub fn turn_page(cx: &mut Cx) {
    let shared = cx.global::<Shared>();
    *shared = Shared {
        page: shared.page + 1,
        ..Default::default()
    };
}

/// The event as the rows and their list should see it, when that is not `event` itself: the list
/// must not follow a finger up and down that moves a row aside.
pub fn steady(cx: &mut Cx, event: &Event) -> Option<Event> {
    if pressed_at(event).is_some() {
        let open = cx.global::<Shared>().open;
        let closes = open.is_some_and(|row| row.is_valid(cx));
        let shared = cx.global::<Shared>();
        shared.level = None;
        shared.closes = closes;
        return None;
    }
    let shared = cx.global::<Shared>();
    let level = shared.level?;
    match event {
        Event::TouchUpdate(update) => {
            let mut update = update.clone();
            for touch in &mut update.touches {
                touch.abs.y = level;
                if matches!(touch.state, TouchState::Stop) {
                    shared.level = None;
                }
            }
            Some(Event::TouchUpdate(update))
        }
        Event::MouseMove(to) => {
            let mut to = to.clone();
            to.abs.y = level;
            Some(Event::MouseMove(to))
        }
        Event::MouseUp(up) => {
            shared.level = None;
            let mut up = up.clone();
            up.abs.y = level;
            Some(Event::MouseUp(up))
        }
        _ => None,
    }
}

/// Where a press begins with `event`.
fn pressed_at(event: &Event) -> Option<Vec2d> {
    match event {
        Event::TouchUpdate(update) => update
            .touches
            .iter()
            .find(|touch| matches!(touch.state, TouchState::Start))
            .map(|touch| touch.abs),
        Event::MouseDown(down) => Some(down.abs),
        _ => None,
    }
}

/// How far the row moves for a finger that asks for `wanted`: beyond the buttons it holds back.
fn held(wanted: f64, open: f64) -> f64 {
    if wanted > open {
        open + (wanted - open) * 0.25
    } else {
        wanted.max(0.0)
    }
}

/// Whether the row stays open when the finger lifts. `speed` is negative to the left.
fn stays_open(offset: f64, speed: f64, open: f64) -> bool {
    if speed.abs() > FLICK {
        speed < 0.0
    } else {
        offset > open * 0.5
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct SwipeRow {
    #[deref]
    view: View,
    #[live]
    actions: WidgetRef,
    /// What the row shows. A row that shows something else than before is closed.
    #[rust]
    key: String,
    /// It cannot be moved, for example while the user chooses several rows.
    #[rust]
    locked: bool,
    /// What the buttons were last made for: pinned or not, the language and the palette.
    #[rust]
    look: Option<(bool, bool, bool)>,
    /// How far its content is moved to the left, and how far it should be.
    #[rust]
    offset: f64,
    #[rust]
    target: f64,
    /// The page it was drawn on last, see [`Shared`].
    #[rust]
    page: u64,
    #[rust]
    press: Option<Press>,
    #[rust]
    next_frame: NextFrame,
    #[rust]
    drawn_at: Option<f64>,
}

impl SwipeRow {
    fn place(&mut self, cx: &mut Cx, offset: f64) {
        self.offset = offset;
        self.view.redraw(cx);
    }

    /// Puts the row back at once.
    fn shut(&mut self, cx: &mut Cx) {
        self.press = None;
        self.place(cx, 0.0);
        if std::mem::take(&mut self.target) > 0.0 {
            cx.global::<Shared>().open = None;
        }
    }

    fn settle(&mut self, cx: &mut Cx, target: f64) {
        if self.target > 0.0 && target == 0.0 {
            cx.global::<Shared>().open = None;
        }
        self.target = target;
        self.drawn_at = None;
        self.next_frame = cx.new_next_frame();
    }

    fn step(&mut self, cx: &mut Cx, event: &Event) {
        let Some(frame) = self.next_frame.is_event(event) else {
            return;
        };
        if self.press.is_some_and(|press| press.moves) {
            return;
        }
        let since = self.drawn_at.replace(frame.time).unwrap_or(frame.time);
        let left = self.target - self.offset;
        if left.abs() < 0.5 {
            self.place(cx, self.target);
            return;
        }
        let part = 1.0 - (-(frame.time - since).clamp(0.0, 0.05) * PACE).exp();
        self.place(cx, self.offset + left * part);
        self.next_frame = cx.new_next_frame();
    }

    /// Follows a finger that began on the row. True as it begins to move it.
    fn follow(&mut self, cx: &mut Cx, event: &Event) -> bool {
        match event.hits_with_capture_overload(cx, self.view.area(), true) {
            Hit::FingerDown(finger) if finger.is_primary_hit() && !self.locked => {
                self.press = Some(Press {
                    start: finger.abs,
                    offset: self.offset,
                    moves: false,
                    last: (finger.time, finger.abs.x),
                    speed: 0.0,
                });
            }
            Hit::FingerMove(finger) => {
                let Some(mut press) = self.press else {
                    return false;
                };
                let moved = finger.abs - press.start;
                let begins = !press.moves;
                if begins {
                    if moved.y.abs() > SLOP && moved.y.abs() >= moved.x.abs()
                        || moved.x > SLOP && press.offset == 0.0
                    {
                        // It scrolls the list, or there is nothing on this side.
                        self.press = None;
                        return false;
                    }
                    if moved.x.abs() <= SLOP {
                        return false;
                    }
                    press.moves = true;
                    // From here on, so that the row does not jump.
                    press.start.x = finger.abs.x;
                    cx.global::<Shared>().level = Some(finger.abs.y);
                }
                let (time, x) = press.last;
                if finger.time > time {
                    let speed = (finger.abs.x - x) / (finger.time - time);
                    press.speed = press.speed * 0.3 + speed * 0.7;
                    press.last = (finger.time, finger.abs.x);
                }
                self.press = Some(press);
                let wanted = press.offset + press.start.x - finger.abs.x;
                self.place(cx, held(wanted, OPEN));
                return begins;
            }
            Hit::FingerUp(finger) => {
                let Some(press) = self.press.take() else {
                    return false;
                };
                if press.moves {
                    // A finger that rested before it lifted has no speed any more.
                    let rested = finger.time - press.last.0 > 0.1;
                    let speed = if rested { 0.0 } else { press.speed };
                    let open = stays_open(self.offset, speed, OPEN);
                    self.settle(cx, if open { OPEN } else { 0.0 });
                } else if self.target > 0.0 {
                    self.settle(cx, 0.0);
                }
            }
            _ => {}
        }
        false
    }
}

impl Widget for SwipeRow {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        self.step(cx, event);
        let uncovered = self.offset > 0.0;
        let on_actions = uncovered
            && pressed_at(event).is_some_and(|at| self.actions.area().rect(cx).contains(at));
        if uncovered {
            self.actions.handle_event(cx, event, scope);
        }
        if let Some(at) = pressed_at(event)
            && self.target > 0.0
            && !self.view.area().rect(cx).contains(at)
        {
            self.settle(cx, 0.0);
        }

        // A press that closes a row or moves this one is no tap and no long press.
        let quiet = cx.global::<Shared>().closes || self.press.is_some_and(|press| press.moves);
        if !quiet {
            self.view.handle_event(cx, event, scope);
        } else if !matches!(event, Event::LongPress(_)) && pressed_at(event).is_none() {
            let away = released_away(event);
            self.view
                .handle_event(cx, away.as_ref().unwrap_or(event), scope);
        }
        if !on_actions && self.follow(cx, event) {
            // What the finger landed on lets go at once.
            if let Some(released) = lifted(event) {
                self.view.handle_event(cx, &released, scope);
            }
        }

        let Event::Actions(actions) = event else {
            return;
        };
        for (id, action) in [
            (ids!(pin), SwipeRowAction::Pin),
            (ids!(archive), SwipeRowAction::Archive),
            (ids!(remove), SwipeRowAction::Delete),
        ] {
            let up = self.actions.view(id).finger_up(actions);
            if up.is_some_and(|up| up.is_over) {
                self.settle(cx, 0.0);
                cx.widget_action(self.widget_uid(), &scope.path, action);
            }
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        let page = cx.global::<Shared>().page;
        if std::mem::replace(&mut self.page, page) != page {
            self.press = None;
            self.target = 0.0;
            self.offset = 0.0;
        }
        // Every time: a change between light and dark puts the row back.
        self.view
            .view(ids!(row))
            .set_scroll_pos(cx, dvec2(self.offset, 0.0));
        self.view.draw_walk(cx, scope, walk)?;
        if self.offset > 0.0 {
            let row = self.view.view(ids!(row)).area().rect(cx);
            let named = row.size.y >= NAMED;
            for id in [ids!(pin), ids!(archive), ids!(remove)] {
                let button = self.actions.view(id);
                button.view(ids!(caption_box)).set_visible(cx, named);
            }
            // As much of them as the row uncovers, from the right.
            let width = self.offset.min(OPEN);
            let place = Walk::abs_rect(Rect {
                pos: dvec2(row.pos.x + row.size.x - width, row.pos.y),
                size: dvec2(width, row.size.y),
            });
            self.actions
                .as_view()
                .set_scroll_pos(cx, dvec2(OPEN - width, 0.0));
            self.actions.draw_walk_all(cx, scope, place);
        }
        if self.target > 0.0 {
            let area = self.view.area();
            cx.global::<Shared>().open = Some(area);
        }
        DrawStep::done()
    }
}

/// `event`, a finger that moves, as if it lifted far from everything.
fn lifted(event: &Event) -> Option<Event> {
    match event {
        Event::TouchUpdate(update) => {
            let mut update = update.clone();
            for touch in &mut update.touches {
                touch.state = TouchState::Stop;
            }
            released_away(&Event::TouchUpdate(update))
        }
        Event::MouseMove(to) => released_away(&Event::MouseUp(MouseUpEvent {
            abs: to.abs,
            button: MouseButton::PRIMARY,
            window_id: to.window_id,
            modifiers: to.modifiers,
            time: to.time,
        })),
        _ => None,
    }
}

impl SwipeRowRef {
    /// Shows the row of `key`, whose buttons say whether it is pinned. A `locked` one stays.
    pub fn bind(&self, cx: &mut Cx, key: &str, pinned: bool, locked: bool) {
        let Some(mut inner) = self.borrow_mut() else {
            return;
        };
        inner.locked = locked;
        if inner.key != key || locked && inner.offset > 0.0 {
            key.clone_into(&mut inner.key);
            inner.shut(cx);
        }
        // Not later, when a finger uncovers them: a page does not fill its rows again for that.
        let look = (pinned, is_english(), style::is_dark());
        if inner.look.replace(look) == Some(look) {
            return;
        }
        let (symbol, name) = if pinned {
            (live_id!(unpin), tr!("取消置顶", "Unpin"))
        } else {
            (live_id!(pin), tr!("置顶", "Pin"))
        };
        let icon = inner.actions.widget(ids!(pin.icon));
        style::set_symbol(cx, &icon, symbol, style::fixed_color(0xFFFFFF, 1.0));
        for (id, name) in [
            (ids!(pin.caption), name),
            (ids!(archive.caption), tr!("归档", "Archive")),
            (ids!(remove.caption), tr!("删除", "Delete")),
        ] {
            set_label(cx, &inner.actions.label(id), name);
        }
    }

    /// Opens the row at once, for pictures of it.
    pub fn uncover(&self, cx: &mut Cx) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.target = OPEN;
            inner.place(cx, OPEN);
        }
    }
}

/// The part of a list's `item` that is pressed and rounded: the row in a [`SwipeRow`], or the item.
pub fn surface(item: &WidgetRef) -> WidgetRef {
    match item.as_swipe_row().borrow() {
        Some(row) => row.view.widget(ids!(row)),
        None => item.clone(),
    }
}

/// The buttons tapped beside rows of `list` in this batch of actions.
pub fn chosen(list: &PortalListRef, actions: &Actions) -> Vec<(usize, SwipeRowAction)> {
    list.items_with_actions(actions)
        .into_iter()
        .filter_map(|(index, item)| {
            let action = actions.find_widget_action(item.widget_uid())?.cast();
            (action != SwipeRowAction::None).then_some((index, action))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_follows_the_finger_and_holds_back_beyond_its_buttons() {
        assert_eq!(held(-20.0, OPEN), 0.0);
        assert_eq!(held(60.0, OPEN), 60.0);
        assert_eq!(held(OPEN + 40.0, OPEN), OPEN + 10.0);
    }

    #[test]
    fn a_fast_finger_decides_by_its_direction_and_a_slow_one_by_the_place() {
        assert!(stays_open(20.0, -900.0, OPEN));
        assert!(!stays_open(OPEN, 900.0, OPEN));
        assert!(stays_open(OPEN * 0.6, 0.0, OPEN));
        assert!(!stays_open(OPEN * 0.4, -100.0, OPEN));
    }
}
