//! Track only movement actually accepted by the list. The platform reports input
//! times in seconds; animation uses its own monotonic clock after release.
use std::time::Instant;

const DRAG_WINDOW: f64 = 0.080;
const MIN_SPEED: f64 = 35.;
const MAX_SPEED: f64 = 5200.;
const DECAY: f64 = 3.6;

#[derive(Default)]
pub(super) struct Motion {
    drag: Option<Drag>,
    speed: f64,
    last: Option<Instant>,
}

struct Drag {
    time: f64,
    distance: f64,
    speed: f64,
    pending: f64,
}

impl Motion {
    pub fn begin(&mut self, time: f64) {
        *self = Self {
            drag: Some(Drag {
                time,
                distance: 0.,
                speed: 0.,
                pending: 0.,
            }),
            ..Self::default()
        };
    }

    pub fn moved(&mut self, time: f64, dy: f64) {
        let Some(d) = &mut self.drag else { return };
        if dy == 0. || !dy.is_finite() {
            return;
        }
        let dt = time - d.time;
        if dt < 0. || dt > DRAG_WINDOW || d.speed * dy < 0. {
            d.speed = 0.;
            d.distance = 0.;
            d.pending = 0.;
        }
        d.distance += dy;
        d.pending += dy;
        // Coalesced samples can share a millisecond timestamp.
        if dt <= 0. {
            return;
        }
        let v = (d.pending / dt).clamp(-MAX_SPEED, MAX_SPEED);
        d.pending = 0.;
        d.time = time;
        if dt > DRAG_WINDOW {
            return;
        }
        let weight = if d.speed == 0. {
            1.
        } else {
            1. - (-dt / 0.028).exp()
        };
        d.speed += (v - d.speed) * weight;
    }

    pub fn release(&mut self, time: f64, now: Instant) -> bool {
        let Some(d) = self.drag.take() else {
            return false;
        };
        let pause = time - d.time;
        if !(0.0..DRAG_WINDOW).contains(&pause) || d.distance.abs() < 8. {
            return false;
        }
        self.speed = d.speed * (1. - ((pause - 0.016).max(0.) / (DRAG_WINDOW - 0.016)));
        if self.speed.abs() < MIN_SPEED {
            return false;
        }
        self.last = Some(now);
        true
    }

    pub fn active(&self) -> bool {
        self.drag.is_some() || self.last.is_some()
    }

    pub fn step(&mut self, now: Instant) -> Option<f64> {
        let dt = now.saturating_duration_since(self.last?).as_secs_f64();
        if dt > 0.120 || self.speed.abs() <= MIN_SPEED {
            self.last = None;
            return None;
        }
        // Integrate v(t) exactly so a long frame covers the same distance as two
        // shorter ones. End precisely at the cutoff, even between display ticks.
        let next = (self.speed.abs() * (-DECAY * dt).exp())
            .max(MIN_SPEED)
            .copysign(self.speed);
        let distance = (self.speed - next) / DECAY;
        self.speed = next;
        self.last = Some(now);
        Some(distance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn fling() -> Motion {
        let mut m = Motion::default();
        m.begin(0.);
        m.moved(0.01, 16.);
        m.moved(0.02, 16.);
        m
    }

    #[test]
    fn refresh_rate_and_frame_spacing_do_not_change_distance() {
        let run = |ticks: &[u64]| {
            let start = Instant::now();
            let mut m = fling();
            assert!(m.release(0.02, start));
            let mut sum = 0.;
            let mut t = 0;
            for dt in ticks.iter().cycle().take(400) {
                t += dt;
                let Some(d) = m.step(start + Duration::from_micros(t)) else {
                    break;
                };
                sum += d;
            }
            assert!(!m.active());
            sum
        };
        let distance = run(&[16667]);
        for ticks in [&[8333][..], &[11111], &[8300, 24000, 9200, 17000]] {
            assert!((run(ticks) - distance).abs() < 0.01);
        }
    }

    #[test]
    fn a_hold_tap_or_paused_app_does_not_coast() {
        let now = Instant::now();
        assert!(!fling().release(0.15, now));
        let mut m = Motion::default();
        m.begin(0.);
        m.moved(0.01, 2.);
        assert!(!m.release(0.02, now));
        let mut m = fling();
        assert!(m.release(0.02, now));
        assert_eq!(m.step(now + Duration::from_secs(1)), None);
    }

    #[test]
    fn reversal_duplicate_times_and_new_touch_are_safe() {
        let now = Instant::now();
        let mut m = fling();
        m.moved(0.02, -6.);
        m.moved(0.03, -10.);
        assert!(m.release(0.03, now));
        let dy = m.step(now + Duration::from_millis(16)).unwrap();
        assert!(dy < 0. && dy.is_finite());
        m.begin(0.04);
        assert_eq!(m.step(now + Duration::from_millis(32)), None);
    }
}
