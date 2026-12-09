//! Control the 28BYJ-48 stepper from your computer: the XIAO shows up as a
//! USB serial port, and commands like `move 90` or `goto 180` typed in a
//! terminal move the motor. The OLED shows where the shaft is.
//!
//! - `shell`: the commands and their replies
//! - `motor`: the motor task and its queue of commands
//!
//! The motor driver, ramped moves, dial, and USB helpers come from the
//! shared `xiao-board` crate.

#![no_std]
#![no_main]

mod motor;
mod shell;

use defmt::{info, unwrap};
use embassy_executor::{InterruptExecutor, Spawner};
use embassy_futures::join::join3;
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::interrupt::{InterruptExt, Priority};
use embassy_stm32::time::Hertz;
use embassy_stm32::usb::Driver;
use embassy_stm32::{bind_interrupts, interrupt, peripherals, usb};
use embassy_time::{Duration, Ticker};
use embassy_usb::Builder;
use embassy_usb::class::cdc_acm::device::{CdcAcmClass, Config as CdcAcmConfig, State};
use xiao_board::stepper::{Stepper, dial};
use xiao_board::{oled, usb as xiao_usb};
use {defmt_rtt as _, panic_probe as _};

use crate::motor::STATUS;

bind_interrupts!(struct Irqs {
    USB_DRD_FS => usb::InterruptHandler<peripherals::USB>;
});

/// The motor runs on its own, higher-priority executor, so neither the
/// OLED (blocking I2C, ~25 ms a frame) nor USB can delay its steps. See
/// 20-stepper for the full story. UART4's interrupt is unused, so we
/// borrow it.
static MOTOR_EXECUTOR: InterruptExecutor = InterruptExecutor::new();

// Interrupt handlers must be named exactly after their interrupt, in
// capitals, so silence the usual snake_case naming lint
#[allow(non_snake_case)]
#[interrupt]
unsafe fn UART4() {
    unsafe { MOTOR_EXECUTOR.on_interrupt() }
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    // USB needs a 48 MHz clock: the internal oscillator / 3, kept accurate
    // by the CRS (see `xiao_board::usb`)
    let p = embassy_stm32::init(xiao_usb::config());
    xiao_usb::start_crs();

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

    interrupt::UART4.set_priority(Priority::P6);
    let motor_spawner = MOTOR_EXECUTOR.start(interrupt::UART4);
    motor_spawner.spawn(unwrap!(motor::run(stepper)));

    // USB device on the USB-C connector (PA12 = D+, PA11 = D-), as in
    // 15-usb-shell
    let driver = Driver::new(p.USB, p.PA12, p.PA11, Irqs);
    let mut usb_config = embassy_usb::Config::new(0xc0de, 0xcafe);
    usb_config.manufacturer = Some("Embassy");
    usb_config.product = Some("XIAO STM32C5 stepper");
    usb_config.serial_number = Some("12345678");
    usb_config.max_power = 100;

    let mut config_descriptor = [0; 256];
    let mut bos_descriptor = [0; 256];
    let mut control_buf = [0; 64];
    let mut state = State::new();
    let mut builder = Builder::new(
        driver,
        usb_config,
        &mut config_descriptor,
        &mut bos_descriptor,
        &mut [], // no Microsoft OS descriptors
        &mut control_buf,
    );
    let mut serial = CdcAcmClass::new(&mut builder, &mut state, CdcAcmConfig::new());
    let mut usb = builder.build();

    let shell = async {
        loop {
            // Wait for a terminal program to open the port
            serial.wait_connection().await;
            info!("Terminal connected");
            let _ = shell::run(&mut serial).await;
            info!("Terminal disconnected");
        }
    };

    let screen = async {
        let mut redraw = Ticker::every(Duration::from_millis(100));
        loop {
            dial::draw(&mut display, &STATUS.snapshot());
            redraw.next().await;
        }
    };

    // USB, the shell and the screen all run here, taking turns at each
    // `.await`; the motor runs above them on its own executor
    join3(usb.run(), shell, screen).await;
}
