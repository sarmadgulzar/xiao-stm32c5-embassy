#![no_std]
#![no_main]

use core::fmt::Write;

use defmt::info;
use embassy_executor::Spawner;
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::Pull;
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::time::Hertz;
use embassy_stm32::{bind_interrupts, peripherals};
use embassy_time::{Duration, Timer, with_timeout};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_10X20};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};
use heapless::String;
use ssd1306::prelude::*;
use ssd1306::Ssd1306;
use {defmt_rtt as _, panic_probe as _};

bind_interrupts!(struct Irqs {
    EXTI1 => exti::InterruptHandler<peripherals::EXTI1>;
});

/// Holding the button at least this long counts as a long press
const LONG_PRESS: Duration = Duration::from_millis(600);

/// A second press within this time after letting go makes a double click
const DOUBLE_CLICK_GAP: Duration = Duration::from_millis(300);

/// How long to ignore the button after it changes, while its contacts bounce
const DEBOUNCE: Duration = Duration::from_millis(20);

#[derive(Clone, Copy, defmt::Format)]
enum Gesture {
    Click,
    DoubleClick,
    LongPress,
}

impl Gesture {
    fn name(self) -> &'static str {
        match self {
            Gesture::Click => "Click",
            Gesture::DoubleClick => "Double click",
            Gesture::LongPress => "Long press",
        }
    }
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // OLED on I2C1: D5 = PB6 (SCL), D4 = PB7 (SDA), address 0x3C (same as 08-oled)
    let mut config = i2c::Config::default();
    config.frequency = Hertz::khz(400);
    let i2c = I2c::new_blocking(p.I2C1, p.PB6, p.PB7, config);
    // The display listens at I2C address 0x3C. Every data write starts with
    // the control byte 0x40, which tells it pixel data follows (not a command).
    let interface = I2CInterface::new(i2c, 0x3C, 0x40);
    let mut display = Ssd1306::new(interface, DisplaySize128x64, DisplayRotation::Rotate0)
        .into_buffered_graphics_mode();
    display
        .init()
        .expect("OLED did not respond at 0x3C on I2C1 (PB6/PB7)");

    // Button on D1 = PA1, pressed pulls it low
    let mut button = ExtiInput::new_async(p.PA1, p.EXTI1, Pull::Up, Irqs);

    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let big = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    let centered = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Top)
        .build();

    // Show a hint until the first gesture
    display.clear(BinaryColor::Off).unwrap();
    Text::with_text_style("Click, double click", Point::new(64, 20), small, centered)
        .draw(&mut display)
        .unwrap();
    Text::with_text_style("or hold the button", Point::new(64, 34), small, centered)
        .draw(&mut display)
        .unwrap();
    display.flush().unwrap();

    info!("Click, double click or hold the button");

    let mut count: u32 = 0;

    loop {
        let gesture = next_gesture(&mut button).await;
        count += 1;
        info!("{}: {}", count, gesture);

        let mut counter: String<16> = String::new();
        write!(counter, "Gesture #{}", count).unwrap();

        display.clear(BinaryColor::Off).unwrap();
        Text::with_text_style(gesture.name(), Point::new(64, 16), big, centered)
            .draw(&mut display)
            .unwrap();
        Text::with_text_style(&counter, Point::new(64, 44), small, centered)
            .draw(&mut display)
            .unwrap();
        display.flush().unwrap();
    }
}

/// Wait for the next press and work out which gesture it is.
///
/// `with_timeout(limit, future)` gives the future a time limit: it returns
/// `Ok(result)` if the future finished in time, or `Err(TimeoutError)` if
/// time ran out first (and the future is cancelled). It's `select` against
/// a `Timer`, as in 07-select, packaged up for this common case.
async fn next_gesture(button: &mut ExtiInput<'_, embassy_stm32::mode::Async>) -> Gesture {
    button.wait_for_falling_edge().await;
    Timer::after(DEBOUNCE).await;

    // 1. Is it a long press? Give the release a time limit: if the button is
    //    still down when time runs out, it's a long press.
    if with_timeout(LONG_PRESS, button.wait_for_high()).await.is_err() {
        // Wait for the release before reporting it, so the contacts
        // bouncing on release aren't seen as the start of a new click
        button.wait_for_high().await;
        Timer::after(DEBOUNCE).await;
        return Gesture::LongPress;
    }
    Timer::after(DEBOUNCE).await;

    // 2. It was a short press. Is a second one coming? Give it a time limit
    //    too: no second press in time means it was a single click.
    match with_timeout(DOUBLE_CLICK_GAP, button.wait_for_falling_edge()).await {
        Ok(()) => {
            button.wait_for_high().await;
            Timer::after(DEBOUNCE).await;
            Gesture::DoubleClick
        }
        Err(_) => Gesture::Click,
    }
}
