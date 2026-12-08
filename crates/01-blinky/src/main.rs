#![no_std]
#![no_main]

use defmt::info;
use embassy_executor::Spawner;
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_time::Timer;
use {defmt_rtt as _, panic_probe as _};

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // Initialize the green user LED on PB12 (active low), starting off
    let mut led = Output::new(p.PB12, Level::High, Speed::Low);

    info!("Starting blinky...");

    loop {
        info!("LED on");
        led.set_low();
        Timer::after_millis(1000).await;

        info!("LED off");
        led.set_high();
        Timer::after_millis(1000).await;
    }
}
