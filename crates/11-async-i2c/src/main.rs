#![no_std]
#![no_main]

use core::fmt::Write;
use core::sync::atomic::{AtomicU32, Ordering};

use defmt::{info, unwrap};
use embassy_executor::Spawner;
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::time::Hertz;
use embassy_stm32::{bind_interrupts, dma, peripherals};
use embassy_time::{Duration, Instant, Ticker};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::FONT_6X10;
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Baseline, Text};
use heapless::String;
use ssd1306::prelude::*;
use ssd1306::Ssd1306Async;
use {defmt_rtt as _, panic_probe as _};

// Async I2C needs more interrupts than blocking: the I2C peripheral's event
// and error interrupts, plus one for each DMA channel, which fires when the
// channel has finished copying.
bind_interrupts!(struct Irqs {
    I2C1_EV => i2c::EventInterruptHandler<peripherals::I2C1>;
    I2C1_ERR => i2c::ErrorInterruptHandler<peripherals::I2C1>;
    LPDMA1_CH0 => dma::InterruptHandler<peripherals::LPDMA1_CH0>;
    LPDMA1_CH1 => dma::InterruptHandler<peripherals::LPDMA1_CH1>;
});

const SCREEN_W: i32 = 128;
const SCREEN_H: i32 = 64;
const BALL_SIZE: i32 = 8;

/// Time between frames: 33 ms is about 30 frames per second
const FRAME: Duration = Duration::from_millis(33);

/// The LED task wants to run this often
const BLINK: Duration = Duration::from_millis(50);

/// The worst LED lateness in the last second, in ms, for the screen to show.
/// Written by the LED task, read by main (see 10-animation for atomics).
static WORST_LATE_MS: AtomicU32 = AtomicU32::new(0);

/// Toggle the LED every 50 ms and measure how late each toggle actually ran.
///
/// A task only runs when nothing else is using the CPU. In 10-animation the
/// display's `flush` kept the CPU busy for the whole I2C transfer, so a
/// toggle due during it had to wait, up to a full frame. Here the transfer
/// is done by DMA while main is suspended at `.await`, so the CPU is free and
/// this task should run on time.
#[embassy_executor::task]
async fn led_task(mut led: Output<'static>) {
    let start = Instant::now();
    let mut ticker = Ticker::every(BLINK);
    let mut tick: u64 = 0;
    let mut worst = Duration::from_ticks(0);

    loop {
        ticker.next().await;
        tick += 1;

        // When this toggle was due, versus when it actually got to run
        let due = start + BLINK * tick as u32;
        let late = Instant::now().saturating_duration_since(due);
        worst = worst.max(late);

        led.toggle();

        // Publish the worst of the last 20 toggles (1 s), then start over
        if tick % 20 == 0 {
            WORST_LATE_MS.store(worst.as_millis() as u32, Ordering::Relaxed);
            worst = Duration::from_ticks(0);
        }
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // Same pins as before (D5 = PB6 SCL, D4 = PB7 SDA), but `I2c::new`
    // instead of `I2c::new_blocking`: it also takes two DMA channels, one to
    // send and one to receive. LPDMA1 channels 0 and 1 are otherwise unused.
    let mut config = i2c::Config::default();
    config.frequency = Hertz::khz(400);
    let i2c = I2c::new(
        p.I2C1,
        p.PB6,
        p.PB7,
        p.LPDMA1_CH0,
        p.LPDMA1_CH1,
        Irqs,
        config,
    );

    // `Ssd1306Async` is the async version of the driver: `init` and `flush`
    // return futures to `.await`. Drawing is unchanged, since that only
    // touches the RAM buffer.
    // The display listens at I2C address 0x3C. Every data write starts with
    // the control byte 0x40, which tells it pixel data follows (not a command).
    let interface = I2CInterface::new(i2c, 0x3C, 0x40);
    let mut display = Ssd1306Async::new(interface, DisplaySize128x64, DisplayRotation::Rotate0)
        .into_buffered_graphics_mode();
    display
        .init()
        .await
        .expect("OLED did not respond at 0x3C on I2C1 (PB6/PB7)");

    // Green user LED on PB12 (active low), starting off
    let led = Output::new(p.PB12, Level::High, Speed::Low);
    spawner.spawn(unwrap!(led_task(led)));

    let frame_style = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let ball_style = PrimitiveStyle::with_fill(BinaryColor::On);
    let text_style = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);

    let (mut x, mut y) = (10, 20);
    let (mut dx, mut dy) = (2, 1);

    let mut ticker = Ticker::every(FRAME);
    let mut frames: u32 = 0;

    info!("Bouncing ball over async I2C + DMA, with an LED task alongside");

    loop {
        x += dx;
        y += dy;
        if x <= 1 || x + BALL_SIZE >= SCREEN_W - 1 {
            dx = -dx;
        }
        if y <= 1 || y + BALL_SIZE >= SCREEN_H - 1 {
            dy = -dy;
        }

        let late_ms = WORST_LATE_MS.load(Ordering::Relaxed);
        let mut label: String<24> = String::new();
        write!(label, "LED late: {} ms", late_ms).unwrap();

        display.clear(BinaryColor::Off).unwrap();
        Rectangle::new(Point::zero(), Size::new(SCREEN_W as u32, SCREEN_H as u32))
            .into_styled(frame_style)
            .draw(&mut display)
            .unwrap();
        Text::with_baseline(&label, Point::new(4, 3), text_style, Baseline::Top)
            .draw(&mut display)
            .unwrap();
        Circle::new(Point::new(x, y), BALL_SIZE as u32)
            .into_styled(ball_style)
            .draw(&mut display)
            .unwrap();

        // The DMA sends the frame while this task waits here, and the
        // executor runs the LED task (or sleeps) in the meantime
        let start = Instant::now();
        display.flush().await.unwrap();

        frames += 1;
        if frames % 150 == 0 {
            info!(
                "Frame took {} ms to send; LED task was at most {} ms late",
                start.elapsed().as_millis(),
                late_ms
            );
        }

        ticker.next().await;
    }
}
