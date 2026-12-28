//! Two controls Makepad has no counterpart for: the switch of a settings row, and a slider that
//! stops at a few places, such as the sizes of the conversation's text.

use makepad_widgets::*;

live_design! {
    link widgets;
    use link::theme::*;
    use link::shaders::*;
    use link::arco_palette::*;

    // Shows on or off; the row it stands in takes the tap.
    pub Switch = {{Switch}} {
        width: 51, height: 31
        draw_switch: {
            instance on: 0.0
            uniform track: (ARCO_PRESS)
            uniform track_on: (ARCO_GREEN)
            fn pixel(self) -> vec4 {
                let sdf = Sdf2d::viewport(self.pos * self.rect_size);
                let h = self.rect_size.y;
                sdf.box(0.0, 0.0, self.rect_size.x, h, h * 0.25);
                sdf.fill(mix(self.track, self.track_on, self.on));
                let x = mix(h * 0.5, self.rect_size.x - h * 0.5, self.on);
                sdf.circle(x, h * 0.5 + 0.8, h * 0.5 - 1.6);
                sdf.fill(#00000024);
                sdf.circle(x, h * 0.5, h * 0.5 - 2.0);
                sdf.fill(#FFFFFF);
                return sdf.result;
            }
        }
    }

    // A thumb on a line with a mark at every stop.
    pub StepSlider = {{StepSlider}} {
        width: Fill, height: 44
        steps: 5
        draw_slider: {
            instance at: 0.0
            uniform marks: 4.0
            uniform line: (ARCO_FAINT)
            uniform thumb: #FFFFFF
            uniform shadow: (ARCO_SHADOW)
            fn pixel(self) -> vec4 {
                let size = self.rect_size;
                let p = self.pos * size;
                let c = size.y * 0.5;
                // The line ends where the thumb stands at the first and the last stop.
                let inset = 14.0;
                let span = size.x - 2.0 * inset;
                let sdf = Sdf2d::viewport(p);
                sdf.rect(inset - 0.5, c - 0.5, span + 1.0, 1.0);
                sdf.fill(self.line);
                let gap = span / self.marks;
                let near = floor((p.x - inset) / gap + 0.5);
                if near >= 0.0 && near <= self.marks {
                    sdf.rect(inset + near * gap - 0.5, c - 4.0, 1.0, 8.0);
                    sdf.fill(self.line);
                }
                let x = inset + self.at * span;
                let away = length(p - vec2(x, c + 1.5)) - 12.5;
                let fall = clamp(1.0 - away / 5.0, 0.0, 1.0);
                sdf.circle(x, c + 1.5, 17.5);
                sdf.fill(vec4(0.0, 0.0, 0.0, max(self.shadow.w, 0.12) * 1.4 * fall * fall));
                sdf.circle(x, c, 13.5);
                sdf.fill(self.thumb);
                return sdf.result;
            }
        }
    }
}

/// How long a switch takes to its other side.
const SWITCH_SECONDS: f64 = 0.2;

#[derive(Live, Widget)]
pub struct Switch {
    #[redraw]
    #[live]
    draw_switch: DrawQuad,
    #[walk]
    walk: Walk,
    #[layout]
    layout: Layout,
    /// What it shows; `None` until it was first set, which moves nothing.
    #[rust]
    on: Option<bool>,
    /// When the move to the side it shows began.
    #[rust]
    moving: Option<f64>,
    #[rust]
    next_frame: NextFrame,
}

// Applying the templates again, for another theme or language, writes their values over what is
// shown, so both controls draw their state once more.
impl LiveHook for Switch {
    fn after_apply(&mut self, cx: &mut Cx, apply: &mut Apply, _: usize, _: &[LiveNode]) {
        if matches!(apply.from, ApplyFrom::UpdateFromDoc { .. })
            && let Some(on) = self.on
        {
            self.moving = None;
            self.show(cx, f64::from(on));
        }
    }
}

impl Switch {
    fn show(&mut self, cx: &mut Cx, amount: f64) {
        self.draw_switch.apply_over(cx, live! { on: (amount) });
        self.draw_switch.redraw(cx);
    }

    pub fn set(&mut self, cx: &mut Cx, on: bool) {
        match self.on.replace(on) {
            Some(shown) if shown == on => {}
            Some(_) => {
                self.moving = None;
                self.next_frame = cx.new_next_frame();
            }
            None => self.show(cx, f64::from(on)),
        }
    }
}

impl Widget for Switch {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, _: &mut Scope) {
        let Some(frame) = self.next_frame.is_event(event) else {
            return;
        };
        let start = *self.moving.get_or_insert(frame.time);
        let part = ((frame.time - start) / SWITCH_SECONDS).clamp(0.0, 1.0);
        let part = Ease::OutCubic.map(part);
        let amount = if self.on == Some(true) {
            part
        } else {
            1.0 - part
        };
        self.show(cx, amount);
        if part < 1.0 {
            self.next_frame = cx.new_next_frame();
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, _: &mut Scope, walk: Walk) -> DrawStep {
        self.draw_switch.draw_walk(cx, walk);
        DrawStep::done()
    }
}

impl SwitchRef {
    /// Shows `on`; a change slides over.
    pub fn set(&self, cx: &mut Cx, on: bool) {
        if let Some(mut inner) = self.borrow_mut() {
            inner.set(cx, on);
        }
    }
}

#[derive(Clone, Debug, DefaultNone)]
pub enum StepSliderAction {
    /// The user moved the thumb to this stop, counted from 0.
    Step(usize),
    None,
}

#[derive(Live, Widget)]
pub struct StepSlider {
    #[redraw]
    #[live]
    draw_slider: DrawQuad,
    #[walk]
    walk: Walk,
    #[layout]
    layout: Layout,
    #[live(5)]
    steps: i64,
    #[rust]
    step: usize,
}

/// The distance of the first and the last stop from the slider's sides, as its shader has it.
const SLIDER_INSET: f64 = 14.0;

/// The stop nearest to `x` on a slider `width` wide with `steps` stops.
fn step_at(x: f64, width: f64, steps: usize) -> usize {
    let last = steps.saturating_sub(1).max(1) as f64;
    let share = (x - SLIDER_INSET) / (width - 2.0 * SLIDER_INSET).max(1.0);
    (share.clamp(0.0, 1.0) * last).round() as usize
}

impl LiveHook for StepSlider {
    fn after_apply(&mut self, cx: &mut Cx, apply: &mut Apply, _: usize, _: &[LiveNode]) {
        if matches!(apply.from, ApplyFrom::UpdateFromDoc { .. }) {
            let step = self.step;
            self.set(cx, step);
        }
    }
}

impl StepSlider {
    fn last(&self) -> f64 {
        (self.steps - 1).max(1) as f64
    }

    pub fn set(&mut self, cx: &mut Cx, step: usize) {
        self.step = step;
        let (at, marks) = (step as f64 / self.last(), self.last());
        self.draw_slider
            .apply_over(cx, live! { at: (at), marks: (marks) });
        self.draw_slider.redraw(cx);
    }
}

impl Widget for StepSlider {
    fn handle_event(&mut self, cx: &mut Cx, event: &Event, scope: &mut Scope) {
        let area = self.draw_slider.area();
        let abs = match event.hits(cx, area) {
            Hit::FingerDown(finger) => finger.abs,
            Hit::FingerMove(finger) => finger.abs,
            _ => return,
        };
        let rect = area.rect(cx);
        let step = step_at(abs.x - rect.pos.x, rect.size.x, self.steps.max(2) as usize);
        if step != self.step {
            self.set(cx, step);
            cx.widget_action(self.widget_uid(), &scope.path, StepSliderAction::Step(step));
        }
    }

    fn draw_walk(&mut self, cx: &mut Cx2d, _: &mut Scope, walk: Walk) -> DrawStep {
        self.draw_slider.draw_walk(cx, walk);
        DrawStep::done()
    }
}

impl StepSliderRef {
    pub fn set(&self, cx: &mut Cx, step: usize) {
        if let Some(mut inner) = self.borrow_mut()
            && inner.step != step
        {
            inner.set(cx, step);
        }
    }

    /// The stop the user moved the thumb to in this batch.
    pub fn moved(&self, actions: &Actions) -> Option<usize> {
        actions
            .filter_widget_actions(self.widget_uid())
            .filter_map(|action| match action.cast::<StepSliderAction>() {
                StepSliderAction::Step(step) => Some(step),
                StepSliderAction::None => None,
            })
            .last()
    }
}

#[cfg(test)]
mod tests {
    use super::step_at;

    #[test]
    fn a_slider_stops_at_the_nearest_place() {
        // Stops at 14, 89, 164, 239 and 314 of 328 units.
        assert_eq!(step_at(-20.0, 328.0, 5), 0);
        assert_eq!(step_at(50.0, 328.0, 5), 0);
        assert_eq!(step_at(53.0, 328.0, 5), 1);
        assert_eq!(step_at(164.0, 328.0, 5), 2);
        assert_eq!(step_at(500.0, 328.0, 5), 4);
        assert_eq!(step_at(10.0, 0.0, 5), 0);
    }
}
