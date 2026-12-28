//! The page above the soft keyboard.
//!
//! The page gives up the part of the screen the keyboard covers, so its header stays, its list
//! shrinks and its composer stands on the keyboard with every button in reach. Makepad's own
//! `KeyboardView` moves the whole page up instead, just far enough to show the text field.

use makepad_widgets::*;

live_design! {
    link widgets;
    pub KeyboardSpace = {{KeyboardSpace}} {
        width: Fill, height: Fill
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct KeyboardSpace {
    #[deref]
    view: View,
    /// What the phone keeps free at the bottom while no keyboard is up (iOS).
    #[live]
    safe_bottom: f64,
    #[rust]
    covered: f64,
    #[rust]
    slide: Option<Slide>,
    #[rust]
    next_frame: NextFrame,
}

/// A keyboard on its way. iOS announces the whole movement; Android reports every step of it.
struct Slide {
    from: f64,
    to: f64,
    start: f64,
    duration: f64,
    ease: Ease,
}

impl Slide {
    fn at(&self, time: f64) -> f64 {
        let part = ((time - self.start) / self.duration).clamp(0.0, 1.0);
        self.from + (self.to - self.from) * self.ease.map(part)
    }

    fn over(&self, time: f64) -> bool {
        time - self.start >= self.duration
    }
}

impl KeyboardSpace {
    fn cover(&mut self, cx: &mut Cx, height: f64) {
        if self.covered != height {
            self.covered = height;
            self.redraw(cx);
        }
    }

    fn follow(&mut self, cx: &mut Cx, keyboard: &VirtualKeyboardEvent) {
        let (to, start, duration, ease) = match *keyboard {
            VirtualKeyboardEvent::DidShow { height, .. } => {
                self.slide = None;
                return self.cover(cx, height.max(0.0));
            }
            VirtualKeyboardEvent::DidHide { .. } => {
                self.slide = None;
                return self.cover(cx, 0.0);
            }
            VirtualKeyboardEvent::WillShow {
                time,
                height,
                duration,
                ease,
            } => (height.max(0.0), time, duration, ease),
            VirtualKeyboardEvent::WillHide {
                time,
                duration,
                ease,
                ..
            } => (0.0, time, duration, ease),
        };
        if duration > 0.0 {
            self.slide = Some(Slide {
                from: self.covered,
                to,
                start,
                duration,
                ease,
            });
            self.next_frame = cx.new_next_frame();
        } else {
            self.slide = None;
            self.cover(cx, to);
        }
    }
}

impl Widget for KeyboardSpace {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        if let Event::VirtualKeyboard(keyboard) = event {
            self.follow(cx, keyboard);
        }
        if let Some(frame) = self.next_frame.is_event(event)
            && let Some(slide) = &self.slide
        {
            let height = slide.at(frame.time);
            if slide.over(frame.time) {
                self.slide = None;
            } else {
                self.next_frame = cx.new_next_frame();
            }
            self.cover(cx, height);
        }
        self.view.handle_event(cx, event, scope);
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        // The keyboard also covers the safe area below it.
        self.view.layout.padding.bottom = self.covered.max(self.safe_bottom);
        self.view.draw_walk(cx, scope, walk)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slide_starts_where_the_page_is_and_ends_exactly_at_the_keyboard() {
        let slide = Slide {
            from: 40.0,
            to: 340.0,
            start: 10.0,
            duration: 0.25,
            ease: Ease::Linear,
        };
        assert_eq!(slide.at(9.0), 40.0);
        assert_eq!(slide.at(10.0), 40.0);
        assert!((slide.at(10.125) - 190.0).abs() < 1e-6);
        assert!(!slide.over(10.2));
        // A frame may arrive long after the movement ended.
        assert_eq!(slide.at(12.0), 340.0);
        assert!(slide.over(10.25));
    }
}
