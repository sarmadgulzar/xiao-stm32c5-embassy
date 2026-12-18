//! The menu on the OLED:
//!
//! ```text
//! < System        1/4 >
//! ┌────────────────────┐
//! │ Spotlight          │  <- selected (inverted)
//! └────────────────────┘
//!   Screenshot area
//!   Mission Control
//!   Switch app      ▼
//! ```

use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::FONT_6X10;
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Line, PrimitiveStyle, Rectangle, Triangle};
use embedded_graphics::text::{Alignment, Baseline, Text};

use crate::macros::PAGES;

/// Menu rows on screen at once, below the header
pub const ROWS: usize = 4;
const ROW_H: i32 = 12;
const LIST_Y: i32 = 15;

pub struct Menu {
    pub page: usize,
    pub item: usize,
    /// First item shown, so the selection stays on screen
    pub top: usize,
    /// Show "Sent" in place of the header for a moment
    pub sent: bool,
    pub connected: bool,
}

pub fn draw<D>(display: &mut D, menu: &Menu) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    let on = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let off = MonoTextStyle::new(&FONT_6X10, BinaryColor::Off);
    let fill = PrimitiveStyle::with_fill(BinaryColor::On);

    display.clear(BinaryColor::Off)?;

    let page = &PAGES[menu.page];

    // Header: page name between arrows, with the page number
    let header = if !menu.connected {
        "Plug into USB"
    } else if menu.sent {
        "Sent!"
    } else {
        page.name
    };
    Text::with_alignment("<", Point::new(0, 8), on, Alignment::Left).draw(display)?;
    Text::with_alignment(">", Point::new(128, 8), on, Alignment::Right).draw(display)?;
    Text::with_alignment(header, Point::new(46, 8), on, Alignment::Center).draw(display)?;
    // Fewer than 10 pages, so one digit each
    let number = [b'0' + menu.page as u8 + 1, b'/', b'0' + PAGES.len() as u8];
    let number = core::str::from_utf8(&number).unwrap_or("");
    Text::with_alignment(number, Point::new(112, 8), on, Alignment::Right).draw(display)?;
    Line::new(Point::new(0, 12), Point::new(127, 12))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(display)?;

    // The visible slice of the list, the selected row inverted
    for (row, item) in page.items.iter().enumerate().skip(menu.top).take(ROWS) {
        let y = LIST_Y + (row - menu.top) as i32 * ROW_H;
        let style = if row == menu.item {
            Rectangle::new(Point::new(0, y), Size::new(120, ROW_H as u32))
                .into_styled(fill)
                .draw(display)?;
            off
        } else {
            on
        };
        Text::with_baseline(item.name, Point::new(3, y + 1), style, Baseline::Top).draw(display)?;
    }

    // Small arrows on the right when there's more above or below
    if menu.top > 0 {
        Triangle::new(
            Point::new(122, 20),
            Point::new(127, 20),
            Point::new(124, 16),
        )
        .into_styled(fill)
        .draw(display)?;
    }
    if menu.top + ROWS < page.items.len() {
        Triangle::new(
            Point::new(122, 58),
            Point::new(127, 58),
            Point::new(124, 62),
        )
        .into_styled(fill)
        .draw(display)?;
    }
    Ok(())
}
