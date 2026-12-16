//! Two-finger scrolling on a trackpad under Wayland, made to feel as it does on macOS.
//!
//! macOS keeps a scroll going after the fingers lift by itself: it sends decaying scroll
//! events, which egui takes as they come. A Wayland compositor only tells that the fingers
//! lifted and leaves the coasting to the program. So this is done here, on the raw input of
//! a frame (`eframe::App::raw_input_hook`), before egui reads it:
//!
//! * the deltas of the fingers are scaled by the speed the user set,
//! * they are marked as a trackpad's, so that egui rubber-bands at the edge of a list,
//! * and when the fingers lift while moving, the scroll coasts on with a decaying speed, as
//!   events marked as momentum, which egui treats as it treats those of macOS.
//!
//! Only precise deltas (`MouseWheelUnit::Point`) are touched: under Wayland those are the
//! fingers' (a mouse wheel reports lines). X11 reports lines for both and never a lift, so
//! nothing changes there.

use eframe::egui::{
    Event, Modifiers, MouseWheelSource, MouseWheelUnit, RawInput, TouchPhase, Vec2,
};
use std::collections::VecDeque;

/// Seconds in which the speed of a coast falls to 1/e; it travels `speed * DECAY` in all.
const DECAY: f32 = 0.4;
/// The speed at the lift is that of the frames of these last seconds.
const WINDOW: f64 = 0.1;
/// Fingers that rested this long (seconds) before they lifted start no coast.
const REST: f64 = 0.05;
/// A lift slower than this (points per second) starts no coast.
const MIN_SPEED: f32 = 150.0;
/// No coast starts faster than this (points per second).
const MAX_SPEED: f32 = 8000.0;
/// A coast ends when less than this (points) is left of it.
const STOP_DISTANCE: f32 = 0.5;
/// After this many seconds without an event of the fingers, egui may have taken the scroll
/// for over (`egui::input_state::wheel_state`): it is told that it goes on.
const REARM: f64 = 0.1;

/// What is known of the trackpad between two frames.
#[derive(Default)]
pub(crate) struct Trackpad {
    /// A lift was reported once: precise deltas are those of fingers. (A device that never
    /// reports one, like a trackpoint, is left as egui takes it.)
    lifts: bool,
    /// What the fingers scrolled in the last frames: (time, length of the frame, delta).
    frames: VecDeque<(f64, f32, Vec2)>,
    /// When the last frame was, and when the fingers last moved.
    last_frame: Option<f64>,
    last_finger: f64,
    /// The modifier keys held when the fingers last moved or lifted.
    modifiers: Modifiers,
    /// The speed of the coast, while there is one (points per second).
    vel: Option<Vec2>,
}

fn wheel(delta: Vec2, phase: TouchPhase, source: MouseWheelSource, modifiers: Modifiers) -> Event {
    Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta,
        phase,
        source,
        modifiers,
    }
}

