#![no_std]
#![no_main]

use core::fmt::Write;

use defmt::info;
use embassy_executor::Spawner;
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Blocking;
use embassy_stm32::time::Hertz;
use embassy_time::{Duration, Ticker};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::FONT_6X10;
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, Line, PrimitiveStyle};
use embedded_graphics::text::{Baseline, Text};
use heapless::String;
use ssd1306::Ssd1306;
use ssd1306::prelude::*;
use {defmt_rtt as _, panic_probe as _};

/// The LSM6DS3TR-C accelerometer/gyroscope soldered on the XIAO itself
const IMU_ADDR: u8 = 0x6A;

// Registers used here (LSM6DS3TR-C datasheet, section 9)
const WHO_AM_I: u8 = 0x0F; // always reads 0x6A on this chip
const CTRL1_XL: u8 = 0x10; // accelerometer speed and range
const CTRL3_C: u8 = 0x12; // general settings
const OUTX_L_XL: u8 = 0x28; // first of 6 bytes: X, Y, Z acceleration

/// At the ±2 g range, one count is 0.061 thousandths of a g
const G_PER_COUNT: f32 = 0.061 / 1000.0;

/// Screen geometry: the level's ring is centered, and a full 1 g of tilt
/// moves the ball this many pixels
const CENTER: Point = Point::new(64, 34);
const RING_DIAMETER: u32 = 56;
const PIXELS_PER_G: f32 = 60.0;
const BALL_DIAMETER: u32 = 11;

/// Within this tilt (about 1 degree) on both axes, show "LEVEL"
const LEVEL_G: f32 = 0.017;

/// How the IMU's axes line up with the screen. If the ball moves the
/// wrong way when you tilt the board, flip a sign here; if left/right
/// tilting moves it up/down, swap the axes.
const SWAP_XY: bool = true;
const FLIP_X: f32 = 1.0;
const FLIP_Y: f32 = 1.0;

