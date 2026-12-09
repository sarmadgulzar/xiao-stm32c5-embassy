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
use embassy_time::Timer;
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

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // The expansion board's OLED is on the XIAO's I2C pins:
    // D5 = PB6 (I2C1_SCL) and D4 = PB7 (I2C1_SDA)
    let mut config = i2c::Config::default();
    config.frequency = Hertz::khz(400);
    let i2c = I2c::new_blocking(p.I2C1, p.PB6, p.PB7, config);

    // SSD1306 controller, 128x64 pixels, at I2C address 0x3C. Rotate0 reads
    // correctly with the expansion board's labels the right way up.
    //
    // "Buffered graphics mode" keeps a copy of the screen in RAM: drawing
    // only changes that copy, and `flush` sends it to the panel in one go.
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

    // Text styles: a small font for the label, a big one for the number,
    // both centered horizontally on the x coordinate we give
    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let big = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    let centered = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Top)
        .build();

    let mut presses: u32 = 0;
    info!("Press the button to count on the OLED");

    loop {
        // There's no heap, so format the number into a fixed-size string
        let mut number: String<12> = String::new();
        write!(number, "{}", presses).unwrap();

        // Redraw the whole screen, then send it to the panel
        display.clear(BinaryColor::Off).unwrap();
        Text::with_text_style("Button presses", Point::new(64, 8), small, centered)
            .draw(&mut display)
            .unwrap();
        Text::with_text_style(&number, Point::new(64, 30), big, centered)
            .draw(&mut display)
            .unwrap();
        display.flush().unwrap();

        // Nothing changes until the next press, so just wait for it
        button.wait_for_falling_edge().await;
        presses += 1;
        info!("Presses: {}", presses);

        button.wait_for_high().await;
        Timer::after_millis(50).await;
    }
}
