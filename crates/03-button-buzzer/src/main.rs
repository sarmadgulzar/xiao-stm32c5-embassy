#![no_std]
#![no_main]

use defmt::info;
use embassy_executor::Spawner;
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::{Level, Output, Pull, Speed};
use embassy_stm32::{bind_interrupts, peripherals};
use embassy_time::Timer;
use {defmt_rtt as _, panic_probe as _};

bind_interrupts!(struct Irqs {
    EXTI1 => exti::InterruptHandler<peripherals::EXTI1>;
});

/// Beep the passive buzzer at about 2 kHz for 100 ms.
///
/// A passive buzzer only clicks once when its pin changes, so to make a tone
/// we flip the pin high and low over and over: 250 us high plus 250 us low
/// is a 500 us period, which is 2000 Hz, and 200 periods last 100 ms.
async fn beep(buzzer: &mut Output<'_>) {
    for _ in 0..200 {
        buzzer.set_high();
        Timer::after_micros(250).await;
        buzzer.set_low();
        Timer::after_micros(250).await;
    }
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // Passive buzzer on the expansion board, A3 = PA3, starting silent
    let mut buzzer = Output::new(p.PA3, Level::Low, Speed::Low);

    // Expansion board button on D1 = PA1. It shorts the pin to GND when
    // pressed, so enable the pull-up: idle reads high, pressed reads low.
    let mut button = ExtiInput::new_async(p.PA1, p.EXTI1, Pull::Up, Irqs);

    info!("Press the button to beep");

    loop {
        button.wait_for_falling_edge().await;
        info!("Beep!");
        beep(&mut buzzer).await;

        // Wait for release so holding the button gives only one beep
        button.wait_for_high().await;
        Timer::after_millis(50).await;
    }
}
