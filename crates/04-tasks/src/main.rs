#![no_std]
#![no_main]

use defmt::{info, unwrap};
use embassy_executor::Spawner;
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::{Level, Output, Pull, Speed};
use embassy_stm32::{bind_interrupts, peripherals};
use embassy_time::Timer;
use {defmt_rtt as _, panic_probe as _};

bind_interrupts!(struct Irqs {
    EXTI1 => exti::InterruptHandler<peripherals::EXTI1>;
});

/// Blink the LED forever. This runs as its own task, so it keeps going
/// no matter what `main` is doing.
///
/// A task can outlive `main`'s local variables, so everything it takes
/// must be `'static`. Pins from `embassy_stm32::init` are, so passing the
/// `Output` in by value works.
#[embassy_executor::task]
async fn blink(mut led: Output<'static>) {
    loop {
        led.set_low(); // on (active low)
        Timer::after_millis(500).await;
        led.set_high(); // off
        Timer::after_millis(500).await;
    }
}

/// Beep the passive buzzer at about 2 kHz for 100 ms (same as 03-button-buzzer).
async fn beep(buzzer: &mut Output<'_>) {
    for _ in 0..200 {
        buzzer.set_high();
        Timer::after_micros(250).await;
        buzzer.set_low();
        Timer::after_micros(250).await;
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // Green user LED on PB12 (active low), starting off
    let led = Output::new(p.PB12, Level::High, Speed::Low);

    // Passive buzzer on A3 = PA3, starting silent
    let mut buzzer = Output::new(p.PA3, Level::Low, Speed::Low);

    // Button on D1 = PA1, pressed pulls it low
    let mut button = ExtiInput::new_async(p.PA1, p.EXTI1, Pull::Up, Irqs);

    // Start the blink task. From here on it runs alongside main: whenever
    // one of them is waiting (`.await`), the executor runs the other.
    spawner.spawn(unwrap!(blink(led)));

    info!("LED is blinking on its own; press the button to beep");

    loop {
        button.wait_for_falling_edge().await;
        info!("Beep!");
        beep(&mut buzzer).await;

        button.wait_for_high().await;
        Timer::after_millis(50).await;
    }
}
