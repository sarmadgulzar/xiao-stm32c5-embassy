//! A 28BYJ-48 stepper motor on a ULN2003 driver board.
//!
//! - this module: the motor itself, one half-step at a time
//! - [`status`]: position and state, readable from any task or priority
//! - [`motion`]: when to step (moves with a speed ramp)
//! - [`dial`]: an OLED dial whose pointer follows the shaft

pub mod dial;
pub mod motion;
pub mod status;

use embassy_stm32::gpio::{Level, Output};

pub use status::{MotorStatus, Snapshot};

/// Half-steps for one turn of the output shaft. The motor itself needs 64
/// half-steps per turn, then a gearbox slows it down. 28BYJ-48s come with
/// two gearboxes: about 63.68:1 (64 × 63.68 ≈ 4076 half-steps per turn)
/// and exactly 64:1 (4096). Which one a motor has only shows over many
/// turns: the difference is under 2° per turn.
///
/// This one: 20 turns of 4076 stopped about 35° short of where they
/// started, which is what 64:1 predicts (20 × 20 steps short ≈ 35°).
/// Reversing landed exactly back at the start, which rules out skipped
/// steps (those would have overshot on the way back).
pub const STEPS_PER_TURN: i32 = 4096;

/// The 28BYJ-48 has 4 coils (A, B, C, D) around a magnet. Switching them
/// on in turn pulls the magnet around. Half-stepping alternates between
/// one coil and two neighbouring coils, which gives 8 positions per cycle
/// instead of 4: smoother, and twice the resolution.
///
/// Each row is one half-step: which of IN1..IN4 (coils A..D) are on.
/// Walking down the table turns the shaft clockwise (looking at the shaft
/// end); walking up turns it counter-clockwise. A → B → C → D turns it
/// counter-clockwise on this motor, so the table runs D → C → B → A.
const HALF_STEPS: [[bool; 4]; 8] = [
    [true, false, false, false], // A
    [true, false, false, true],  // A + D
    [false, false, false, true], // D
    [false, false, true, true],  // D + C
    [false, false, true, false], // C
    [false, true, true, false],  // C + B
    [false, true, false, false], // B
    [true, true, false, false],  // B + A
];

/// Which way to turn, looking at the shaft end
#[derive(Clone, Copy, PartialEq, Eq, defmt::Format)]
pub enum Direction {
    Clockwise,
    CounterClockwise,
}

impl Direction {
    /// +1 for clockwise, -1 for counter-clockwise: how one step changes
    /// the position
    pub fn sign(self) -> i32 {
        match self {
            Direction::Clockwise => 1,
            Direction::CounterClockwise => -1,
        }
    }
}

/// A 28BYJ-48 on a ULN2003 driver board. The ULN2003 does the heavy
/// lifting: each input switches one coil (about 100 mA) to ground, which is
/// far more current than a GPIO pin could supply on its own.
pub struct Stepper {
    /// IN1..IN4 on the driver board
    coils: [Output<'static>; 4],
    /// Which row of `HALF_STEPS` the coils are set to now
    phase: usize,
    /// Where every step gets recorded, for other tasks to read
    status: &'static MotorStatus,
}

impl Stepper {
    /// `coils` are IN1..IN4. `status` is usually a `static`, so a display
    /// task can read it while the motor runs at a different priority.
    pub fn new(coils: [Output<'static>; 4], status: &'static MotorStatus) -> Self {
        Self {
            coils,
            phase: 0,
            status,
        }
    }

    /// Move one half-step. The coils stay on afterwards, so the shaft holds
    /// its position until the next step.
    pub fn step(&mut self, direction: Direction) {
        // Move one row through the table, wrapping around at either end
        self.phase = match direction {
            Direction::Clockwise => (self.phase + 1) % 8,
            Direction::CounterClockwise => (self.phase + 7) % 8,
        };
        for (coil, &on) in self.coils.iter_mut().zip(HALF_STEPS[self.phase].iter()) {
            coil.set_level(if on { Level::High } else { Level::Low });
        }
        self.status.record_step(direction);
    }

    /// Switch all coils off. Holding a position costs about 200 mA and
    /// warms the motor up, so it's worth doing when idle for a while. The
    /// shaft can then be turned by hand, so the position is only
    /// trustworthy again once it's set with [`Stepper::set_home`].
    pub fn release(&mut self) {
        for coil in self.coils.iter_mut() {
            coil.set_low();
        }
        self.status.set_released();
    }

    /// Call the current position home (0)
    pub fn set_home(&mut self) {
        self.status.set_position(0);
    }

    pub fn status(&self) -> &'static MotorStatus {
        self.status
    }
}
