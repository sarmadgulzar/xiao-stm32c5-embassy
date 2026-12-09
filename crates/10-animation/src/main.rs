#![no_std]
#![no_main]

use core::sync::atomic::{AtomicBool, Ordering};

use defmt::{info, unwrap};
use embassy_executor::Spawner;
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::Pull;
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Async;
use embassy_stm32::time::Hertz;
use embassy_stm32::{bind_interrupts, peripherals};
use embassy_time::{Duration, Instant, Ticker, Timer};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::FONT_6X10;
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Baseline, Text};
use ssd1306::prelude::*;
use ssd1306::Ssd1306;
use {defmt_rtt as _, panic_probe as _};

bind_interrupts!(struct Irqs {
    EXTI1 => exti::InterruptHandler<peripherals::EXTI1>;
});

/// Shared between the button task (writes) and the animation (reads).
///
/// An atomic is the simplest thing two tasks can share: reads and writes
/// happen in one step, so no task ever sees a half-written value, and no
/// lock is needed. For a single on/off flag like this, that's all it takes.
static PAUSED: AtomicBool = AtomicBool::new(false);

const SCREEN_W: i32 = 128;
const SCREEN_H: i32 = 64;
const BALL_SIZE: i32 = 8;

/// Time between frames: 33 ms is about 30 frames per second
const FRAME: Duration = Duration::from_millis(33);

/// Toggle the pause flag on every button press
#[embassy_executor::task]
async fn button_task(mut button: ExtiInput<'static, Async>) {
    loop {
        button.wait_for_falling_edge().await;

        // `fetch_xor(true)` flips the flag and returns the old value
        let was_paused = PAUSED.fetch_xor(true, Ordering::Relaxed);
        info!("{}", if was_paused { "Resumed" } else { "Paused" });

        button.wait_for_high().await;
        Timer::after_millis(50).await;
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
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
    let button = ExtiInput::new_async(p.PA1, p.EXTI1, Pull::Up, Irqs);
    spawner.spawn(unwrap!(button_task(button)));

    let frame_style = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let ball_style = PrimitiveStyle::with_fill(BinaryColor::On);
    let text_style = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);

    // Ball position (top-left corner) and speed in pixels per frame
    let (mut x, mut y) = (10, 20);
    let (mut dx, mut dy) = (2, 1);

    info!("Bouncing ball: press the button to pause or resume");

    // A Ticker fires every FRAME, measured from when it was created rather
    // than from when we last finished. If drawing takes 25 ms, the next
    // tick comes 8 ms later, not 33. `Timer::after(FRAME)` in a loop would
    // add the drawing time to every frame and run slow.
    let mut ticker = Ticker::every(FRAME);
    let mut frames: u32 = 0;

    loop {
        let paused = PAUSED.load(Ordering::Relaxed);

        if !paused {
            x += dx;
            y += dy;

            // Bounce off the inside of the 1-pixel border
            if x <= 1 || x + BALL_SIZE >= SCREEN_W - 1 {
                dx = -dx;
            }
            if y <= 1 || y + BALL_SIZE >= SCREEN_H - 1 {
                dy = -dy;
            }
        }

        let start = Instant::now();

        display.clear(BinaryColor::Off).unwrap();
        Rectangle::new(Point::zero(), Size::new(SCREEN_W as u32, SCREEN_H as u32))
            .into_styled(frame_style)
            .draw(&mut display)
            .unwrap();
        Circle::new(Point::new(x, y), BALL_SIZE as u32)
            .into_styled(ball_style)
            .draw(&mut display)
            .unwrap();
        if paused {
            Text::with_baseline("PAUSED", Point::new(46, 4), text_style, Baseline::Top)
                .draw(&mut display)
                .unwrap();
        }
        display.flush().unwrap();

        // Sending the 1 KB frame over 400 kHz I2C is most of the work, so
        // log the cost every 150 frames (about 5 s) to see how much of each
        // 33 ms frame it uses
        frames += 1;
        if frames % 150 == 0 {
            info!("Drawing a frame took {} ms", start.elapsed().as_millis());
        }

        ticker.next().await;
    }
}
