//! The OLED: a dial whose pointer follows the shaft, plus the numbers

use core::fmt::Write;

use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Blocking;
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_10X20};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, Line, PrimitiveStyle};
use embedded_graphics::text::{Baseline, Text};
use heapless::String;
use ssd1306::Ssd1306;
use ssd1306::mode::BufferedGraphicsMode;
use ssd1306::prelude::*;

use crate::status::Snapshot;
use crate::stepper::{Direction, STEPS_PER_TURN};

/// The full display type, spelled out once (as in 12-dice)
pub type Display = Ssd1306<
    I2CInterface<I2c<'static, Blocking, i2c::Master>>,
    DisplaySize128x64,
    BufferedGraphicsMode<DisplaySize128x64>,
>;

/// Set up the SSD1306 at its usual address, 0x3C. Every data write starts
/// with the control byte 0x40, which tells it pixel data follows.
pub fn new(i2c: I2c<'static, Blocking, i2c::Master>) -> Display {
    let interface = I2CInterface::new(i2c, 0x3C, 0x40);
    let mut display = Ssd1306::new(interface, DisplaySize128x64, DisplayRotation::Rotate0)
        .into_buffered_graphics_mode();
    display
        .init()
        .expect("OLED did not respond at 0x3C on I2C1 (PB6/PB7)");
    display
}

/// A dial on the left with a pointer at the shaft's angle, and the numbers
/// on the right
pub fn draw(display: &mut Display, status: &Snapshot) {
    // Angle within the current turn, 0..360
    let turns = status.position as f32 / STEPS_PER_TURN as f32;
    let degrees = (turns - libm::floorf(turns)) * 360.0;

    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let big = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    let thin = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let thick = PrimitiveStyle::with_stroke(BinaryColor::On, 2);

    display.clear(BinaryColor::Off).unwrap();

    // Dial: 0° at the top, increasing clockwise like a clock
    let center = Point::new(31, 32);
    Circle::with_center(center, 60)
        .into_styled(thin)
        .draw(display)
        .unwrap();
    let radians = degrees.to_radians();
    let tip = center
        + Point::new(
            (libm::sinf(radians) * 26.0) as i32,
            (-libm::cosf(radians) * 26.0) as i32,
        );
    Line::new(center, tip)
        .into_styled(thick)
        .draw(display)
        .unwrap();

    // Numbers
    let mut text: String<16> = String::new();
    write!(text, "{:.0}", degrees).unwrap();
    Text::with_baseline(&text, Point::new(68, 0), big, Baseline::Top)
        .draw(display)
        .unwrap();
    Text::with_baseline("degrees", Point::new(68, 20), small, Baseline::Top)
        .draw(display)
        .unwrap();

    text.clear();
    write!(text, "step {}", status.position).unwrap();
    Text::with_baseline(&text, Point::new(68, 36), small, Baseline::Top)
        .draw(display)
        .unwrap();

    let label = match status.moving {
        Some(Direction::Clockwise) => "> CW",
        Some(Direction::CounterClockwise) => "< CCW",
        None => "hold",
    };
    Text::with_baseline(label, Point::new(68, 52), small, Baseline::Top)
        .draw(display)
        .unwrap();

    display.flush().unwrap();
}
