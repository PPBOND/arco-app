//! Which control a finger is on.

use makepad_widgets::*;

/// The touch reduced to the middle of each finger; `None` for every other event.
///
/// Makepad grows each control by the radius of the finger and gives a touch to the first control
/// it asks. The buttons under the composer's text are asked before the text, so they took the taps
/// meant for it: instead of the keyboard came the sheet of the model, and beside the send button
/// the message went out. On Android the radius is in pixels besides, three times too large.
/// Android and iOS go by the middle of the finger, and so does this app. Its controls are as large
/// as a finger needs.
pub fn by_the_middle(event: &Event) -> Option<Event> {
    let Event::TouchUpdate(update) = event else {
        return None;
    };
    let mut update = update.clone();
    for touch in &mut update.touches {
        touch.radius = Vec2d::default();
    }
    Some(Event::TouchUpdate(update))
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use makepad_widgets::makepad_platform::event::{TouchPoint, TouchState, TouchUpdateEvent};

    use super::*;

    #[test]
    fn a_touch_keeps_its_place_and_loses_its_size() {
        let touch = |x: f64, state| TouchPoint {
            state,
            abs: dvec2(x, 775.0),
            time: 1.0,
            uid: x as u64,
            rotation_angle: 0.0,
            force: 1.0,
            radius: dvec2(60.0, 60.0),
            handled: Cell::new(Area::Empty),
            sweep_lock: Cell::new(Area::Empty),
        };
        let event = Event::TouchUpdate(TouchUpdateEvent {
            time: 1.0,
            window_id: CxWindowPool::id_zero(),
            modifiers: Default::default(),
            touches: vec![touch(206.0, TouchState::Start), touch(40.0, TouchState::Move)],
        });
        let Some(Event::TouchUpdate(exact)) = by_the_middle(&event) else {
            panic!("a touch stays a touch");
        };
        let places: Vec<_> = exact
            .touches
            .iter()
            .map(|touch| (touch.uid, touch.abs, touch.radius))
            .collect();
        assert_eq!(
            places,
            [
                (206, dvec2(206.0, 775.0), Vec2d::default()),
                (40, dvec2(40.0, 775.0), Vec2d::default()),
            ]
        );
        assert!(by_the_middle(&Event::Foreground).is_none());
    }
}
