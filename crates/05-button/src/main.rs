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

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // Green user LED on PB12 (active low), starting off
    let mut led = Output::new(p.PB12, Level::High, Speed::Low);

    // Expansion board button on D1 = PA1. It shorts the pin to GND when
    // pressed, so enable the pull-up: idle reads high, pressed reads low.
    let mut button = ExtiInput::new_async(p.PA1, p.EXTI1, Pull::Up, Irqs);

    info!(
        "Press the button on the expansion board (idle level: {})",
        button.is_high()
    );

    loop {
        button.wait_for_falling_edge().await;
        led.toggle();
        info!(
            "Pressed, LED {}",
            if led.is_set_low() { "on" } else { "off" }
        );

        // Debounce: ignore contact bounce, then wait for release
        Timer::after_millis(50).await;
        button.wait_for_high().await;
        info!("Released");
        Timer::after_millis(50).await;
    }
}
