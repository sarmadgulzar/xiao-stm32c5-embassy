//! A 28BYJ-48 stepper motor on a ULN2003 driver board: one turn clockwise,
//! a pause, one turn back, forever, with the shaft's angle on the OLED.
//!
//! The motor driver, the ramped moves and the dial live in the shared
//! `xiao-board` crate (`crates/xiao-board/src/stepper/`), so the other
//! stepper examples use the same code.

#![no_std]
#![no_main]

use defmt::unwrap;
use embassy_executor::{InterruptExecutor, Spawner};
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::interrupt;
use embassy_stm32::interrupt::{InterruptExt, Priority};
use embassy_stm32::time::Hertz;
use embassy_time::{Duration, Ticker, Timer};
use xiao_board::oled;
use xiao_board::stepper::motion::{self, MAX_RPM};
use xiao_board::stepper::{MotorStatus, STEPS_PER_TURN, Stepper, dial};
use {defmt_rtt as _, panic_probe as _};

/// How long to hold still at each end before turning back
const PAUSE: Duration = Duration::from_secs(1);

/// Position and state, written by the motor task and read by `main`
static STATUS: MotorStatus = MotorStatus::new();

/// The motor gets its own executor, run from an interrupt, so it can
/// interrupt `main` whenever a step is due.
///
/// Why: drawing the OLED uses *blocking* I2C, which keeps the CPU busy for
/// about 25 ms per frame. With both tasks on one executor, the motor
/// couldn't step during that time; it fell behind and then rushed the
/// missed steps out back to back, faster than the motor can follow. About
/// a quarter of all steps got lost that way, so a "full turn" only went
/// about 270°.
///
/// The STM32 has no interrupts set aside just for this, but any interrupt
/// can be triggered by software. UART4 isn't used here, so we borrow its
/// interrupt.
static MOTOR_EXECUTOR: InterruptExecutor = InterruptExecutor::new();

// Interrupt handlers must be named exactly after their interrupt, in
// capitals, so silence the usual snake_case naming lint
#[allow(non_snake_case)]
#[interrupt]
unsafe fn UART4() {
    unsafe { MOTOR_EXECUTOR.on_interrupt() }
}

/// One turn clockwise, pause, one turn back, pause, forever
#[embassy_executor::task]
async fn motor(mut stepper: Stepper) {
    loop {
        motion::move_by(&mut stepper, STEPS_PER_TURN, MAX_RPM, None).await;
        Timer::after(PAUSE).await;
        motion::move_by(&mut stepper, -STEPS_PER_TURN, MAX_RPM, None).await;
        Timer::after(PAUSE).await;
    }
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // ULN2003 driver board inputs IN1..IN4
    let stepper = Stepper::new(
        [
            Output::new(p.PA0, Level::Low, Speed::Low),  // IN1 = D0
            Output::new(p.PA9, Level::Low, Speed::Low),  // IN2 = D6
            Output::new(p.PA10, Level::Low, Speed::Low), // IN3 = D7
            Output::new(p.PE2, Level::Low, Speed::Low),  // IN4 = D8
        ],
        &STATUS,
    );

    // OLED on I2C1 (PB6/PB7)
    let mut config = i2c::Config::default();
    config.frequency = Hertz::khz(400);
    let mut display = oled::new(I2c::new_blocking(p.I2C1, p.PB6, p.PB7, config));

    // Start the motor's executor at a higher priority than `main`, which
    // runs in normal (thread) mode below all interrupts
    interrupt::UART4.set_priority(Priority::P6);
    let motor_spawner = MOTOR_EXECUTOR.start(interrupt::UART4);
    motor_spawner.spawn(unwrap!(motor(stepper)));

    // The motor task does all the work; just redraw 10 times a second
    let mut redraw = Ticker::every(Duration::from_millis(100));
    loop {
        dial::draw(&mut display, &STATUS.snapshot());
        redraw.next().await;
    }
}
