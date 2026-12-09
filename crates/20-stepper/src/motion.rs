//! When to step: full turns with a gentle speed-up and slow-down

use embassy_time::{Duration, Instant, Timer};

use crate::status;
use crate::stepper::{Direction, STEPS_PER_TURN, Stepper};

/// Time between half-steps at full speed. 1 ms is 1000 half-steps a
/// second, about 15 RPM: close to the most a 28BYJ-48 manages at 5 V.
/// Much faster and it can't keep up: it buzzes and stalls instead of
/// turning.
const FAST_INTERVAL_US: u64 = 1000;

/// Time between half-steps when starting and stopping. A motor can't jump
/// straight to full speed (the rotor and gears have inertia, and it would
/// skip steps), so each turn speeds up gradually from this, and slows down
/// again at the end.
const SLOW_INTERVAL_US: u64 = 3000;

/// How many half-steps the speed-up (and the slow-down) takes
const RAMP_STEPS: i32 = 300;

/// One full turn. The same number of half-steps either way, so a turn
/// clockwise followed by one counter-clockwise ends exactly where it
/// started.
pub async fn turn(stepper: &mut Stepper, direction: Direction) {
    status::set_moving(Some(direction));
    let mut next = Instant::now();

    for step in 0..STEPS_PER_TURN {
        stepper.step(direction);
        status::record_step(direction);

        // Schedule the next step from when this one was *due*, not from
        // now, so small delays don't add up. But if we're ever late, start
        // again from now: rushing out the missed steps would make the motor
        // skip them.
        next += step_interval(step, STEPS_PER_TURN);
        let now = Instant::now();
        if next < now {
            next = now;
        }
        Timer::at(next).await;
    }

    status::set_moving(None);
}

/// The wait after half-step `step` of a `total`-step move: slow near
/// either end, fast in the middle, with a straight-line ramp in between
fn step_interval(step: i32, total: i32) -> Duration {
    // How far this step is from the nearer end of the move
    let from_end = step.min(total - 1 - step);
    if from_end >= RAMP_STEPS {
        return Duration::from_micros(FAST_INTERVAL_US);
    }
    let slowdown = (SLOW_INTERVAL_US - FAST_INTERVAL_US) * (RAMP_STEPS - from_end) as u64;
    Duration::from_micros(FAST_INTERVAL_US + slowdown / RAMP_STEPS as u64)
}
