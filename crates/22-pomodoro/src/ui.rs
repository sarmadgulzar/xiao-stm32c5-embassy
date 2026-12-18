//! Drawing one frame on the 128x64 OLED:
//!
//! ```text
//! FOCUS             ● ● ○ ○   <- phase, sessions this cycle
//!  ┌┐┌┐   ┌┐┌┐
//!  ││││ : ││││                <- big seven-segment MM:SS
//!  └┘└┘   └┘└┘
//! [██████████          ]      <- progress, or a hint line
//! ```

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::FONT_6X10;
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};

use crate::pomodoro::{SESSIONS_PER_CYCLE, View};

// Seven-segment digit size, in pixels
const DIGIT_W: i32 = 20;
const DIGIT_H: i32 = 36;
const SEG: i32 = 4; // segment thickness
const DIGIT_GAP: i32 = 4;
const COLON_W: i32 = 12;
const TIME_Y: i32 = 14;

/// Which segments light up for 0-9. Bits: 0=a (top), 1=b (top right),
/// 2=c (bottom right), 3=d (bottom), 4=e (bottom left), 5=f (top left),
/// 6=g (middle).
const DIGITS: [u8; 10] = [
    0b011_1111, // 0
    0b000_0110, // 1
    0b101_1011, // 2
    0b100_1111, // 3
    0b110_0110, // 4
    0b110_1101, // 5
    0b111_1101, // 6
    0b000_0111, // 7
    0b111_1111, // 8
    0b110_1111, // 9
];

pub fn draw<D>(display: &mut D, view: &View) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    let text = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let filled = PrimitiveStyle::with_fill(BinaryColor::On);
    let outline = PrimitiveStyle::with_stroke(BinaryColor::On, 1);

    display.clear(BinaryColor::Off)?;

    // Header: the phase on the left, a dot per session in this cycle on
    // the right
    Text::with_baseline(view.label, Point::zero(), text, Baseline::Top).draw(display)?;
    for i in 0..SESSIONS_PER_CYCLE {
        let x = 128 - 9 * (SESSIONS_PER_CYCLE - i) as i32;
        let style = if i < view.dots { filled } else { outline };
        Circle::new(Point::new(x, 1), 7)
            .into_styled(style)
            .draw(display)?;
    }

    // Round up, so the clock shows 25:00 at the start and 00:00 only when
    // time is really up
    let secs = view.left.as_millis().div_ceil(1000);
    let (mm, ss) = ((secs / 60).min(99) as usize, (secs % 60) as usize);

    let width = 4 * DIGIT_W + 2 * DIGIT_GAP + COLON_W;
    let mut x = (128 - width) / 2;
    for (i, digit) in [mm / 10, mm % 10, ss / 10, ss % 10].into_iter().enumerate() {
        draw_digit(display, Point::new(x, TIME_Y), digit)?;
        x += DIGIT_W;
        match i {
            0 | 2 => x += DIGIT_GAP,
            1 => {
                // The colon: two dots, centred in its gap
                let cx = x + (COLON_W - SEG) / 2;
                for y in [TIME_Y + 10, TIME_Y + DIGIT_H - 10 - SEG] {
                    Rectangle::new(Point::new(cx, y), Size::new(SEG as u32, SEG as u32))
                        .into_styled(filled)
                        .draw(display)?;
                }
                x += COLON_W;
            }
            _ => {}
        }
    }

    // Footer: a progress bar while counting down, a hint otherwise
    if let Some(progress) = view.progress {
        let bar = Rectangle::new(Point::new(4, 56), Size::new(120, 7));
        bar.into_styled(outline).draw(display)?;
        let fill = (118.0 * progress.clamp(0.0, 1.0)) as u32;
        Rectangle::new(Point::new(5, 57), Size::new(fill, 5))
            .into_styled(filled)
            .draw(display)?;
    } else if let Some(hint) = view.hint {
        let centered = TextStyleBuilder::new()
            .alignment(Alignment::Center)
            .baseline(Baseline::Bottom)
            .build();
        Text::with_text_style(hint, Point::new(64, 64), text, centered).draw(display)?;
    }

    Ok(())
}

fn draw_digit<D>(display: &mut D, at: Point, digit: usize) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    // Each upright segment spans half the height, less the three
    // horizontal bars
    let half = (DIGIT_H - 3 * SEG) / 2;
    let across = Size::new((DIGIT_W - 2 * SEG) as u32, SEG as u32);
    let upright = Size::new(SEG as u32, half as u32);
    let (left, right) = (0, DIGIT_W - SEG);
    let (upper, lower) = (SEG, 2 * SEG + half);

    let segments = [
        (Point::new(SEG, 0), across),             // a
        (Point::new(right, upper), upright),      // b
        (Point::new(right, lower), upright),      // c
        (Point::new(SEG, DIGIT_H - SEG), across), // d
        (Point::new(left, lower), upright),       // e
        (Point::new(left, upper), upright),       // f
        (Point::new(SEG, SEG + half), across),    // g
    ];

    let lit = DIGITS[digit];
    for (bit, (offset, size)) in segments.into_iter().enumerate() {
        if lit & (1 << bit) != 0 {
            Rectangle::new(at + offset, size)
                .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
                .draw(display)?;
        }
    }
    Ok(())
}
