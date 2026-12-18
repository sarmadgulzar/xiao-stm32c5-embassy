//! Twisting the board flat on the desk turns the volume, as in
//! `23-volume-knob`: the gyro's Z rate is added up into an angle, and
//! every `DETENT` degrees of it becomes one Volume Up or Volume Down.

use defmt::info;
use embassy_time::{Duration, Instant, Ticker, Timer};
use xiao_board::imu::Imu;

use crate::{Action, act};

/// Degrees of twist per volume step
const DETENT: f32 = 15.0;
/// Slower than this (degrees/s) counts as still, so gyro error can't creep
const DEAD_BAND: f32 = 3.0;
/// Only while lying flat and face-up (gravity along Z above this, in g)
const FLAT_G: f32 = 0.85;
/// Clockwise (seen from above) is volume up; the gyro counts the other way
const DIRECTION: f32 = -1.0;

const SAMPLE_EVERY: Duration = Duration::from_millis(10);

#[embassy_executor::task]
pub async fn task(mut imu: Imu) {
    info!("Calibrating gyro, keep the board still...");
    Timer::after_millis(200).await;
    let mut bias = 0.0;
    for _ in 0..100 {
        bias += imu.rotation_rate()[2] / 100.0;
        Timer::after(SAMPLE_EVERY).await;
    }
    info!("Gyro bias: {} degrees/s", bias);

    let mut pending = 0.0f32;
    let mut last = Instant::now();
    let mut ticker = Ticker::every(SAMPLE_EVERY);

    loop {
        ticker.next().await;
        let now = Instant::now();
        let dt = (now - last).as_micros() as f32 / 1_000_000.0;
        last = now;

        if imu.acceleration()[2] < FLAT_G {
            pending = 0.0;
            continue;
        }

        let mut rate = (imu.rotation_rate()[2] - bias) * DIRECTION;
        if rate.abs() < DEAD_BAND {
            rate = 0.0;
        }
        pending += rate * dt;

        while pending.abs() >= DETENT {
            if pending > 0.0 {
                pending -= DETENT;
                act(Action::VolumeUp);
            } else {
                pending += DETENT;
                act(Action::VolumeDown);
            }
        }
    }
}
