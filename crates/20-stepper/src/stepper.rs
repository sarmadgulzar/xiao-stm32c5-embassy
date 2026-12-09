//! The 28BYJ-48 motor itself: which coils to switch on for each step.
//! Nothing here knows about time; `motion` decides when to step.

use embassy_stm32::gpio::{Level, Output};

/// Half-steps for one turn of the output shaft. The motor itself needs 64
/// half-steps per turn, and a gearbox slows it down by about 63.68:1, so
/// one shaft turn is 64 × 63.68 ≈ 4076. (It's often quoted as 4096, from
/// rounding the gear ratio to 64:1, but then the angle drifts by about
/// half a degree per turn.) Measured on this motor: about 4000, within the
/// accuracy of pressing a button by hand.
pub const STEPS_PER_TURN: i32 = 4076;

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
#[derive(Clone, Copy, PartialEq, Eq)]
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
}

impl Stepper {
    pub fn new(coils: [Output<'static>; 4]) -> Self {
        Self { coils, phase: 0 }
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
    }
}
