//! Turning the board into knob steps.
//!
//! The gyroscope's Z axis measures how fast the board spins flat on the
//! desk. Adding that up over time gives the angle turned (as in
//! `16-gyro-dial`), and every `DETENT` degrees of it becomes one Volume
//! Up or Volume Down, like the clicks of a real knob.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use defmt::info;
use embassy_time::{Duration, Instant, Ticker, Timer};
use xiao_board::imu::Imu;

use crate::{ACTIONS, Action, CLICK, CONNECTED};

/// Degrees of turn per volume step. macOS has 16 steps from silent to
/// full, so this makes the whole range a 240-degree twist.
const DETENT: f32 = 15.0;

/// Rotation slower than this (degrees/s) counts as standing still. It
/// stops the leftover gyro error from creeping the volume up or down on
/// its own, and you can't turn a knob this slowly anyway.
const DEAD_BAND: f32 = 3.0;

/// Gravity along Z above this (in g) counts as lying flat, face-up.
/// Picked up or tilted, the board isn't a knob and turns are ignored.
const FLAT_G: f32 = 0.85;

/// +1.0 if turning the board clockwise (seen from above) should be
/// Volume Up. The gyro counts anticlockwise as positive, so flip it.
const DIRECTION: f32 = -1.0;

const SAMPLE_EVERY: Duration = Duration::from_millis(10);

/// The knob's angle in degrees, for drawing (an f32 stored as its bits)
pub static ANGLE: AtomicU32 = AtomicU32::new(0);

/// Whether the board is lying flat, for drawing
pub static FLAT: AtomicBool = AtomicBool::new(true);

/// Still measuring the gyro's resting error at startup
pub static CALIBRATING: AtomicBool = AtomicBool::new(true);

#[embassy_executor::task]
pub async fn task(mut imu: Imu) {
    // Even sitting still, the gyro reads slightly off zero (its "bias").
    // Measure it for a second and subtract it from every reading.
    info!("Calibrating gyro, keep the board still...");
    Timer::after_millis(200).await;
    let mut bias = 0.0;
    for _ in 0..100 {
        bias += imu.rotation_rate()[2] / 100.0;
        Timer::after(SAMPLE_EVERY).await;
    }
    CALIBRATING.store(false, Ordering::Relaxed);
    info!("Gyro bias: {} degrees/s", bias);

    let mut angle = 0.0f32;
    // Turn since the last step, carried over so slow turns still add up
    let mut pending = 0.0f32;
    let mut last = Instant::now();
    let mut ticker = Ticker::every(SAMPLE_EVERY);

    loop {
        ticker.next().await;
        let now = Instant::now();
        let dt = (now - last).as_micros() as f32 / 1_000_000.0;
        last = now;

        let flat = imu.acceleration()[2] > FLAT_G;
        FLAT.store(flat, Ordering::Relaxed);
        if !flat {
            pending = 0.0;
            continue;
        }

        let mut rate = (imu.rotation_rate()[2] - bias) * DIRECTION;
        if rate.abs() < DEAD_BAND {
            rate = 0.0;
        }
        angle += rate * dt;
        pending += rate * dt;
        ANGLE.store(angle.to_bits(), Ordering::Relaxed);

        while pending.abs() >= DETENT {
            let action = if pending > 0.0 {
                pending -= DETENT;
                Action::VolumeUp
            } else {
                pending += DETENT;
                Action::VolumeDown
            };
            // Only queue steps something is listening for, and drop them
            // rather than wait if a very fast spin fills the queue
            if CONNECTED.load(Ordering::Relaxed) {
                let _ = ACTIONS.try_send(action);
                CLICK.signal(());
            }
        }
    }
}
