//! The 128x64 SSD1306 OLED on the expansion board, on I2C1 (PB6/PB7)

use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::{Async, Blocking};
use ssd1306::mode::BufferedGraphicsMode;
use ssd1306::mode::BufferedGraphicsModeAsync;
use ssd1306::prelude::*;
use ssd1306::{Ssd1306, Ssd1306Async};

/// The full display type, spelled out once
pub type Display = Ssd1306<
    I2CInterface<I2c<'static, Blocking, i2c::Master>>,
    DisplaySize128x64,
    BufferedGraphicsMode<DisplaySize128x64>,
>;

/// Set up the display, drawing into a buffer in RAM that `flush()` sends.
///
/// It listens at I2C address 0x3C, and every data write starts with the
/// control byte 0x40, which tells it pixel data follows (not a command).
/// `Rotate0` reads correctly with the board's labels upright.
///
/// `flush()` uses *blocking* I2C and keeps the CPU busy for about 25 ms.
/// Tasks with tight timing (like a stepper motor) should run at a higher
/// priority; see the stepper examples.
pub fn new(i2c: I2c<'static, Blocking, i2c::Master>) -> Display {
    let interface = I2CInterface::new(i2c, 0x3C, 0x40);
    let mut display = Ssd1306::new(interface, DisplaySize128x64, DisplayRotation::Rotate0)
        .into_buffered_graphics_mode();
    display
        .init()
        .expect("OLED did not respond at 0x3C on I2C1 (PB6/PB7)");
    display
}

/// The display driven over async I2C with DMA (see `11-async-i2c`):
/// `flush().await` lets other tasks run while the frame is sent
pub type AsyncDisplay = Ssd1306Async<
    I2CInterface<I2c<'static, Async, i2c::Master>>,
    DisplaySize128x64,
    BufferedGraphicsModeAsync<DisplaySize128x64>,
>;

/// Like [`new`], for an async (DMA) I2C bus
pub async fn new_async(i2c: I2c<'static, Async, i2c::Master>) -> AsyncDisplay {
    let interface = I2CInterface::new(i2c, 0x3C, 0x40);
    let mut display = Ssd1306Async::new(interface, DisplaySize128x64, DisplayRotation::Rotate0)
        .into_buffered_graphics_mode();
    display
        .init()
        .await
        .expect("OLED did not respond at 0x3C on I2C1 (PB6/PB7)");
    display
}
