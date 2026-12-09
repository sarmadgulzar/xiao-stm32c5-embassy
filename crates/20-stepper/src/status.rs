//! What the motor is doing, shared between the motor task (which writes
//! it) and `main` (which draws it). The two run on different executors, at
//! different priorities, so they can't simply pass values around: plain
//! atomics are the simplest safe way to share a couple of numbers.

use core::sync::atomic::{AtomicI8, AtomicI32, Ordering};

use crate::stepper::Direction;

/// Where the shaft is, in half-steps from where it started. Positive is
/// clockwise.
static POSITION: AtomicI32 = AtomicI32::new(0);

/// 1 = turning clockwise, -1 = counter-clockwise, 0 = holding still
static MOVING: AtomicI8 = AtomicI8::new(0);

/// A copy of the status at one moment, for drawing
pub struct Snapshot {
    pub position: i32,
    /// `None` while holding still between turns
    pub moving: Option<Direction>,
}

pub fn snapshot() -> Snapshot {
    let moving = match MOVING.load(Ordering::Relaxed) {
        1 => Some(Direction::Clockwise),
        -1 => Some(Direction::CounterClockwise),
        _ => None,
    };
    Snapshot {
        position: POSITION.load(Ordering::Relaxed),
        moving,
    }
}

pub fn record_step(direction: Direction) {
    POSITION.fetch_add(direction.sign(), Ordering::Relaxed);
}

pub fn set_moving(moving: Option<Direction>) {
    let value = moving.map_or(0, |direction| direction.sign() as i8);
    MOVING.store(value, Ordering::Relaxed);
}
