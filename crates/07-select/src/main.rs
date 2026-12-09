#![no_std]
#![no_main]

use defmt::info;
use embassy_executor::Spawner;
use embassy_futures::select::{Either, select};
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::{Level, Output, Pull, Speed};
use embassy_stm32::mode::Async;
use embassy_stm32::{bind_interrupts, peripherals};
use embassy_time::{Instant, Timer};
use {defmt_rtt as _, panic_probe as _};

bind_interrupts!(struct Irqs {
    EXTI1 => exti::InterruptHandler<peripherals::EXTI1>;
});

/// Reaction-time game: when the LED comes on, press the button as fast as you can.
#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // Green user LED on PB12 (active low), starting off
    let mut led = Output::new(p.PB12, Level::High, Speed::Low);

    // Button on D1 = PA1, pressed pulls it low
    let mut button = ExtiInput::new_async(p.PA1, p.EXTI1, Pull::Up, Irqs);

    info!("Reaction game: press the button as soon as the LED lights up");

    loop {
        info!("Get ready...");

        // `select` runs two futures at once and returns whichever finishes
        // first, as `Either::First` or `Either::Second`. The other future is
        // dropped right there, which cancels it.
        //
        // Race 1: the random delay against the button. Winning this race
        // means you pressed before the LED came on.
        let delay_ms = random_delay_ms();
        match select(Timer::after_millis(delay_ms), button.wait_for_falling_edge()).await {
            Either::First(()) => {} // the delay finished first: go on
            Either::Second(()) => {
                info!("Too soon! Wait for the LED.");
                wait_for_release(&mut button).await;
                Timer::after_secs(1).await;
                continue;
            }
        }

        led.set_low(); // on
        let start = Instant::now();

        // Race 2: the button against a 2 s timeout. This is the usual way to
        // put a time limit on anything that waits.
        match select(button.wait_for_falling_edge(), Timer::after_secs(2)).await {
            Either::First(()) => info!("Reaction time: {} ms", start.elapsed().as_millis()),
            Either::Second(()) => info!("Too slow!"),
        }

        led.set_high(); // off
        wait_for_release(&mut button).await;
        Timer::after_secs(1).await;
    }
}

/// A delay between 1 and 3 seconds that you can't predict.
///
/// There's no random number generator here, so use the clock instead: the
/// time now depends on exactly how fast you pressed in earlier rounds, so
/// its low digits are as good as random for a game.
fn random_delay_ms() -> u64 {
    1000 + Instant::now().as_micros() % 2000
}

/// Wait until the button is up, then give its contacts time to settle
async fn wait_for_release(button: &mut ExtiInput<'_, Async>) {
    button.wait_for_high().await;
    Timer::after_millis(50).await;
}
