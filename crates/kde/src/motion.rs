//! Values that change over time. Everything is computed from the clock, so a late frame never slows
//! the motion down, and input never waits for it.

use std::time::Instant;

/// The two points of a CSS `cubic-bezier`. The middle ones may go over 1: that is the bounce.
#[derive(Clone, Copy)]
pub struct Curve(f32, f32, f32, f32);

pub const LINEAR: Curve = Curve(0.0, 0.0, 1.0, 1.0);
pub const EASE: Curve = Curve(0.25, 0.1, 0.25, 1.0);

/// What moves, how long that takes in milliseconds, and how.
pub const PANEL: (f32, Curve) = (320.0, Curve(0.24, 1.22, 0.36, 1.0));
pub const CLIPS: (f32, Curve) = (320.0, Curve(0.24, 1.2, 0.36, 1.0));
pub const HIGHLIGHT: (f32, Curve) = (240.0, Curve(0.24, 1.3, 0.36, 1.0));
pub const COLOR: (f32, Curve) = (200.0, EASE);
pub const SCREEN: (f32, Curve) = (220.0, EASE);
/// Between two clips that fan out.
pub const STAGGER: f32 = 12.0;

impl Curve {
    fn at(self, x: f32) -> f32 {
        let Self(x1, y1, x2, y2) = self;
        let bezier = |a: f32, b: f32, t: f32| {
            let u = 1.0 - t;
            3.0 * u * u * t * a + 3.0 * u * t * t * b + t * t * t
        };
        // x only grows with t, so halving finds it.
        let (mut low, mut high) = (0.0, 1.0);
        for _ in 0..16 {
            let middle = (low + high) / 2.0;
            if bezier(x1, x2, middle) < x { low = middle } else { high = middle }
        }
        bezier(y1, y2, (low + high) / 2.0)
    }
}

#[derive(Clone, Copy)]
pub struct Tween {
    from: f32,
    to: f32,
    start: Instant,
    delay: f32,
    how: (f32, Curve),
}

impl Tween {
    pub fn still(value: f32, now: Instant) -> Self {
        Self { from: value, to: value, start: now, delay: 0.0, how: (0.0, LINEAR) }
    }

    /// Go on to another value from wherever it is now.
    pub fn go(&mut self, to: f32, now: Instant, how: (f32, Curve)) {
        if self.to != to {
            *self = Self { from: self.at(now), to, start: now, delay: 0.0, how };
        }
    }

    pub fn delayed(mut self, milliseconds: f32) -> Self {
        self.delay = milliseconds;
        self
    }

    pub fn target(&self) -> f32 {
        self.to
    }

    pub fn at(&self, now: Instant) -> f32 {
        let passed = now.saturating_duration_since(self.start).as_secs_f32() * 1000.0 - self.delay;
        match passed {
            _ if passed >= self.how.0 => self.to,
            _ if passed <= 0.0 => self.from,
            _ => self.from + (self.to - self.from) * self.how.1.at(passed / self.how.0),
        }
    }

    pub fn moves(&self, now: Instant) -> bool {
        self.from != self.to
            && now.saturating_duration_since(self.start).as_secs_f32() * 1000.0 < self.delay + self.how.0
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn a_reversed_motion_goes_on_from_where_it_is() {
        let start = Instant::now();
        let after = |milliseconds| start + Duration::from_millis(milliseconds);
        let mut tween = Tween::still(0.0, start);
        tween.go(1.0, start, (400.0, LINEAR));
        assert!((tween.at(after(100)) - 0.25).abs() < 0.01);
        tween.go(0.0, after(100), (200.0, LINEAR));
        assert!((tween.at(after(100)) - 0.25).abs() < 0.01, "no jump");
        assert!(tween.moves(after(200)) && !tween.moves(after(300)));
        assert_eq!(tween.at(after(300)), 0.0);
    }

    #[test]
    fn the_curves_are_those_of_css() {
        assert!((EASE.at(0.5) - 0.8024).abs() < 0.001);
        assert!((LINEAR.at(0.3) - 0.3).abs() < 0.001);
        let top = (0..100).map(|step| HIGHLIGHT.1.at(step as f32 / 100.0)).fold(0.0, f32::max);
        assert!(top > 1.0, "it goes a little too far and comes back");
    }
}
