#![no_std]
#![no_main]

use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use defmt::{info, unwrap};
use embassy_executor::Spawner;
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::Pull;
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::{Async, Blocking};
use embassy_stm32::time::Hertz;
use embassy_stm32::{bind_interrupts, dma, peripherals};
use embassy_time::{Duration, Instant, Ticker, Timer};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::FONT_6X10;
// The ISO 8859-1 fonts add accented letters and symbols like the degree sign
use embedded_graphics::mono_font::iso_8859_1::FONT_10X20;
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, Line, PrimitiveStyle};
use embedded_graphics::text::{Baseline, Text};
use heapless::String;
use ssd1306::Ssd1306Async;
use ssd1306::prelude::*;
use {defmt_rtt as _, panic_probe as _};

bind_interrupts!(struct Irqs {
    I2C1_EV => i2c::EventInterruptHandler<peripherals::I2C1>;
    I2C1_ERR => i2c::ErrorInterruptHandler<peripherals::I2C1>;
    LPDMA1_CH0 => dma::InterruptHandler<peripherals::LPDMA1_CH0>;
    LPDMA1_CH1 => dma::InterruptHandler<peripherals::LPDMA1_CH1>;
    EXTI1 => exti::InterruptHandler<peripherals::EXTI1>;
});

/// The LSM6DS3TR-C on the XIAO
const IMU_ADDR: u8 = 0x6A;
const WHO_AM_I: u8 = 0x0F;
const CTRL2_G: u8 = 0x11; // gyroscope speed and range
const CTRL3_C: u8 = 0x12;
const OUTZ_L_G: u8 = 0x26; // Z rotation rate, low byte then high byte

/// At the ±250 degrees/second range, one count is 8.75 thousandths of a
/// degree per second
const DPS_PER_COUNT: f32 = 8.75 / 1000.0;

/// How often the gyro task reads the rotation rate
const SAMPLE_EVERY: Duration = Duration::from_millis(10);

/// +1.0 if turning the board clockwise turns the dial clockwise; set to
/// -1.0 if it turns the wrong way
const DIRECTION: f32 = -1.0;

/// The current angle in degrees, shared from the gyro task to the display.
/// There's no atomic f32, but an f32 is just 32 bits, so store its bits in
/// an AtomicU32 (`to_bits` / `from_bits` convert without changing them).
static ANGLE: AtomicU32 = AtomicU32::new(0);

/// Set by the button task, cleared by the gyro task once it has zeroed
static ZERO_REQUESTED: AtomicBool = AtomicBool::new(false);

/// Read the Z rotation rate 100 times a second and add it up into an angle.
///
/// A gyroscope measures how fast it's turning, not which way it's facing.
/// Turning at 90 degrees/second for half a second turns it 45 degrees, so
/// the angle is the sum of (rate x time) over every reading.
#[embassy_executor::task]
async fn gyro_task(mut imu: I2c<'static, Blocking, i2c::Master>) {
    // Calibrate: even sitting still, a gyro reads a little above or below
    // zero (its "bias"). Added up 100 times a second, even 0.5 degrees/s
    // would turn the dial 30 degrees a minute, so measure it and subtract it.
    info!("Calibrating gyro, keep the board still...");
    Timer::after_millis(200).await; // let the first readings settle
    let mut bias = 0.0;
    for _ in 0..100 {
        bias += read_rate(&mut imu) / 100.0;
        Timer::after(SAMPLE_EVERY).await;
    }
    info!("Gyro bias: {} degrees/s", bias);

    let mut angle = 0.0f32;
    let mut last = Instant::now();
    let mut ticker = Ticker::every(SAMPLE_EVERY);

    loop {
        ticker.next().await;

        // Use the real time since the last reading, not the nominal 10 ms,
        // in case a reading ran a little late
        let now = Instant::now();
        let dt = (now - last).as_micros() as f32 / 1_000_000.0;
        last = now;

        let rate = (read_rate(&mut imu) - bias) * DIRECTION;
        angle += rate * dt;

        if ZERO_REQUESTED.swap(false, Ordering::Relaxed) {
            angle = 0.0;
        }

        ANGLE.store(angle.to_bits(), Ordering::Relaxed);
    }
}

