//! Track only movement actually accepted by the list. The platform reports input
//! times in seconds; animation uses its own monotonic clock after release.
use std::time::{Duration, Instant};

const DRAG_WINDOW: f64 = 0.080;
const MIN_SPEED: f64 = 55.;
const MAX_SPEED: f64 = 3000.;
const DECAY: f64 = 5.8;
const MAX_COAST: Duration = Duration::from_millis(620);
const MAX_RELEASE_PAUSE: f64 = 0.055;

#[derive(Default)]
pub(super) struct Motion {
    drag: Option<Drag>,
    coast: Option<Coast>,
}

struct Coast {
    speed: f64,
    last: Instant,
    end: Instant,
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
        if !(0.0..MAX_RELEASE_PAUSE).contains(&pause) || d.distance.abs() < 8. {
            return false;
        }
        let scale = 1. - ((pause - 0.016).max(0.) / (MAX_RELEASE_PAUSE - 0.016));
        let speed = d.speed * scale;
        if speed.abs() <= MIN_SPEED {
            return false;
        }
        self.coast = Some(Coast { speed, last: now, end: now + MAX_COAST });
        true
    }

    pub fn active(&self) -> bool {
        self.drag.is_some() || self.coast.is_some()
    }

    pub fn coasting(&self) -> bool {
        self.coast.is_some()
    }

    pub fn blocked_at_edge(&self, at_head: bool, at_tail: bool) -> bool {
        self.coast.as_ref().is_some_and(|coast| {
            (at_head && coast.speed > 0.) || (at_tail && coast.speed < 0.)
        })
    }

    pub fn step(&mut self, now: Instant) -> Option<f64> {
        let mut coast = self.coast.take()?;
        if now.saturating_duration_since(coast.last) > Duration::from_millis(120) {
            return None;
        }
        // Integrate only to the deadline, even if a display tick arrives after it.
        let to = now.min(coast.end);
        let dt = to.saturating_duration_since(coast.last).as_secs_f64();
        let next = (coast.speed.abs() * (-DECAY * dt).exp())
            .max(MIN_SPEED)
            .copysign(coast.speed);
        let distance = (coast.speed - next) / DECAY;
        if to < coast.end && next.abs() > MIN_SPEED {
            coast.speed = next;
            coast.last = to;
            self.coast = Some(coast);
        }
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
        assert!(!fling().release(0.08, now));
        let mut m = Motion::default();
        m.begin(0.);
        m.moved(0.01, 2.);
        assert!(!m.release(0.02, now));
        let mut m = fling();
        assert!(m.release(0.02, now));
        assert_eq!(m.step(now + Duration::from_secs(1)), None);
    }

    #[test]
    fn fast_flick_has_a_bounded_tail_at_both_refresh_rates() {
        for sign in [-1., 1.] {
            for dt in [8_333, 16_667] {
                let start = Instant::now();
                let mut motion = Motion::default();
                motion.begin(0.);
                motion.moved(0.01, sign * 80.);
                assert!(motion.release(0.01, start));
                let mut distance = 0.;
                let mut frames = 0;
                while motion.coasting() {
                    frames += 1;
                    let time = start + Duration::from_micros(frames * dt);
                    distance += motion.step(time).unwrap();
                    assert!(frames * dt <= 620_000 + dt);
                }
                assert!(distance.abs() < 520., "{distance}");
                assert_eq!(motion.step(start + Duration::from_secs(1)), None);
            }
        }
    }

    #[test]
    fn an_edge_only_blocks_movement_towards_it() {
        let now = Instant::now();
        let mut older = fling();
        assert!(older.release(0.02, now));
        assert!(older.blocked_at_edge(true, false));
        assert!(!older.blocked_at_edge(false, true));
        let mut newer = Motion::default();
        newer.begin(0.);
        newer.moved(0.01, -20.);
        assert!(newer.release(0.01, now));
        assert!(newer.blocked_at_edge(false, true));
        assert!(!newer.blocked_at_edge(true, false));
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