impl Trackpad {
    /// Rewrite the scroll events of one frame. True while a coast goes on: the next frame
    /// is to be drawn without waiting for input.
    pub(crate) fn pass(&mut self, raw: &mut RawInput, speed: f32) -> bool {
        let now = raw.time.unwrap_or_default();
        let dt = self
            .last_frame
            .map_or(1.0 / 60.0, |t| (now - t) as f32)
            .clamp(0.001, 0.05);
        self.last_frame = Some(now);
        let coasted = self.vel.is_some();
        let mut out = Vec::with_capacity(raw.events.len() + 2);
        let mut moved = Vec2::ZERO;
        // the lift of the fingers, held back until it is known whether a coast follows it
        let mut lift: Option<Event> = None;
        for e in std::mem::take(&mut raw.events) {
            match e {
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta,
                    phase,
                    source: MouseWheelSource::Unknown,
                    modifiers,
                } => {
                    self.modifiers = modifiers;
                    self.stop(&mut out);
                    out.extend(lift.take());
                    let source = if self.lifts {
                        MouseWheelSource::Trackpad
                    } else {
                        MouseWheelSource::Unknown
                    };
                    match phase {
                        TouchPhase::Start | TouchPhase::Move => {
                            // (egui drops the delta of a start, so it is sent after it)
                            if phase == TouchPhase::Start || now - self.last_finger > REARM {
                                out.push(wheel(Vec2::ZERO, TouchPhase::Start, source, modifiers));
                            }
                            self.last_finger = now;
                            let delta = delta * speed;
                            if delta != Vec2::ZERO {
                                moved += delta;
                                out.push(wheel(delta, TouchPhase::Move, source, modifiers));
                            }
                        }
                        TouchPhase::End => {
                            self.lifts = true;
                            lift = Some(wheel(Vec2::ZERO, TouchPhase::End, source, modifiers));
                        }
                        TouchPhase::Cancel => {
                            self.frames.clear();
                            out.push(wheel(Vec2::ZERO, TouchPhase::Cancel, source, modifiers));
                        }
                    }
                }
                e => {
                    // what the user does next ends a coast: a click, a key, a mouse wheel
                    let ends = match &e {
                        Event::MouseWheel { .. }
                        | Event::Touch { .. }
                        | Event::WindowFocused(false) => true,
                        Event::PointerButton { pressed, .. } | Event::Key { pressed, .. } => {
                            *pressed
                        }
                        _ => false,
                    };
                    if ends {
                        self.stop(&mut out);
                        self.frames.clear();
                    }
                    out.push(e);
                }
            }
        }
        if moved != Vec2::ZERO {
            self.frames.push_back((now, dt, moved));
        }
        while self.frames.front().is_some_and(|f| now - f.0 > WINDOW) {
            self.frames.pop_front();
        }
        if let Some(end) = lift {
            // (with Ctrl the fingers zoom: that does not coast)
            self.vel = if self.modifiers.ctrl || self.modifiers.command {
                None
            } else {
                self.lift_speed(now)
            };
            self.frames.clear();
            if self.vel.is_none() {
                out.push(end);
            }
            // else egui hears of no lift: the scroll goes on, as momentum, from the next frame
        } else if coasted && let Some(v) = self.vel {
            let next = v * (-dt / DECAY).exp();
            if next.length() * DECAY < STOP_DISTANCE {
                self.stop(&mut out);
            } else {
                // (the exact way of this frame, whatever its length)
                out.push(wheel(
                    DECAY * (v - next),
                    TouchPhase::Move,
                    MouseWheelSource::Momentum,
                    self.modifiers,
                ));
                self.vel = Some(next);
            }
        }
        raw.events = out;
        self.vel.is_some()
    }

    /// The speed the fingers had when they lifted, where that starts a coast.
    fn lift_speed(&self, now: f64) -> Option<Vec2> {
        if self.frames.len() < 2 || now - self.frames.back()?.0 > REST {
            return None;
        }
        let (time, way) = self
            .frames
            .iter()
            .fold((0.0, Vec2::ZERO), |(t, w), f| (t + f.1, w + f.2));
        let v = way / time;
        let speed = v.length();
        (speed.is_finite() && speed >= MIN_SPEED).then(|| v * (speed.min(MAX_SPEED) / speed))
    }

    /// End the coast, where there is one, and tell egui so.
    fn stop(&mut self, out: &mut Vec<Event>) {
        if self.vel.take().is_some() {
            out.push(wheel(
                Vec2::ZERO,
                TouchPhase::End,
                MouseWheelSource::Momentum,
                self.modifiers,
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{Key, vec2};

    const DT: f64 = 1.0 / 60.0;

    fn finger(delta: Vec2, phase: TouchPhase) -> Event {
        wheel(delta, phase, MouseWheelSource::Unknown, Modifiers::NONE)
    }

    /// One frame at `frame` with these events: what egui is given, and whether a coast goes on.
    fn pass(t: &mut Trackpad, frame: u32, events: Vec<Event>, speed: f32) -> (Vec<Event>, bool) {
        let mut raw = RawInput {
            time: Some(f64::from(frame) * DT),
            events,
            ..Default::default()
        };
        let on = t.pass(&mut raw, speed);
        (raw.events, on)
    }

    /// The fingers scroll `per_frame` in each of ten frames (from frame 1 on).
    fn swipe(t: &mut Trackpad, per_frame: f32) {
        pass(t, 0, vec![finger(Vec2::ZERO, TouchPhase::Start)], 1.0);
        for f in 1..=10 {
            pass(
                t,
                f,
                vec![finger(vec2(0.0, per_frame), TouchPhase::Move)],
                1.0,
            );
        }
    }

    fn deltas(events: &[Event], of: MouseWheelSource) -> f32 {
        events
            .iter()
            .map(|e| {
                if let Event::MouseWheel { delta, source, .. } = e
                    && *source == of
                {
                    delta.y
                } else {
                    0.0
                }
            })
            .sum()
    }

    fn has(events: &[Event], phase: TouchPhase, of: MouseWheelSource) -> bool {
        events.iter().any(|e| matches!(e, Event::MouseWheel { phase: p, source, .. } if *p == phase && *source == of))
    }

    #[test]
    fn the_fingers_scroll_at_the_speed_set_and_are_a_trackpad_once_a_lift_was_seen() {
        let mut t = Trackpad::default();
        // (a start with a delta: egui would drop the delta, so it follows as a move)
        let (ev, on) = pass(
            &mut t,
            0,
            vec![finger(vec2(0.0, 4.0), TouchPhase::Start)],
            2.0,
        );
        assert!(!on && has(&ev, TouchPhase::Start, MouseWheelSource::Unknown));
        assert_eq!(deltas(&ev, MouseWheelSource::Unknown), 8.0);
        pass(&mut t, 1, vec![finger(Vec2::ZERO, TouchPhase::End)], 2.0);
        let (ev, _) = pass(
            &mut t,
            30,
            vec![finger(vec2(0.0, 3.0), TouchPhase::Start)],
            2.0,
        );
        assert_eq!(deltas(&ev, MouseWheelSource::Trackpad), 6.0);
    }

    #[test]
    fn a_lift_in_motion_coasts_on_and_comes_to_rest() {
        let mut t = Trackpad::default();
        swipe(&mut t, 20.0); // 1200 points a second
        let (ev, on) = pass(&mut t, 11, vec![finger(Vec2::ZERO, TouchPhase::End)], 1.0);
        // egui hears of no lift: the scroll goes on
        assert!(
            on && !has(&ev, TouchPhase::End, MouseWheelSource::Unknown)
                && !has(&ev, TouchPhase::End, MouseWheelSource::Trackpad)
        );
        let (mut way, mut frame, mut last) = (0.0, 12, vec![]);
        while t.vel.is_some() {
            assert!(frame < 1000, "a coast ends");
            let (ev, _) = pass(&mut t, frame, vec![], 1.0);
            let step = deltas(&ev, MouseWheelSource::Momentum);
            assert!(step >= 0.0);
            way += step;
            frame += 1;
            last = ev;
        }
        assert!(has(&last, TouchPhase::End, MouseWheelSource::Momentum));
        assert!((way - 1200.0 * DECAY).abs() < 2.0, "{way}");
        assert!(pass(&mut t, frame, vec![], 1.0).0.is_empty());
    }

    #[test]
    fn fingers_that_rested_or_were_slow_or_zoomed_start_no_coast() {
        let lift = || vec![finger(Vec2::ZERO, TouchPhase::End)];
        let mut t = Trackpad::default();
        swipe(&mut t, 20.0);
        let (ev, on) = pass(&mut t, 20, lift(), 1.0); // (lifted nine frames after the last move)
        assert!(!on && ev.len() == 1 && has(&ev, TouchPhase::End, MouseWheelSource::Unknown));

        let mut t = Trackpad::default();
        swipe(&mut t, 1.0); // 60 points a second
        assert!(!pass(&mut t, 11, lift(), 1.0).1);

        let mut t = Trackpad::default();
        swipe(&mut t, 20.0);
        let (ev, on) = pass(
            &mut t,
            11,
            vec![wheel(
                Vec2::ZERO,
                TouchPhase::End,
                MouseWheelSource::Unknown,
                Modifiers::CTRL,
            )],
            1.0,
        );
        assert!(!on && ev.len() == 1);
    }

    #[test]
    fn a_key_a_click_or_a_new_scroll_ends_a_coast() {
        let key = Event::Key {
            key: Key::A,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        for stopper in [
            key,
            finger(vec2(0.0, -2.0), TouchPhase::Start),
            Event::WindowFocused(false),
        ] {
            let mut t = Trackpad::default();
            swipe(&mut t, 20.0);
            pass(&mut t, 11, vec![finger(Vec2::ZERO, TouchPhase::End)], 1.0);
            assert!(pass(&mut t, 12, vec![], 1.0).1);
            let (ev, on) = pass(&mut t, 13, vec![stopper], 1.0);
            assert!(!on, "{ev:?}");
            // egui is told of the end before it sees what ended it, and gets no more momentum
            assert!(
                matches!(
                    ev[0],
                    Event::MouseWheel {
                        phase: TouchPhase::End,
                        source: MouseWheelSource::Momentum,
                        ..
                    }
                ),
                "{ev:?}"
            );
            assert_eq!(deltas(&ev, MouseWheelSource::Momentum), 0.0);
            assert!(!pass(&mut t, 14, vec![], 1.0).1);
        }
    }

    #[test]
    fn a_mouse_wheel_is_left_as_it_is() {
        let mut t = Trackpad::default();
        let line = Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: vec2(0.0, 1.0),
            phase: TouchPhase::Move,
            source: MouseWheelSource::Unknown,
            modifiers: Modifiers::NONE,
        };
        let (ev, on) = pass(&mut t, 0, vec![line.clone()], 3.0);
        assert!(!on);
        assert_eq!(ev, vec![line]);
    }
}