/// Ask the gyro task to zero the angle on every button press
#[embassy_executor::task]
async fn button_task(mut button: ExtiInput<'static, Async>) {
    loop {
        button.wait_for_falling_edge().await;
        ZERO_REQUESTED.store(true, Ordering::Relaxed);
        info!("Zeroed");
        button.wait_for_high().await;
        Timer::after_millis(50).await;
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // IMU on I2C2 (PB3/PB4), with the AF9 fix from 13-imu-level
    let mut imu_config = i2c::Config::default();
    imu_config.frequency = Hertz::khz(400);
    let mut imu = I2c::new_blocking(p.I2C2, p.PB3, p.PB4, imu_config);
    embassy_stm32::pac::GPIOB.afr(0).modify(|w| {
        w.set_afr(3, 9);
        w.set_afr(4, 9);
    });
    assert_eq!(read_reg(&mut imu, WHO_AM_I), 0x6A, "IMU not found on I2C2");
    write_reg(&mut imu, CTRL3_C, 0x44); // whole readings, auto-increment
    // CTRL2_G = 0x40: gyro on at 104 readings/s (bits 7-4 = 0100),
    // range ±250 degrees/s (bits 3-2 = 00), the most precise range
    write_reg(&mut imu, CTRL2_G, 0x40);

    // OLED over async I2C with DMA (as in 11-async-i2c), so sending a frame
    // doesn't hold up the gyro task's 100 readings a second
    let mut oled_config = i2c::Config::default();
    oled_config.frequency = Hertz::khz(400);
    let oled_i2c = I2c::new(
        p.I2C1,
        p.PB6,
        p.PB7,
        p.LPDMA1_CH0,
        p.LPDMA1_CH1,
        Irqs,
        oled_config,
    );
    let interface = I2CInterface::new(oled_i2c, 0x3C, 0x40);
    let mut display = Ssd1306Async::new(interface, DisplaySize128x64, DisplayRotation::Rotate0)
        .into_buffered_graphics_mode();
    display
        .init()
        .await
        .expect("OLED did not respond at 0x3C on I2C1 (PB6/PB7)");

    let button = ExtiInput::new_async(p.PA1, p.EXTI1, Pull::Up, Irqs);

    spawner.spawn(unwrap!(gyro_task(imu)));
    spawner.spawn(unwrap!(button_task(button)));

    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let big = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    let thin = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let thick = PrimitiveStyle::with_stroke(BinaryColor::On, 2);
    let dot = PrimitiveStyle::with_fill(BinaryColor::On);

    // The dial sits on the right half of the screen
    let center = Point::new(96, 32);
    let radius = 28.0f32;

    let mut ticker = Ticker::every(Duration::from_millis(33));

    loop {
        let angle = f32::from_bits(ANGLE.load(Ordering::Relaxed));

        let mut degrees: String<12> = String::new();
        write!(degrees, "{:.0}\u{b0}", angle).unwrap();

        display.clear(BinaryColor::Off).unwrap();
        Text::with_baseline("Spin me", Point::new(2, 2), small, Baseline::Top)
            .draw(&mut display)
            .unwrap();
        Text::with_baseline(&degrees, Point::new(2, 22), big, Baseline::Top)
            .draw(&mut display)
            .unwrap();
        Text::with_baseline("button=zero", Point::new(2, 52), small, Baseline::Top)
            .draw(&mut display)
            .unwrap();

        // The dial: a ring, a tick at the top marking zero, and a needle at
        // the current angle. Screen y grows downward, so "up" is -cos.
        Circle::with_center(center, (radius * 2.0) as u32)
            .into_styled(thin)
            .draw(&mut display)
            .unwrap();
        Line::new(center - Point::new(0, 28), center - Point::new(0, 24))
            .into_styled(thin)
            .draw(&mut display)
            .unwrap();
        let rad = angle.to_radians();
        let tip = center
            + Point::new(
                (libm::sinf(rad) * (radius - 4.0)) as i32,
                (-libm::cosf(rad) * (radius - 4.0)) as i32,
            );
        Line::new(center, tip).into_styled(thick).draw(&mut display).unwrap();
        Circle::with_center(center, 5).into_styled(dot).draw(&mut display).unwrap();

        display.flush().await.unwrap();
        ticker.next().await;
    }
}

/// The Z rotation rate in degrees per second (Z points out of the board, so
/// this is spinning flat on a table)
fn read_rate(imu: &mut I2c<'_, Blocking, i2c::Master>) -> f32 {
    let mut raw = [0u8; 2];
    imu.blocking_write_read(IMU_ADDR, &[OUTZ_L_G], &mut raw)
        .expect("IMU read failed");
    i16::from_le_bytes(raw) as f32 * DPS_PER_COUNT
}

fn read_reg(imu: &mut I2c<'_, Blocking, i2c::Master>, reg: u8) -> u8 {
    let mut value = [0u8; 1];
    imu.blocking_write_read(IMU_ADDR, &[reg], &mut value)
        .expect("IMU did not respond at 0x6A on I2C2 (PB3/PB4)");
    value[0]
}

fn write_reg(imu: &mut I2c<'_, Blocking, i2c::Master>, reg: u8, value: u8) {
    imu.blocking_write(IMU_ADDR, &[reg, value])
        .expect("IMU did not respond at 0x6A on I2C2 (PB3/PB4)");
}
