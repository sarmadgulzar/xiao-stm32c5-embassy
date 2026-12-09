#![no_std]
#![no_main]

use defmt::info;
use embassy_executor::Spawner;
use embassy_futures::select::{Either, select};
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::{Level, Output, Pull, Speed};
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Blocking;
use embassy_stm32::pac::{PWR, RCC, TAMP};
use embassy_stm32::time::Hertz;
use embassy_stm32::wdg::IndependentWatchdog;
use embassy_stm32::{bind_interrupts, peripherals};
use embassy_time::{Duration, Ticker};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_10X20};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};
use ssd1306::Ssd1306;
use ssd1306::mode::BufferedGraphicsMode;
use ssd1306::prelude::*;
use {defmt_rtt as _, panic_probe as _};

bind_interrupts!(struct Irqs {
    EXTI1 => exti::InterruptHandler<peripherals::EXTI1>;
});

/// The full display type, spelled out once (as in 12-dice)
type Display = Ssd1306<
    I2CInterface<I2c<'static, Blocking, i2c::Master>>,
    DisplaySize128x64,
    BufferedGraphicsMode<DisplaySize128x64>,
>;

/// If the watchdog isn't petted for this long, it resets the chip
const TIMEOUT_US: u32 = 1_000_000;

/// The note left in backup register 0 just before freezing. Any value
/// works, as long as it's unlikely to be there by chance; these bytes spell
/// "WDOG" in ASCII.
const FROZE_MARKER: u32 = 0x5744_4F47;

/// Pet it well within the timeout, so normal hiccups never trigger it
const PET_EVERY: Duration = Duration::from_millis(250);

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // Why did we start? Read it first, before anything else can disturb it.
    enable_backup_registers();
    let reason = reset_reason();
    info!("Last reset: {}", reason);

    // OLED on I2C1 (PB6/PB7), as in 08-oled
    let mut config = i2c::Config::default();
    config.frequency = Hertz::khz(400);
    let i2c = I2c::new_blocking(p.I2C1, p.PB6, p.PB7, config);
    let interface = I2CInterface::new(i2c, 0x3C, 0x40);
    let mut display = Ssd1306::new(interface, DisplaySize128x64, DisplayRotation::Rotate0)
        .into_buffered_graphics_mode();
    display
        .init()
        .expect("OLED did not respond at 0x3C on I2C1 (PB6/PB7)");

    let mut led = Output::new(p.PB12, Level::High, Speed::Low);
    let mut button = ExtiInput::new_async(p.PA1, p.EXTI1, Pull::Up, Irqs);

    draw(
        &mut display,
        reason,
        "Running, LED blinks",
        "Button: freeze",
    );

    // The independent watchdog (IWDG) runs from its own 32 kHz oscillator,
    // separate from the main clock, so it keeps counting even if the main
    // clock or the code fails. Once started ("unleashed") nothing can stop
    // it except a reset.
    let mut watchdog = IndependentWatchdog::new(p.IWDG, TIMEOUT_US);
    watchdog.unleash();

    let mut ticker = Ticker::every(PET_EVERY);

    loop {
        match select(ticker.next(), button.wait_for_falling_edge()).await {
            Either::First(()) => {
                // Still running normally: pet the watchdog, blink the LED
                watchdog.pet();
                led.toggle();
            }
            Either::Second(()) => {
                info!("Freezing! The watchdog should reset us in about 1 s");
                draw(&mut display, reason, "Frozen!", "Watchdog resets in 1 s");
                led.set_high(); // off

                // Leave a note for after the reset: the bootloader wipes the
                // chip's own reset flags, but not the backup registers
                TAMP.bkpr(0).write_value(FROZE_MARKER);

                // A deliberate bug: an endless loop that never reaches an
                // `.await`. The executor can't run anything else, so the
                // watchdog never gets petted, and when it runs out it
                // resets the chip.
                #[allow(clippy::empty_loop)]
                loop {}
            }
        }
    }
}

/// Show the reset reason and two lines of status
fn draw(display: &mut Display, reason: &str, line2: &str, line3: &str) {
    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let big = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    let centered = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Top)
        .build();

    display.clear(BinaryColor::Off).unwrap();
    Text::with_text_style("Last reset:", Point::new(64, 0), small, centered)
        .draw(display)
        .unwrap();
    Text::with_text_style(reason, Point::new(64, 12), big, centered)
        .draw(display)
        .unwrap();
    Text::with_text_style(line2, Point::new(64, 40), small, centered)
        .draw(display)
        .unwrap();
    Text::with_text_style(line3, Point::new(64, 52), small, centered)
        .draw(display)
        .unwrap();
    display.flush().unwrap();
}

/// Turn on access to the TAMP backup registers: 32 registers of 32 bits
/// that keep their values through every kind of reset (they're only lost
/// when power is removed). They need their bus clock on, and the RTC
/// domain's write protection off.
fn enable_backup_registers() {
    RCC.apb3enr().modify(|w| w.set_rtcapben(true));
    PWR.rtccr().modify(|w| w.set_drtcp(true));
}

/// Why the chip last reset.
///
/// First check our own note in backup register 0: if it's there, the
/// program froze on purpose and the watchdog must have reset it. Clear it
/// so the next reset doesn't see it.
///
/// Otherwise fall back to the RCC reset status register (RSR). On this
/// board the TinyUF2 bootloader runs first after every reset, and the flags
/// arrive here already cleared (most likely by the bootloader), so this
/// usually says "Unknown". With the flags intact, the order of the checks
/// would matter:
///
/// Every reset also pulls the reset pin low inside the chip, so the "reset
/// pin" flag is set along with the others. Check the specific causes
/// first, and only call it a button press if nothing else is set. Then
/// clear all the flags (RMVF), so the next reset starts fresh.
fn reset_reason() -> &'static str {
    if TAMP.bkpr(0).read() == FROZE_MARKER {
        TAMP.bkpr(0).write_value(0);
        RCC.rsr().modify(|w| w.set_rmvf(true));
        return "Watchdog";
    }

    let rsr = RCC.rsr().read();
    let reason = if rsr.iwdgrstf() {
        "Watchdog"
    } else if rsr.wwdgrstf() {
        "Window wdg"
    } else if rsr.sftrstf() {
        "Software" // e.g. probe-rs resetting the chip after flashing
    } else if rsr.borrstf() {
        "Power on" // brown-out: the supply came up from (near) zero
    } else if rsr.lpwrrstf() {
        "Low power"
    } else if rsr.pinrstf() {
        "Reset pin" // the RESET button
    } else {
        "Unknown" // no flags: something cleared them before us
    };
    RCC.rsr().modify(|w| w.set_rmvf(true));
    reason
}
