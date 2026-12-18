//! The OLED: a knob on the left that turns with the board, and the last
//! thing it did on the right.

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_10X20};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, Line, PrimitiveStyle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};

use crate::Action;

const KNOB_CENTER: Point = Point::new(32, 32);
const KNOB_RADIUS: f32 = 27.0;
/// Notches around the edge, one per volume step
const NOTCHES: u32 = 24;

pub enum Screen {
    Unplugged,
    Calibrating,
    /// Picked up: turns are ignored
    NotFlat,
    Knob {
        angle: f32,
        last: Option<Action>,
    },
}

pub fn draw<D>(display: &mut D, screen: &Screen) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let big = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    let centered = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Middle)
        .build();

    display.clear(BinaryColor::Off)?;

    let message = |display: &mut D, top: &str, bottom: &str| {
        Text::with_text_style(top, Point::new(64, 24), small, centered).draw(display)?;
        Text::with_text_style(bottom, Point::new(64, 40), small, centered).draw(display)?;
        Ok(())
    };

    match *screen {
        Screen::Unplugged => message(display, "Plug into a", "computer over USB"),
        Screen::Calibrating => message(display, "Calibrating...", "keep me still"),
        Screen::NotFlat => message(display, "Lay me flat", "to turn the volume"),
        Screen::Knob { angle, last } => {
            draw_knob(display, angle)?;
            let (label, hint) = match last {
                Some(action) => (action.label(), ""),
                None => ("", "turn me"),
            };
            Text::with_text_style(label, Point::new(96, 32), big, centered).draw(display)?;
            Text::with_text_style(hint, Point::new(96, 32), small, centered).draw(display)?;
            Ok(())
        }
    }
}

fn draw_knob<D>(display: &mut D, angle: f32) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    let thin = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let thick = PrimitiveStyle::with_stroke(BinaryColor::On, 3);

    // Screen y grows downward, so a point at `deg` clockwise from the top
    // is (sin, -cos)
    let at = |deg: f32, r: f32| {
        let rad = deg.to_radians();
        KNOB_CENTER + Point::new((libm::sinf(rad) * r) as i32, (-libm::cosf(rad) * r) as i32)
    };

    Circle::with_center(KNOB_CENTER, (KNOB_RADIUS * 2.0) as u32 + 1)
        .into_styled(thin)
        .draw(display)?;

    // The notches turn with the board, so you can see it follow your hand
    let step = 360.0 / NOTCHES as f32;
    for i in 0..NOTCHES {
        let deg = angle + i as f32 * step;
        Line::new(at(deg, KNOB_RADIUS - 4.0), at(deg, KNOB_RADIUS))
            .into_styled(thin)
            .draw(display)?;
    }

    // The pointer
    Line::new(at(angle, 6.0), at(angle, KNOB_RADIUS - 8.0))
        .into_styled(thick)
        .draw(display)?;
    Ok(())
}
