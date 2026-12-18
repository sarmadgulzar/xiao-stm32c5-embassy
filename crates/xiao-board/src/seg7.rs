//! Big seven-segment digits for the OLED, drawn as filled rectangles.
//! `embedded-graphics`' largest built-in font is 10x20; these are 20x36.
//!
//! ```text
//!  ┌┐┌┐   ┌┐┌┐
//!  ││││ : ││││    "12:34", 108 pixels wide, centred
//!  └┘└┘   └┘└┘
//! ```

use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{PrimitiveStyle, Rectangle};

/// Size of one digit, in pixels
pub const DIGIT_W: i32 = 20;
pub const DIGIT_H: i32 = 36;
const SEG: i32 = 4; // segment thickness
const DIGIT_GAP: i32 = 4;
const COLON_W: i32 = 12;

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

/// Draw two 2-digit numbers as "LL:RR" (hours and minutes, or minutes and
/// seconds), centred across the 128-pixel screen with its top at `y`.
/// Numbers over 99 show as 99.
pub fn draw_pair<D>(display: &mut D, y: i32, left: u32, right: u32) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    let (left, right) = (left.min(99) as usize, right.min(99) as usize);
    let width = 4 * DIGIT_W + 2 * DIGIT_GAP + COLON_W;
    let mut x = (128 - width) / 2;

    for (i, digit) in [left / 10, left % 10, right / 10, right % 10]
        .into_iter()
        .enumerate()
    {
        draw_digit(display, Point::new(x, y), digit)?;
        x += DIGIT_W;
        match i {
            0 | 2 => x += DIGIT_GAP,
            1 => {
                // The colon: two dots, centred in its gap
                let cx = x + (COLON_W - SEG) / 2;
                for dot_y in [y + 10, y + DIGIT_H - 10 - SEG] {
                    Rectangle::new(Point::new(cx, dot_y), Size::new(SEG as u32, SEG as u32))
                        .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
                        .draw(display)?;
                }
                x += COLON_W;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Draw one digit (0-9) with its top-left corner at `at`
pub fn draw_digit<D>(display: &mut D, at: Point, digit: usize) -> Result<(), D::Error>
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

    let lit = DIGITS[digit % 10];
    for (bit, (offset, size)) in segments.into_iter().enumerate() {
        if lit & (1 << bit) != 0 {
            Rectangle::new(at + offset, size)
                .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
                .draw(display)?;
        }
    }
    Ok(())
}
