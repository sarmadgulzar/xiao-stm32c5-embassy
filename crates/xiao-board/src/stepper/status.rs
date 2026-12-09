//! What the motor is doing, shared between the motor task (which writes
//! it) and others, like a display or a shell (which read it). They often
//! run on different executors at different priorities, so they can't
//! simply pass values around: plain atomics are the simplest safe way to
//! share a couple of numbers.

use core::sync::atomic::{AtomicI8, AtomicI32, Ordering};

use super::{Direction, STEPS_PER_TURN};

/// Meant to live in a `static`: `static STATUS: MotorStatus = MotorStatus::new();`
pub struct MotorStatus {
    /// Where the shaft is, in half-steps from home. Positive is clockwise.
    position: AtomicI32,
    /// See the `STATE_*` values
    state: AtomicI8,
}

const STATE_OFF: i8 = 0;
const STATE_HOLDING: i8 = 1;
const STATE_CLOCKWISE: i8 = 2;
const STATE_COUNTER_CLOCKWISE: i8 = 3;

/// What the motor is doing
#[derive(Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum State {
    /// Coils off: no holding force, and the shaft can be turned by hand
    Off,
    /// Coils on, standing still
    Holding,
    Moving(Direction),
}

/// A copy of the status at one moment
#[derive(Clone, Copy)]
pub struct Snapshot {
    pub position: i32,
    pub state: State,
}

impl Snapshot {
    /// The angle within the current turn, 0..360, clockwise from home
    pub fn degrees(&self) -> f32 {
        let turns = self.position as f32 / STEPS_PER_TURN as f32;
        (turns - libm::floorf(turns)) * 360.0
    }
}

impl MotorStatus {
    pub const fn new() -> Self {
        Self {
            position: AtomicI32::new(0),
            state: AtomicI8::new(STATE_OFF),
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        let state = match self.state.load(Ordering::Relaxed) {
            STATE_HOLDING => State::Holding,
            STATE_CLOCKWISE => State::Moving(Direction::Clockwise),
            STATE_COUNTER_CLOCKWISE => State::Moving(Direction::CounterClockwise),
            _ => State::Off,
        };
        Snapshot {
            position: self.position.load(Ordering::Relaxed),
            state,
        }
    }

    pub(super) fn record_step(&self, direction: Direction) {
        self.position.fetch_add(direction.sign(), Ordering::Relaxed);
    }

    pub(super) fn set_position(&self, position: i32) {
        self.position.store(position, Ordering::Relaxed);
    }

    pub(super) fn set_moving(&self, direction: Direction) {
        let state = match direction {
            Direction::Clockwise => STATE_CLOCKWISE,
            Direction::CounterClockwise => STATE_COUNTER_CLOCKWISE,
        };
        self.state.store(state, Ordering::Relaxed);
    }

    pub(super) fn set_holding(&self) {
        self.state.store(STATE_HOLDING, Ordering::Relaxed);
    }

    pub(super) fn set_released(&self) {
        self.state.store(STATE_OFF, Ordering::Relaxed);
    }
}

impl Default for MotorStatus {
    fn default() -> Self {
        Self::new()
    }
}
