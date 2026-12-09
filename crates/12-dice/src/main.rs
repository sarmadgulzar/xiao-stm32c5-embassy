#![no_std]
#![no_main]

use defmt::info;
use embassy_executor::Spawner;
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::Pull;
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Blocking;
use embassy_stm32::rcc::mux::Clksel;
use embassy_stm32::rng::Rng;
use embassy_stm32::time::Hertz;
use embassy_stm32::{Config, bind_interrupts, peripherals};
use embassy_time::Timer;
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{
    Circle, CornerRadii, PrimitiveStyle, Rectangle, RoundedRectangle,
};
use ssd1306::Ssd1306;
use ssd1306::mode::BufferedGraphicsMode;
use ssd1306::prelude::*;
use {defmt_rtt as _, panic_probe as _};

bind_interrupts!(struct Irqs {
    EXTI1 => exti::InterruptHandler<peripherals::EXTI1>;
});

/// The full display type, spelled out once: an SSD1306 on blocking I2C,
/// 128x64, with a RAM buffer to draw into
type Display = Ssd1306<
    I2CInterface<I2c<'static, Blocking, i2c::Master>>,
    DisplaySize128x64,
    BufferedGraphicsMode<DisplaySize128x64>,
>;

/// The die face: a 48x48 square in the middle of the 128x64 screen
const DIE_SIZE: i32 = 48;
const DIE_LEFT: i32 = (128 - DIE_SIZE) / 2;
const DIE_TOP: i32 = (64 - DIE_SIZE) / 2;

/// Delays between the tumbling faces, getting slower like a real die
/// coming to rest
const TUMBLE_MS: [u64; 10] = [30, 30, 40, 50, 60, 80, 100, 130, 170, 220];

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    // The RNG needs a 48 MHz clock. The XIAO has no crystal for one, so take
    // it from the internal 144 MHz oscillator divided by 3 (as the USB
    // keyboard example does).
    let mut config = Config::default();
    config.rcc.mux.clk48sel = Clksel::Hsidiv3;
    let p = embassy_stm32::init(config);

    // The hardware random number generator. It samples electrical noise
    // inside the chip, so its numbers are truly unpredictable, unlike the
    // clock trick in 07-select.
    let mut rng = Rng::new_blocking(p.RNG);

    // OLED on I2C1: D5 = PB6 (SCL), D4 = PB7 (SDA), same as 08-oled
    let mut i2c_config = i2c::Config::default();
    i2c_config.frequency = Hertz::khz(400);
    let i2c = I2c::new_blocking(p.I2C1, p.PB6, p.PB7, i2c_config);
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

    let mut face = roll(&mut rng);
    draw_die(&mut display, face);
    info!("Press the button to roll the die");

    loop {
        button.wait_for_falling_edge().await;

        // Tumble: flash random faces, slowing down, then land on the last
        for delay_ms in TUMBLE_MS {
            face = roll(&mut rng);
            draw_die(&mut display, face);
            Timer::after_millis(delay_ms).await;
        }
        info!("Rolled a {}", face);

        button.wait_for_high().await;
        Timer::after_millis(50).await;
    }
}

/// A random number from 1 to 6.
///
/// `% 6` maps the 32-bit random number onto 0..=5. Strictly, 2^32 doesn't
/// divide evenly by 6, so a few results are more likely than others, but
/// only by about one part in a billion.
fn roll(rng: &mut Rng<'_, Blocking>) -> u8 {
    (rng.blocking_next_u32() % 6) as u8 + 1
}

/// Draw a die showing `face` (1 to 6) and send it to the screen
fn draw_die(display: &mut Display, face: u8) {
    let _ = display.clear(BinaryColor::Off);

    let outline = Rectangle::new(
        Point::new(DIE_LEFT, DIE_TOP),
        Size::new(DIE_SIZE as u32, DIE_SIZE as u32),
    );
    let _ = RoundedRectangle::new(outline, CornerRadii::new(Size::new(6, 6)))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 2))
        .draw(display);

    // Pips sit on a 3x3 grid inside the die: left/top, middle, right/bottom
    let (lo, mid, hi) = (12, 24, 36);
    let pips: &[(i32, i32)] = match face {
        1 => &[(mid, mid)],
        2 => &[(lo, lo), (hi, hi)],
        3 => &[(lo, lo), (mid, mid), (hi, hi)],
        4 => &[(lo, lo), (hi, lo), (lo, hi), (hi, hi)],
        5 => &[(lo, lo), (hi, lo), (mid, mid), (lo, hi), (hi, hi)],
        _ => &[(lo, lo), (hi, lo), (lo, mid), (hi, mid), (lo, hi), (hi, hi)],
    };
    for &(x, y) in pips {
        let _ = Circle::with_center(Point::new(DIE_LEFT + x, DIE_TOP + y), 9)
            .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
            .draw(display);
    }

    display.flush().unwrap();
}
