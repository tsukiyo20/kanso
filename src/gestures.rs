//! Trackpad and wheel gestures, turned into page turns.
//!
//! A scrolling surface reports wheel deltas pixel by pixel, so one flick is
//! dozens of events, and the momentum after the fingers lift is more of
//! them. A paged book wants one page per gesture: the deltas are summed
//! until they pass a threshold, one page turns, and the rest of the stream
//! turns nothing. A stream ends when no event has come for a moment, so the
//! next flick starts counting again.

use std::time::{Duration, Instant};

use nsh_core::WheelDelta;

/// How many points of scrolling turn a page.
const THRESHOLD: f32 = 48.0;
/// How long without an event ends a gesture.
const QUIET: Duration = Duration::from_millis(140);
/// What one line of a notched mouse wheel is taken to be, in points.
const LINE: f32 = 34.0;

/// Turns wheel deltas into page turns.
#[derive(Debug, Clone, Copy)]
pub struct PageTurns {
    /// Scrolling since the gesture started, signed the way the pages go.
    accumulated: f32,
    /// When the last wheel event came.
    last_event: Option<Instant>,
    /// Whether this gesture has already turned its page.
    spent: bool,
    threshold: f32,
    quiet: Duration,
}

impl Default for PageTurns {
    fn default() -> Self {
        Self::new()
    }
}

/// Only deliberate one-finger horizontal flicks turn a page.
pub fn swipe(dx: f32, dy: f32, elapsed: f64, rtl: bool) -> isize {
    if !(0.0..=500.).contains(&elapsed) || dx.abs() < THRESHOLD || dx.abs() < dy.abs() * 1.7 {
        return 0;
    }
    if (dx < 0.) != rtl { 1 } else { -1 }
}

impl PageTurns {
    /// A gesture reader with the reader's threshold and quiet gap.
    pub fn new() -> Self {
        Self {
            accumulated: 0.0,
            last_event: None,
            spent: false,
            threshold: THRESHOLD,
            quiet: QUIET,
        }
    }

    /// A gesture reader with another threshold and quiet gap, for tests.
    #[cfg(test)]
    fn with(threshold: f32, quiet: Duration) -> Self {
        Self {
            threshold,
            quiet,
            ..Self::new()
        }
    }

    /// Feeds a wheel event and answers how many pages to turn. The axis
    /// that moved further is the axis the reader meant: a horizontal flick
    /// across a trackpad turns the page as a vertical one does.
    pub fn wheel(&mut self, delta: WheelDelta, now: Instant) -> isize {
        let horizontal = Self::horizontal(delta);
        let vertical = Self::vertical(delta);
        let movement = if horizontal.abs() >= vertical.abs() {
            horizontal
        } else {
            vertical
        };
        self.feed(movement, now)
    }

    /// Feeds `delta` and answers how many pages to turn: `1` forwards, `-1`
    /// back, `0` for a movement too small to count.
    pub fn feed(&mut self, delta: f32, now: Instant) -> isize {
        // A gap ends the last gesture: fingers that stopped, then moved
        // again, mean a second page.
        let continuing = self
            .last_event
            .is_some_and(|last| now.duration_since(last) < self.quiet);
        self.last_event = Some(now);
        if !continuing {
            self.accumulated = 0.0;
            self.spent = false;
        }
        if self.spent {
            return 0;
        }
        // A flick that changes its mind starts over rather than counting
        // the two directions against each other.
        if self.accumulated != 0.0 && self.accumulated.signum() != delta.signum() {
            self.accumulated = 0.0;
        }
        self.accumulated += delta;
        if self.accumulated.abs() < self.threshold {
            return 0;
        }
        let pages = self.accumulated.signum() as isize;
        self.spent = true;
        self.accumulated = 0.0;
        pages
    }

    /// The horizontal part of a wheel delta as points, keeping the sign.
    pub fn horizontal(delta: WheelDelta) -> f32 {
        match delta {
            WheelDelta::Points(point) => point.x.0,
            WheelDelta::Lines(point) => point.x * LINE,
        }
    }

