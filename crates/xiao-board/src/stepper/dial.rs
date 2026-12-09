//! An OLED dial whose pointer follows the shaft, plus the numbers

use core::fmt::Write;

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_10X20};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, Line, PrimitiveStyle};
use embedded_graphics::text::{Baseline, Text};
use heapless::String;

use super::Direction;
use super::status::{Snapshot, State};
use crate::oled::Display;

/// A dial on the left with a pointer at the shaft's angle, and the angle,
/// step count and state on the right
pub fn draw(display: &mut Display, status: &Snapshot) {
    let degrees = status.degrees();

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

    let label = match status.state {
        State::Moving(Direction::Clockwise) => "> CW",
        State::Moving(Direction::CounterClockwise) => "< CCW",
        State::Holding => "hold",
        State::Off => "off",
    };
    Text::with_baseline(label, Point::new(68, 52), small, Baseline::Top)
        .draw(display)
        .unwrap();

    display.flush().unwrap();
}
