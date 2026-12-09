//! The motor task, and the queue of commands it works through

use core::sync::atomic::{AtomicBool, Ordering};

use defmt::info;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use xiao_board::stepper::motion::{self, degrees_to_steps};
use xiao_board::stepper::{MotorStatus, STEPS_PER_TURN, Stepper};

/// Something for the motor to do
#[derive(defmt::Format)]
pub enum Command {
    /// Move by this many half-steps (negative = counter-clockwise)
    MoveBy { steps: i32, rpm: f32 },
    /// Go to this angle from home, the short way round
    GoTo { degrees: f32, rpm: f32 },
    /// Call the current position home
    SetHome,
    /// Switch the coils off
    Release,
}

/// Position and state, written by the motor task and read by the shell
/// and the display
pub static STATUS: MotorStatus = MotorStatus::new();

/// Commands waiting their turn. The shell adds to it and replies straight
/// away, so you can keep typing (or type `stop`) while the motor moves.
///
/// The shell and the motor run at different priorities, so the queue
/// needs a lock that works across interrupts: `CriticalSectionRawMutex`
/// briefly turns interrupts off while it's touched.
pub static QUEUE: Channel<CriticalSectionRawMutex, Command, 8> = Channel::new();

/// Set by the shell to stop the current move early
pub static STOP: AtomicBool = AtomicBool::new(false);

/// Stop the current move and forget the queued ones
pub fn stop() {
    QUEUE.clear();
    STOP.store(true, Ordering::Relaxed);
}

#[embassy_executor::task]
pub async fn run(mut stepper: Stepper) {
    loop {
        let command = QUEUE.receive().await;
        // A stop only applies to moves that were already happening
        STOP.store(false, Ordering::Relaxed);
        info!("Motor: {}", command);

        match command {
            Command::MoveBy { steps, rpm } => {
                motion::move_by(&mut stepper, steps, rpm, Some(&STOP)).await;
            }
            Command::GoTo { degrees, rpm } => {
                let steps = shortest_way(STATUS.snapshot().position, degrees);
                motion::move_by(&mut stepper, steps, rpm, Some(&STOP)).await;
            }
            Command::SetHome => stepper.set_home(),
            Command::Release => stepper.release(),
        }
    }
}

/// Half-steps from `position` to the angle `degrees`, going whichever way
/// round is shorter (at most half a turn)
fn shortest_way(position: i32, degrees: f32) -> i32 {
    let target = degrees_to_steps(degrees).rem_euclid(STEPS_PER_TURN);
    let here = position.rem_euclid(STEPS_PER_TURN);
    let half = STEPS_PER_TURN / 2;
    (target - here + half).rem_euclid(STEPS_PER_TURN) - half
}
