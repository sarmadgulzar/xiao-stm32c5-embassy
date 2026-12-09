#![no_std]
#![no_main]

use defmt::{info, unwrap};
use embassy_executor::Spawner;
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::{Level, Output, Pull, Speed};
use embassy_stm32::{bind_interrupts, peripherals};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::Timer;
use {defmt_rtt as _, panic_probe as _};

bind_interrupts!(struct Irqs {
    EXTI1 => exti::InterruptHandler<peripherals::EXTI1>;
});

/// The new blink delay in milliseconds, sent from `main` to the blink task.
///
/// A `Signal` holds at most one value: sending again before the receiver
/// takes it just overwrites the old one. That suits a setting like this,
/// where only the latest speed matters. It's a `static` so both tasks can
/// reach it, and `CriticalSectionRawMutex` makes it safe to share.
static BLINK_DELAY: Signal<CriticalSectionRawMutex, u64> = Signal::new();

/// Blink the LED, picking up a new speed whenever `main` sends one.
#[embassy_executor::task]
async fn blink(mut led: Output<'static>) {
    let mut delay_ms = 500;

    loop {
        // `try_take` doesn't wait: it returns `Some` if a new value was
        // sent since we last looked, and `None` otherwise.
        if let Some(new_delay) = BLINK_DELAY.try_take() {
            delay_ms = new_delay;
            info!("Blink task: now {} ms", delay_ms);
        }

        led.set_low(); // on (active low)
        Timer::after_millis(delay_ms).await;
        led.set_high(); // off
        Timer::after_millis(delay_ms).await;
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // Green user LED on PB12 (active low), starting off
    let led = Output::new(p.PB12, Level::High, Speed::Low);

    // Button on D1 = PA1, pressed pulls it low
    let mut button = ExtiInput::new_async(p.PA1, p.EXTI1, Pull::Up, Irqs);

    spawner.spawn(unwrap!(blink(led)));

    // Each press moves to the next speed, wrapping back to the start
    let speeds_ms = [500, 250, 100, 50];
    let mut index = 0;

    info!("Press the button to change the blink speed");

    loop {
        button.wait_for_falling_edge().await;

        index = (index + 1) % speeds_ms.len();
        info!("Pressed: asking for {} ms", speeds_ms[index]);
        BLINK_DELAY.signal(speeds_ms[index]);

        button.wait_for_high().await;
        Timer::after_millis(50).await;
    }
}
