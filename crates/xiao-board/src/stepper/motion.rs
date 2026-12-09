//! When to step: moves with a gentle speed-up and slow-down

use core::sync::atomic::{AtomicBool, Ordering};

use embassy_time::{Duration, Instant, Timer};

use super::{Direction, STEPS_PER_TURN, Stepper};

/// Top speed. At 15 RPM a half-step comes about every millisecond: close
/// to the most a 28BYJ-48 manages at 5 V. Much faster and it can't keep
/// up: it buzzes and stalls instead of turning.
pub const MAX_RPM: f32 = 15.0;

/// Time between half-steps when starting and stopping. A motor can't jump
/// straight to full speed (the rotor and gears have inertia, and it would
/// skip steps), so each move speeds up gradually from this, and slows down
/// again at the end.
const START_INTERVAL_US: u64 = 3000;

/// How many half-steps the speed-up (and the slow-down) takes
const RAMP_STEPS: i32 = 300;

/// Move `steps` half-steps (negative for counter-clockwise) at up to `rpm`.
///
/// If `stop` is given and gets set during the move, the motor slows down
/// and stops early, as quickly as it safely can. Returns how many
/// half-steps it actually moved (with the same sign as `steps`).
pub async fn move_by(
    stepper: &mut Stepper,
    steps: i32,
    rpm: f32,
    stop: Option<&AtomicBool>,
) -> i32 {
    let direction = if steps >= 0 {
        Direction::Clockwise
    } else {
        Direction::CounterClockwise
    };
    let mut total = steps.abs();
    let cruise_us = cruise_interval_us(rpm);
    let mut step = 0;
    let mut next = Instant::now();

    if total > 0 {
        stepper.status().set_moving(direction);
    }

    while step < total {
        stepper.step(direction);

        // Asked to stop: shorten the move so it ends with a slow-down as
        // long as the speed-up was (or right away, if barely started)
        if stop.is_some_and(|stop| stop.load(Ordering::Relaxed)) {
            total = total.min(step + 1 + step.min(RAMP_STEPS));
        }

        // Schedule the next step from when this one was *due*, not from
        // now, so small delays don't add up. But if we're ever late, start
        // again from now: rushing out the missed steps would make the motor
        // skip them.
        next += step_interval(step, total, cruise_us);
        let now = Instant::now();
        if next < now {
            next = now;
        }
        Timer::at(next).await;
        step += 1;
    }

    // The coils stay on, so the shaft holds its position
    stepper.status().set_holding();
    step * direction.sign()
}

/// Half-steps for an angle in degrees, rounded to the nearest
pub fn degrees_to_steps(degrees: f32) -> i32 {
    libm::roundf(degrees * STEPS_PER_TURN as f32 / 360.0) as i32
}

/// Time between half-steps at a steady `rpm`
fn cruise_interval_us(rpm: f32) -> u64 {
    let rpm = rpm.clamp(0.1, MAX_RPM);
    (60_000_000.0 / (rpm * STEPS_PER_TURN as f32)) as u64
}

/// The wait after half-step `step` of a `total`-step move: slow near
/// either end, `cruise_us` in the middle, with a straight-line ramp in
/// between. Slow speeds don't need a ramp at all.
fn step_interval(step: i32, total: i32, cruise_us: u64) -> Duration {
    let start_us = START_INTERVAL_US.max(cruise_us);
    // How far this step is from the nearer end of the move
    let from_end = step.min(total - 1 - step).max(0);
    if from_end >= RAMP_STEPS {
        return Duration::from_micros(cruise_us);
    }
    let slowdown = (start_us - cruise_us) * (RAMP_STEPS - from_end) as u64;
    Duration::from_micros(cruise_us + slowdown / RAMP_STEPS as u64)
}