    /// The vertical part of a wheel delta as points, keeping the sign.
    pub fn vertical(delta: WheelDelta) -> f32 {
        match delta {
            WheelDelta::Points(point) => point.y.0,
            WheelDelta::Lines(point) => point.y * LINE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nsh_core::{Point, Points};

    fn at(millis: u64) -> Instant {
        Instant::now() + Duration::from_millis(millis)
    }

    #[test]
    fn swipe_respects_direction_and_rejects_vertical_or_held_drags() {
        assert_eq!(swipe(-80., 10., 210., false), 1);
        assert_eq!(swipe(80., 10., 210., true), 1);
        assert_eq!(swipe(80., 70., 210., true), 0);
        assert_eq!(swipe(-180., 10., 650., false), 0);
    }

    #[test]
    fn a_small_movement_turns_nothing() {
        let mut turns = PageTurns::new();
        assert_eq!(turns.feed(10.0, at(0)), 0);
        assert_eq!(turns.feed(20.0, at(10)), 0);
    }

    #[test]
    fn a_flick_past_the_threshold_turns_one_page() {
        let mut turns = PageTurns::new();
        assert_eq!(turns.feed(20.0, at(0)), 0);
        assert_eq!(turns.feed(30.0, at(16)), 1);
    }

    #[test]
    fn backwards_is_a_page_back() {
        let mut turns = PageTurns::new();
        assert_eq!(turns.feed(-60.0, at(0)), -1);
    }

    #[test]
    fn the_rest_of_the_flick_is_ignored() {
        let mut turns = PageTurns::new();
        assert_eq!(turns.feed(60.0, at(0)), 1);
        assert_eq!(turns.feed(200.0, at(50)), 0, "momentum");
        assert_eq!(turns.feed(200.0, at(100)), 0, "still the same flick");
    }

    #[test]
    fn a_pause_starts_a_new_flick() {
        let mut turns = PageTurns::new();
        assert_eq!(turns.feed(60.0, at(0)), 1);
        assert_eq!(turns.feed(60.0, at(500)), 1);
    }

    #[test]
    fn a_flick_that_reverses_does_not_count_both_ways() {
        let mut turns = PageTurns::with(50.0, Duration::from_millis(140));
        assert_eq!(turns.feed(40.0, at(0)), 0);
        assert_eq!(turns.feed(-40.0, at(20)), 0, "started over");
        assert_eq!(turns.feed(-20.0, at(40)), -1);
    }

    #[test]
    fn a_notched_wheel_counts_its_lines() {
        let mut turns = PageTurns::new();
        let one_line = WheelDelta::Lines(Point { x: 0.0, y: 1.0 });
        assert_eq!(PageTurns::vertical(one_line), LINE);
        assert_eq!(turns.feed(PageTurns::vertical(one_line), at(0)), 0);
        assert_eq!(turns.feed(PageTurns::vertical(one_line), at(20)), 1);
    }

    #[test]
    fn the_axis_that_moved_further_is_the_one_that_counts() {
        let mut turns = PageTurns::new();
        let mostly_horizontal = WheelDelta::Points(Point {
            x: Points(50.0),
            y: Points(12.0),
        });
        assert_eq!(turns.wheel(mostly_horizontal, at(0)), 1);
        assert_eq!(turns.wheel(mostly_horizontal, at(500)), 1);
        let mostly_vertical = WheelDelta::Points(Point {
            x: Points(-8.0),
            y: Points(-50.0),
        });
        assert_eq!(turns.wheel(mostly_vertical, at(1000)), -1);
    }

    #[test]
    fn horizontal_and_vertical_keep_their_axes() {
        let delta = WheelDelta::Points(Point {
            x: Points(12.0),
            y: Points(-7.0),
        });
        assert_eq!(PageTurns::horizontal(delta), 12.0);
        assert_eq!(PageTurns::vertical(delta), -7.0);
    }
}
