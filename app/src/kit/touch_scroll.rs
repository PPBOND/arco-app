//! A page or a strip of controls that a finger scrolls wherever it lands. Makepad's own scroll view
//! leaves a finger to the row or the button under it, so a page full of them hardly moves.
//!
//! The page has one child, `content`, as long as it needs. A press reaches the controls as usual;
//! once the finger moves along the axis, the page takes the gesture and its release touches nothing.

use std::time::Instant;

use makepad_platform::event::TouchState;
use makepad_widgets::*;

use super::motion::Motion;

live_design! {
    link widgets;
    use link::widgets::*;

    TouchScrollBase = {{TouchScroll}} {
        width: Fill, height: Fill
        flow: Down
    }

    // A page: `content` holds its parts from top to bottom.
    pub TouchPage = <TouchScrollBase> {
        content = <View> {
            width: Fill, height: Fit
            flow: Down
        }
    }

    // A strip: `content` holds its parts side by side.
    pub TouchStrip = <TouchScrollBase> {
        height: Fit
        sideways: true
        content = <View> {
            width: Fit, height: Fit
            flow: Right
        }
    }
}

/// How far a finger goes, in layout units, before it scrolls instead of tapping.
const SLOP: f64 = 8.0;

/// A finger on the page.
#[derive(Debug, Clone, Copy)]
struct Press {
    start: Vec2d,
    /// Where it was last along the axis.
    last: f64,
    /// It scrolls the page, and no longer presses what it landed on.
    scrolls: bool,
}

/// The same release, far from everything: what the finger landed on lets go without a tap.
pub(super) fn released_away(event: &Event) -> Option<Event> {
    let away = dvec2(-1.0e5, -1.0e5);
    match event {
        Event::TouchUpdate(update) => {
            let mut update = update.clone();
            for touch in &mut update.touches {
                if matches!(touch.state, TouchState::Stop) {
                    touch.abs = away;
                }
            }
            Some(Event::TouchUpdate(update))
        }
        Event::MouseUp(up) => {
            let mut up = up.clone();
            up.abs = away;
            Some(Event::MouseUp(up))
        }
        _ => None,
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct TouchScroll {
    #[deref]
    view: View,
    #[live(false)]
    sideways: bool,
    /// How far the content is moved up, or to the left.
    #[rust]
    offset: f64,
    #[rust]
    press: Option<Press>,
    #[rust]
    motion: Motion,
    #[rust]
    next_frame: NextFrame,
}

impl TouchScroll {
    fn along(&self, point: Vec2d) -> f64 {
        if self.sideways { point.x } else { point.y }
    }

    /// The greatest offset of the content drawn last.
    fn limit(&self, cx: &Cx) -> f64 {
        let content = self.view.view(ids!(content)).area();
        if content.is_empty() || self.view.area().is_empty() {
            return 0.0;
        }
        let room = self.along(self.view.area().rect(cx).size);
        (self.along(content.rect(cx).size) - room).max(0.0)
    }

    /// Moves the content with the finger by `distance` and returns how far it went.
    fn follow(&mut self, cx: &mut Cx, distance: f64) -> f64 {
        let before = self.offset;
        self.offset = (before - distance).clamp(0.0, self.limit(cx).max(0.0));
        if self.offset != before {
            self.show_offset(cx);
            self.view.redraw(cx);
        }
        before - self.offset
    }

    fn show_offset(&mut self, cx: &mut Cx) {
        let scroll = if self.sideways {
            dvec2(self.offset, 0.0)
        } else {
            dvec2(0.0, self.offset)
        };
        self.view.set_scroll_pos(cx, scroll);
    }

    fn scroll(&mut self, cx: &mut Cx, event: &Event) {
        match event.hits_with_capture_overload(cx, self.view.area(), true) {
            Hit::FingerDown(finger) if finger.is_primary_hit() => {
                self.motion.begin(finger.time);
                self.press = Some(Press {
                    start: finger.abs,
                    last: self.along(finger.abs),
                    scrolls: false,
                });
            }
            Hit::FingerMove(finger) => {
                let Some(mut press) = self.press else {
                    return;
                };
                let at = self.along(finger.abs);
                if press.scrolls {
                    let went = self.follow(cx, at - press.last);
                    self.motion.moved(finger.time, went);
                } else {
                    let moved = finger.abs - press.start;
                    let (along, across) = if self.sideways {
                        (moved.x, moved.y)
                    } else {
                        (moved.y, moved.x)
                    };
                    if across.abs() > SLOP && across.abs() > along.abs() {
                        // The gesture belongs to what scrolls the other way.
                        self.press = None;
                        self.motion = Motion::default();
                        return;
                    }
                    if along.abs() <= SLOP {
                        return;
                    }
                    press.scrolls = true;
                }
                press.last = at;
                self.press = Some(press);
            }
            Hit::FingerUp(finger) => {
                if self.press.take().is_some_and(|press| press.scrolls)
                    && self.motion.release(finger.time, Instant::now())
                {
                    self.next_frame = cx.new_next_frame();
                } else {
                    self.motion = Motion::default();
                }
            }
            Hit::FingerScroll(wheel) => {
                self.motion = Motion::default();
                let distance = if self.sideways {
                    wheel.scroll.x
                } else {
                    wheel.scroll.y
                };
                self.follow(cx, -distance);
            }
            _ => {}
        }
    }
}

impl Widget for TouchScroll {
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
        let away = self
            .press
            .is_some_and(|press| press.scrolls)
            .then(|| released_away(event))
            .flatten();
        self.view
            .handle_event(cx, away.as_ref().unwrap_or(event), scope);
        self.scroll(cx, event);
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        self.view.draw_walk(cx, scope, walk)?;
        // The content or the room for it changed, for example because the keyboard went away.
        let limit = self.limit(cx);
        if self.offset > limit {
            self.offset = limit;
            self.show_offset(cx);
            self.view.redraw(cx);
        }
        DrawStep::done()
    }
}
