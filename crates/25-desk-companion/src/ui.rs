//! The OLED pages. Each has a one-line header (page name, or the last
//! media key for a moment) with a dot per page on the right.

use core::fmt::Write;

use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_10X20};
use embedded_graphics::mono_font::{MonoFont, MonoTextStyle};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, Line, PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Baseline, Text};
use heapless::String;
use xiao_board::seg7;

use crate::link::{Playing, Power, Status};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Clock,
    System,
    Music,
}

impl Page {
    pub const ALL: [Page; 3] = [Page::Clock, Page::System, Page::Music];

    fn name(self) -> &'static str {
        match self {
            Page::Clock => "Clock",
            Page::System => "System",
            Page::Music => "Now playing",
        }
    }
}

/// Long text scrolls sideways at this many pixels per second
const SCROLL_SPEED: u64 = 30;
/// Space between the end of scrolling text and its next start
const SCROLL_GAP: i32 = 30;

pub struct Frame<'a> {
    pub page: Page,
    pub status: &'a Status,
    pub online: bool,
    /// The last media key sent, shown in the header for a moment
    pub flash: Option<&'static str>,
    /// Milliseconds since start, to move scrolling text
    pub millis: u64,
}

pub fn draw<D>(display: &mut D, frame: &Frame) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    display.clear(BinaryColor::Off)?;

    // Header
    let title = frame.flash.unwrap_or(frame.page.name());
    Text::with_baseline(title, Point::zero(), small, Baseline::Top).draw(display)?;
    for (i, page) in Page::ALL.iter().enumerate() {
        let style = if *page == frame.page {
            PrimitiveStyle::with_fill(BinaryColor::On)
        } else {
            PrimitiveStyle::with_stroke(BinaryColor::On, 1)
        };
        let x = 128 - 9 * (Page::ALL.len() - i) as i32;
        Circle::new(Point::new(x, 1), 7)
            .into_styled(style)
            .draw(display)?;
    }
    Line::new(Point::new(0, 11), Point::new(127, 11))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(display)?;

    if !frame.online {
        centered(display, "Waiting for Mac", 30, small)?;
        return centered(display, "run desk_companion.py", 46, small);
    }

    match frame.page {
        Page::Clock => clock(display, frame.status),
        Page::System => system(display, frame.status),
        Page::Music => music(display, frame.status, frame.millis),
    }
}

fn clock<D>(display: &mut D, status: &Status) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let Some((h, m, _s)) = status.time else {
        return centered(display, "No time yet", 36, small);
    };
    seg7::draw_pair(display, 14, h, m)?;
    centered(display, &status.date, 62, small)
}

fn system<D>(display: &mut D, status: &Status) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    bar(display, 16, "CPU", status.cpu)?;
    bar(display, 30, "MEM", status.mem)?;

    let mut line: String<24> = String::new();
    match status.battery {
        Some((percent, power)) => {
            let note = match power {
                Power::Charging => "charging",
                Power::Battery => "on battery",
            };
            let _ = write!(line, "BAT {}% {}", percent, note);
        }
        None => {
            let _ = write!(line, "BAT  none (desktop)");
        }
    }
    Text::with_baseline(&line, Point::new(0, 46), small, Baseline::Top).draw(display)?;
    Ok(())
}

/// "CPU [#####     ] 42%"
fn bar<D>(display: &mut D, y: i32, label: &str, percent: Option<u8>) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    Text::with_baseline(label, Point::new(0, y), small, Baseline::Top).draw(display)?;
    let outline = Rectangle::new(Point::new(22, y + 1), Size::new(76, 8));
    outline
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(display)?;

    let mut text: String<8> = String::new();
    if let Some(percent) = percent {
        let fill = 74 * percent.min(100) as u32 / 100;
        Rectangle::new(Point::new(23, y + 2), Size::new(fill, 6))
            .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
            .draw(display)?;
        let _ = write!(text, "{}%", percent);
    } else {
        let _ = write!(text, "--");
    }
    Text::with_alignment(&text, Point::new(127, y + 8), small, Alignment::Right).draw(display)?;
    Ok(())
}

fn music<D>(display: &mut D, status: &Status, millis: u64) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let big = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    let Some(song) = &status.song else {
        return centered(display, "Nothing playing", 36, small);
    };

    marquee(display, &song.title, 18, &FONT_10X20, big, millis)?;
    marquee(display, &song.artist, 40, &FONT_6X10, small, millis)?;
    let state = match song.state {
        Playing::Playing => "> playing",
        Playing::Paused => "|| paused",
    };
    Text::with_baseline(state, Point::new(0, 54), small, Baseline::Top).draw(display)?;
    Ok(())
}

/// Text that fits is centred; longer text scrolls sideways in a loop
fn marquee<D>(
    display: &mut D,
    text: &str,
    y: i32,
    font: &MonoFont,
    style: MonoTextStyle<BinaryColor>,
    millis: u64,
) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    let char_w = (font.character_size.width + font.character_spacing) as i32;
    let width = text.len() as i32 * char_w;
    if width <= 128 {
        return Text::with_alignment(
            text,
            Point::new(64, y + font.baseline as i32),
            style,
            Alignment::Center,
        )
        .draw(display)
        .map(|_| ());
    }

    // Draw it twice, one loop apart, so the start follows the end in
    let period = width + SCROLL_GAP;
    let offset = (millis * SCROLL_SPEED / 1000) as i32 % period;
    for x in [-offset, period - offset] {
        Text::with_baseline(text, Point::new(x, y), style, Baseline::Top).draw(display)?;
    }
    Ok(())
}

fn centered<D>(
    display: &mut D,
    text: &str,
    baseline_y: i32,
    style: MonoTextStyle<BinaryColor>,
) -> Result<(), D::Error>
where
    D: DrawTarget<Color = BinaryColor>,
{
    Text::with_alignment(text, Point::new(64, baseline_y), style, Alignment::Center)
        .draw(display)
        .map(|_| ())
}
