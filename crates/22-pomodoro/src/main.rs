//! A flip-to-focus Pomodoro timer.
//!
//! Turn the board face-down to start a focus session; turn it face-up to
//! pause. When focus ends it chimes and counts down a break. See README.md.

#![no_std]
#![no_main]

mod chime;
mod face;
mod pomodoro;
mod ui;

use defmt::{info, unwrap};
use embassy_executor::Spawner;
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::{OutputType, Pull};
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Async;
use embassy_stm32::time::Hertz;
use embassy_stm32::timer::simple_pwm::{PwmPin, SimplePwm};
use embassy_stm32::{bind_interrupts, peripherals};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_time::{Duration, Instant, Ticker};
use xiao_board::button::{Gesture, next_gesture};
use xiao_board::imu::{Imu, Rate};
use xiao_board::oled;
use {defmt_rtt as _, panic_probe as _};

use crate::chime::CHIME;
use crate::face::{Face, FaceDetector};
use crate::pomodoro::Pomodoro;

bind_interrupts!(struct Irqs {
    EXTI1 => exti::InterruptHandler<peripherals::EXTI1>;
});

/// Gestures from the button task, picked up by the main loop
static GESTURES: Channel<CriticalSectionRawMutex, Gesture, 4> = Channel::new();

/// How often the main loop reads the IMU and redraws
const FRAME: Duration = Duration::from_millis(100);

#[embassy_executor::task]
async fn button_task(mut button: ExtiInput<'static, Async>) {
    loop {
        let gesture = next_gesture(&mut button).await;
        GESTURES.send(gesture).await;
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // OLED on the expansion board: I2C1, D5 = PB6 (SCL), D4 = PB7 (SDA)
    let mut config = i2c::Config::default();
    config.frequency = Hertz::khz(400);
    let mut display = oled::new(I2c::new_blocking(p.I2C1, p.PB6, p.PB7, config));

    // IMU on the XIAO: I2C2, PB3 (SCL), PB4 (SDA). 26 readings a second is
    // plenty to tell which way up the board is.
    let mut config = i2c::Config::default();
    config.frequency = Hertz::khz(400);
    let mut imu = Imu::new(I2c::new_blocking(p.I2C2, p.PB3, p.PB4, config));
    imu.enable_accelerometer(Rate::Hz26);

    // Buzzer on A3 = PA3, driven by TIM2 channel 4 (see 06-pwm-melody)
    let pin = PwmPin::new(p.PA3, OutputType::PushPull);
    let mut pwm = SimplePwm::new(
        p.TIM2,
        None,
        None,
        None,
        Some(pin),
        Hertz(1000),
        Default::default(),
    );
    pwm.ch4().set_duty_cycle_fully_off();
    pwm.ch4().enable();
    spawner.spawn(unwrap!(chime::task(pwm)));

    // Button on D1 = PA1, pressed pulls it low
    let button = ExtiInput::new_async(p.PA1, p.EXTI1, Pull::Up, Irqs);
    spawner.spawn(unwrap!(button_task(button)));

    let mut pomodoro = Pomodoro::new();
    let mut detector = FaceDetector::new();
    let mut screen_on = true;
    let mut ticker = Ticker::every(FRAME);

    info!("Ready: turn the board face-down to start focusing");

    loop {
        let now = Instant::now();
        let mut chime = None;

        let [_x, _y, z] = imu.acceleration();
        if let Some(face) = detector.update(z, now) {
            info!("Turned face {}", face);
            chime = pomodoro.flipped(face, now).or(chime);
        }
        while let Ok(gesture) = GESTURES.try_receive() {
            info!("{}", gesture);
            chime = pomodoro.gesture(gesture).or(chime);
        }
        if let Some(done) = pomodoro.tick(now) {
            info!("{}, {} sessions so far", done, pomodoro.sessions());
            chime = Some(done);
        }
        if let Some(chime) = chime {
            CHIME.signal(chime);
        }

        // Face-down, nobody can see the screen: switch it off rather than
        // light the desk, and skip drawing
        let want_on = detector.face() == Face::Up;
        if want_on != screen_on {
            unwrap!(display.set_display_on(want_on).ok());
            screen_on = want_on;
        }
        if screen_on {
            unwrap!(ui::draw(&mut display, &pomodoro.view(now)).ok());
            unwrap!(display.flush().ok());
        }

        ticker.next().await;
    }
}
