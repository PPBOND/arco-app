// Copyright the Moly Kit authors. Licensed under the Apache License, Version 2.0; see
// LICENSES/Apache-2.0.txt and NOTICE.
//
// Adapted from Moly Kit v0.2.4 `widgets/message_loading.rs`: unchanged apart from this header.

use makepad_widgets::*;

live_design! {
    use link::theme::*;
    use link::widgets::*;
    use link::moly_kit_theme::*;
    use link::shaders::*;

    ANIMATION_SPEED = 0.33

    VerticalFiller = <View> {
        width: Fill,
        height: 1,
    }

    Bar = <View> {
        width: Fill,
        height: 17,
        show_bg: true,
        draw_bg: {
            instance dither: 0.1

            fn get_color(self) -> vec4 {
                return mix(
                    #9CADBC,
                    #B0CBC6,
                    self.pos.x + self.dither
                )
            }

            fn pixel(self) -> vec4 {
                return Pal::premul(self.get_color())
            }
        }
    }

    pub MessageLoading = {{MessageLoading}} {
        width: Fill,
        height: Fit,

        flow: Down,
        spacing: 4,

        line1 = <Bar> {}
        line2 = <Bar> {}
        <View> {
            width: Fill,
            height: 16,
            line3 = <Bar> {}
            <VerticalFiller> {}
        }

        animator: {
            line1 = {
                default: start,
                start = {
                    redraw: true,
                    from: {all: Forward {duration: (ANIMATION_SPEED)}}
                    apply: {line1 = { draw_bg: {dither: 0.1} }}
                }
                run = {
                    redraw: true,
                    from: {all: Forward {duration: (ANIMATION_SPEED)}}
                    apply: {line1 = { draw_bg: {dither: 0.9} }}
                }
            }

            line2 = {
                default: start,
                start = {
                    redraw: true,
                    from: {all: Forward {duration: (ANIMATION_SPEED)}}
                    apply: {line2 = { draw_bg: {dither: 0.1} }}
                }
                run = {
                    redraw: true,
                    from: {all: Forward {duration: (ANIMATION_SPEED)}}
                    apply: {line2 = { draw_bg: {dither: 0.9} }}
                }
            }

            line3 = {
                default: start,
                start = {
                    redraw: true,
                    from: {all: Forward {duration: (ANIMATION_SPEED)}}
                    apply: {line3 = { draw_bg: {dither: 0.1} }}
                }
                run = {
                    redraw: true,
                    from: {all: Forward {duration: (ANIMATION_SPEED)}}
                    apply: {line3 = { draw_bg: {dither: 0.9} }}
                }
            }
        }
    }
}

#[derive(Live, LiveHook, Widget)]
pub struct MessageLoading {
    #[deref]
    view: View,

    #[animator]
    animator: Animator,

    #[rust]
    timer: Timer,
    /// When `timer` was started. A row the list keeps for reuse gets no events, so its timer
    /// can have fired unseen; `animate` starts a new one then.
    #[rust]
    timer_started: Option<std::time::Instant>,

    #[rust]
    current_animated_bar: usize,
}

impl Widget for MessageLoading {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        if self.timer.is_event(event).is_some() {
            self.update_animation(cx);
        }
        if self.animator_handle_event(cx, event).must_redraw() {
            self.redraw(cx);
        }

        self.view.handle_event(cx, event, scope);
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, scope: &mut Scope, walk: Walk) -> DrawStep {
        self.view.draw_walk(cx, scope, walk)
    }
}

impl MessageLoading {
    pub fn update_animation(&mut self, cx: &mut Cx) {
        self.current_animated_bar = (self.current_animated_bar + 1) % 3;

        match self.current_animated_bar {
            0 => {
                self.animator_play(cx, ids!(line1.run));
                self.animator_play(cx, ids!(line3.start));
            }
            1 => {
                self.animator_play(cx, ids!(line1.start));
                self.animator_play(cx, ids!(line2.run));
            }
            2 => {
                self.animator_play(cx, ids!(line2.start));
                self.animator_play(cx, ids!(line3.run));
            }
            _ => unreachable!(),
        };

        self.timer = cx.start_timeout(0.33);
        self.timer_started = Some(std::time::Instant::now());
    }
}

impl MessageLoadingRef {
    /// Keeps the bars moving. `rebound`: the row came back from the list's reuse pool, where
    /// no events reach it, so its timer may have fired unseen.
    pub fn animate(&mut self, cx: &mut Cx, rebound: bool) {
        let Some(mut inner) = self.borrow_mut() else {
            return;
        };
        // The timers here run for at most 0.33 s; one older than a second fired unseen too.
        let stale = inner
            .timer_started
            .is_some_and(|started| started.elapsed() > std::time::Duration::from_secs(1));
        if inner.timer.is_empty() || rebound || stale {
            cx.stop_timer(inner.timer);
            inner.timer = cx.start_timeout(0.2);
            inner.timer_started = Some(std::time::Instant::now());
        }
    }
}