type Imu<'d> = I2c<'d, Blocking, i2c::Master>;

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // OLED on the expansion board: I2C1, D5 = PB6 (SCL), D4 = PB7 (SDA)
    let mut oled_config = i2c::Config::default();
    oled_config.frequency = Hertz::khz(400);
    let oled_i2c = I2c::new_blocking(p.I2C1, p.PB6, p.PB7, oled_config);
    // The display listens at I2C address 0x3C. Every data write starts with
    // the control byte 0x40, which tells it pixel data follows (not a command).
    let interface = I2CInterface::new(oled_i2c, 0x3C, 0x40);
    let mut display = Ssd1306::new(interface, DisplaySize128x64, DisplayRotation::Rotate0)
        .into_buffered_graphics_mode();
    display
        .init()
        .expect("OLED did not respond at 0x3C on I2C1 (PB6/PB7)");

    // The IMU is on its own bus inside the XIAO: I2C2, SCL = PB3, SDA = PB4.
    // Two separate buses means no sharing to worry about.
    let mut imu_config = i2c::Config::default();
    imu_config.frequency = Hertz::khz(400);
    let mut imu = I2c::new_blocking(p.I2C2, p.PB3, p.PB4, imu_config);

    // Workaround for a bug in Embassy's chip data at our pinned revision:
    // it says PB3/PB4 reach I2C2 through "alternate function" 0, but ST's
    // pin tables say AF9. Each pin can be switched to one of 16 alternate
    // functions (I2C, SPI, UART, ...), so with the wrong number the I2C2
    // signals never reach the pins and every transfer times out. Embassy has
    // already set the pins up as open-drain alternate-function pins, so just
    // correct the function number in the GPIOB register.
    embassy_stm32::pac::GPIOB.afr(0).modify(|w| {
        w.set_afr(3, 9);
        w.set_afr(4, 9);
    });

    // Check we're talking to the right chip before configuring it
    let id = read_reg(&mut imu, WHO_AM_I);
    info!("WHO_AM_I = {=u8:#04x} (expect 0x6a)", id);
    assert_eq!(id, 0x6A, "unexpected IMU at 0x6A on I2C2 (PB3/PB4)");

    // CTRL3_C = 0x44: BDU (bit 6) stops a reading from changing halfway
    // through our 6-byte read; IF_INC (bit 2) makes the address step to
    // the next register on its own, so one read gets X, Y and Z together.
    write_reg(&mut imu, CTRL3_C, 0x44);
    // CTRL1_XL = 0x40: take 104 readings per second (bits 7-4 = 0100),
    // range ±2 g (bits 3-2 = 00). The accelerometer is off until this.
    write_reg(&mut imu, CTRL1_XL, 0x40);

    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let thin = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let filled = PrimitiveStyle::with_fill(BinaryColor::On);

    // Smoothed readings: raw ones jitter a little, which makes the ball shake
    let (mut sx, mut sy) = (0.0f32, 0.0f32);

    let mut ticker = Ticker::every(Duration::from_millis(33));
    let mut frames: u32 = 0;

    loop {
        let (ax, ay, _az) = read_accel(&mut imu);
        let (ax, ay) = if SWAP_XY { (ay, ax) } else { (ax, ay) };
        let (ax, ay) = (ax * FLIP_X, ay * FLIP_Y);

        // Low-pass filter: move a quarter of the way toward each new reading
        sx += (ax - sx) / 4.0;
        sy += (ay - sy) / 4.0;

        // The ball rolls toward the low side, the way gravity pulls it. With
        // the IMU mounted as it is on the XIAO (and SWAP_XY above), both axes
        // already point the same way as the screen's. Keep it inside the ring.
        let max = ((RING_DIAMETER - BALL_DIAMETER) / 2) as f32;
        let bx = (sx * PIXELS_PER_G).clamp(-max, max);
        let by = (sy * PIXELS_PER_G).clamp(-max, max);
        let ball = CENTER + Point::new(bx as i32, by as i32);

        let level = sx.abs() < LEVEL_G && sy.abs() < LEVEL_G;

        let mut readout: String<24> = String::new();
        write!(readout, "x{:+.2}g y{:+.2}g", sx, sy).unwrap();

        display.clear(BinaryColor::Off).unwrap();
        Text::with_baseline(&readout, Point::new(0, 0), small, Baseline::Top)
            .draw(&mut display)
            .unwrap();
        if level {
            Text::with_baseline("LEVEL", Point::new(98, 54), small, Baseline::Top)
                .draw(&mut display)
                .unwrap();
        }
        // The ring, a small crosshair at its center, and the ball
        Circle::with_center(CENTER, RING_DIAMETER)
            .into_styled(thin)
            .draw(&mut display)
            .unwrap();
        Line::new(CENTER - Point::new(4, 0), CENTER + Point::new(4, 0))
            .into_styled(thin)
            .draw(&mut display)
            .unwrap();
        Line::new(CENTER - Point::new(0, 4), CENTER + Point::new(0, 4))
            .into_styled(thin)
            .draw(&mut display)
            .unwrap();
        Circle::with_center(ball, BALL_DIAMETER)
            .into_styled(if level { filled } else { thin })
            .draw(&mut display)
            .unwrap();
        display.flush().unwrap();

        frames += 1;
        if frames % 30 == 0 {
            info!("x {} g, y {} g", sx, sy);
        }

        ticker.next().await;
    }
}

/// Read X, Y and Z acceleration in g, in one 6-byte read starting at
/// OUTX_L_XL. Each axis is a signed 16-bit number, low byte first.
fn read_accel(imu: &mut Imu<'_>) -> (f32, f32, f32) {
    let mut raw = [0u8; 6];
    imu.blocking_write_read(IMU_ADDR, &[OUTX_L_XL], &mut raw)
        .expect("IMU read failed");
    let axis = |i: usize| i16::from_le_bytes([raw[i], raw[i + 1]]) as f32 * G_PER_COUNT;
    (axis(0), axis(2), axis(4))
}

fn read_reg(imu: &mut Imu<'_>, reg: u8) -> u8 {
    let mut value = [0u8; 1];
    imu.blocking_write_read(IMU_ADDR, &[reg], &mut value)
        .expect("IMU did not respond at 0x6A on I2C2 (PB3/PB4)");
    value[0]
}

fn write_reg(imu: &mut Imu<'_>, reg: u8, value: u8) {
    imu.blocking_write(IMU_ADDR, &[reg, value])
        .expect("IMU did not respond at 0x6A on I2C2 (PB3/PB4)");
}
