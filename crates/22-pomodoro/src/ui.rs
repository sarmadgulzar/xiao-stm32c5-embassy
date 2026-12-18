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

use xiao_board::seg7;

use crate::pomodoro::{SESSIONS_PER_CYCLE, View};

/// Top of the big countdown digits
const TIME_Y: i32 = 14;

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
    let (mm, ss) = ((secs / 60) as u32, (secs % 60) as u32);

    seg7::draw_pair(display, TIME_Y, mm, ss)?;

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
