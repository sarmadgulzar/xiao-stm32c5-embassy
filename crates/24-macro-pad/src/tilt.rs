//! Tilt as a joystick: tilting past a threshold gives one step, and
//! holding it there can give more, faster the further it's tilted.
//!
//! Tilts are in g from level: sin(angle), so 0.1 g is about 6°, 0.2 g
//! about 12°, 0.35 g about 20° and 0.5 g 30°.

use embassy_time::{Duration, Instant};

/// How far to tilt for each thing an axis does
pub struct Thresholds {
    /// Past this counts as pushing the joystick
    pub push: f32,
    /// Back under this counts as let go. Lower than `push`, so a tilt right
    /// at the threshold doesn't flicker between the two.
    pub release: f32,
    /// Holding past this repeats faster. `None`: holding never repeats.
    pub fast: Option<f32>,
}

const FIRST_REPEAT: Duration = Duration::from_millis(500);
const SLOW_REPEAT: Duration = Duration::from_millis(300);
const FAST_REPEAT: Duration = Duration::from_millis(120);

pub struct Axis {
    thresholds: Thresholds,
    /// While pushed: when to step again
    next: Option<Instant>,
}

impl Axis {
    pub const fn new(thresholds: Thresholds) -> Self {
        Self {
            thresholds,
            next: None,
        }
    }

    /// Tilted past the push threshold and not yet back
    pub fn is_pushed(&self) -> bool {
        self.next.is_some()
    }

    /// Feed in a tilt; returns -1 or +1 on a step, 0 otherwise
    pub fn update(&mut self, tilt: f32, now: Instant) -> i32 {
        let t = &self.thresholds;
        let sign = if tilt > 0.0 { 1 } else { -1 };
        match self.next {
            None if tilt.abs() > t.push => {
                self.next = Some(now + FIRST_REPEAT);
                sign
            }
            Some(_) if tilt.abs() < t.release => {
                self.next = None;
                0
            }
            Some(at) if now >= at => match t.fast {
                Some(fast) => {
                    let gap = if tilt.abs() > fast {
                        FAST_REPEAT
                    } else {
                        SLOW_REPEAT
                    };
                    self.next = Some(now + gap);
                    sign
                }
                None => 0,
            },
            _ => 0,
        }
    }
}
