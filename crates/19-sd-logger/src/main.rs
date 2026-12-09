#![no_std]
#![no_main]

use core::fmt::Write;

use defmt::{error, info};
use embassy_executor::Spawner;
use embassy_futures::select::{Either, select};
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::{Level, Output, Pull, Speed};
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Blocking;
use embassy_stm32::spi::{self, Spi};
use embassy_stm32::time::Hertz;
use embassy_stm32::{bind_interrupts, peripherals};
use embassy_time::{Delay, Duration, Instant, Ticker};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_10X20};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};
use embedded_hal_bus::spi::ExclusiveDevice;
use embedded_sdmmc::{Mode, SdCard, TimeSource, Timestamp, VolumeIdx, VolumeManager};
use heapless::String;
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

type Imu = I2c<'static, Blocking, i2c::Master>;

/// The LSM6DS3TR-C accelerometer/gyroscope soldered on the XIAO itself
const IMU_ADDR: u8 = 0x6A;
const WHO_AM_I: u8 = 0x0F; // always reads 0x6A on this chip
const CTRL1_XL: u8 = 0x10; // accelerometer speed and range
const CTRL3_C: u8 = 0x12; // general settings
const OUT_TEMP_L: u8 = 0x20; // first of 2 bytes: temperature

/// How often to take (and log) a reading
const LOG_EVERY: Duration = Duration::from_secs(2);

/// Files are named LOG000.CSV, LOG001.CSV, ... A new one for every boot.
const MAX_FILES: u16 = 1000;

/// embedded-sdmmc stamps every file it creates or changes with a date and
/// time. The RTC on the expansion board has no coin cell yet, so there's no
/// real clock to ask: every file just gets the same fixed date.
struct FixedClock;

impl TimeSource for FixedClock {
    fn get_timestamp(&self) -> Timestamp {
        Timestamp::from_calendar(2026, 12, 9, 12, 0, 0).unwrap()
    }
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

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

    // IMU on I2C2 (PB3/PB4), as in 13-imu-level, including the fix for
    // Embassy's wrong alternate function number for these pins
    let mut imu_config = i2c::Config::default();
    imu_config.frequency = Hertz::khz(400);
    let mut imu = I2c::new_blocking(p.I2C2, p.PB3, p.PB4, imu_config);
    embassy_stm32::pac::GPIOB.afr(0).modify(|w| {
        w.set_afr(3, 9);
        w.set_afr(4, 9);
    });
    let id = read_reg(&mut imu, WHO_AM_I);
    assert_eq!(id, 0x6A, "unexpected IMU at 0x6A on I2C2 (PB3/PB4)");

    // CTRL3_C = 0x44: BDU (bit 6) keeps the two temperature bytes from
    // coming from different readings; IF_INC (bit 2) lets one read get both.
    write_reg(&mut imu, CTRL3_C, 0x44);
    // The temperature sensor only runs while the accelerometer or gyro is
    // on. CTRL1_XL = 0x10 turns the accelerometer on at its slowest normal
    // speed (12.5 readings per second), which is plenty for temperature.
    write_reg(&mut imu, CTRL1_XL, 0x10);

    let mut button = ExtiInput::new_async(p.PA1, p.EXTI1, Pull::Up, Irqs);

    draw(&mut display, "SD card...", "", "", "");

    // The SD card slot on the expansion board is wired to SPI3:
    // SCK = D8 = PE2, MISO = D9 = PB0, MOSI = D10 = PB15, CS = D2 = PA2.
    //
    // Every SD card can speak SPI as well as its own faster 4-bit bus. In
    // SPI mode it must be woken up slowly (100-400 kHz); only once it's
    // ready can the clock go up.
    let mut spi_config = spi::Config::default();
    spi_config.frequency = Hertz::khz(400);
    let mut spi = Spi::new_blocking(p.SPI3, p.PE2, p.PB15, p.PB0, spi_config);
    let cs = Output::new(p.PA2, Level::High, Speed::VeryHigh);

    // Wake-up ritual from the SD spec: at least 74 clock pulses with chip
    // select high (card not selected), so the card can finish powering up.
    // 10 bytes of 0xFF is 80 pulses.
    spi.blocking_write(&[0xFFu8; 10]).unwrap();

    // ExclusiveDevice pairs the bus with its chip-select pin: it pulls CS
    // low around every transfer. "Exclusive" because nothing else is on
    // this bus.
    let spi_device = ExclusiveDevice::new(spi, cs, Delay).unwrap();
    let sdcard = SdCard::new(spi_device, Delay);

    // The first real request makes embedded-sdmmc wake the card up
    let size = match sdcard.num_bytes() {
        Ok(size) => size,
        Err(e) => {
            error!("SD card did not respond: {:?}", e);
            fail(&mut display, "No SD card?").await
        }
    };
    info!(
        "SD card: {} MB ({:?})",
        size / 1_000_000,
        sdcard.get_card_type()
    );

    // The card is ready: switch the clock up to 12 MHz
    sdcard.spi(|dev| {
        let mut fast = spi::Config::default();
        fast.frequency = Hertz::mhz(12);
        dev.bus_mut().set_config(&fast).unwrap();
    });

    // VolumeManager understands FAT16/FAT32. Volume 0 is the first
    // partition, which is how cards come formatted from the factory.
    let volume_mgr = VolumeManager::new(sdcard, FixedClock);
    let volume = match volume_mgr.open_volume(VolumeIdx(0)) {
        Ok(volume) => volume,
        Err(e) => {
            error!("Could not open partition 0: {:?}", e);
            fail(&mut display, "Not FAT formatted?").await
        }
    };
    let root = volume.open_root_dir().unwrap();

    // Pick the first LOGnnn.CSV that doesn't exist yet. FAT without long
    // file name support means 8.3 names: up to 8 characters, a dot, and 3.
    let mut name: String<12> = String::new();
    let mut found = false;
    for n in 0..MAX_FILES {
        name.clear();
        write!(name, "LOG{:03}.CSV", n).unwrap();
        if let Err(embedded_sdmmc::Error::NotFound) = root.find_directory_entry(name.as_str()) {
            found = true;
            break;
        }
    }
    if !found {
        fail(&mut display, "Card full of logs").await
    }

    let file = root
        .open_file_in_dir(name.as_str(), Mode::ReadWriteCreate)
        .unwrap();
    file.write(b"seconds,celsius\n").unwrap();
    file.flush().unwrap();
    info!("Logging to {}", name.as_str());

    let start = Instant::now();
    let mut logging = true;
    let mut rows: u32 = 0;
    let mut ticker = Ticker::every(LOG_EVERY);

    loop {
        match select(ticker.next(), button.wait_for_falling_edge()).await {
            Either::First(()) => {}
            Either::Second(()) => {
                logging = !logging;
                info!("Logging {}", if logging { "resumed" } else { "paused" });
            }
        }

        let celsius = read_temperature(&mut imu);
        let seconds = start.elapsed().as_secs();

        if logging {
            let mut line: String<32> = String::new();
            write!(line, "{},{:.2}\n", seconds, celsius).unwrap();
            if let Err(e) = file.write(line.as_bytes()) {
                error!("Write failed: {:?}", e);
                fail(&mut display, "Write failed").await
            }
            // Flushing after every line updates the file's size in the
            // directory too, so the card can be pulled out at any moment
            // without losing more than the current line
            file.flush().unwrap();
            rows += 1;
            info!("{} s: {} C", seconds, celsius);
        }

        let mut temp_text: String<16> = String::new();
        write!(temp_text, "{:.1} C", celsius).unwrap();
        let mut status: String<24> = String::new();
        if logging {
            write!(status, "Logging, {} rows", rows).unwrap();
        } else {
            write!(status, "Paused, {} rows", rows).unwrap();
        }
        let hint = if logging {
            "Button: pause"
        } else {
            "Button: resume"
        };
        draw(&mut display, &name, &temp_text, &status, hint);
    }
}

/// The IMU's temperature: a signed 16-bit number where 0 means 25 °C and
/// every 256 counts is one degree. It measures the IMU chip itself, and
/// it isn't calibrated: the datasheet allows it to be off by up to ±15 °C
/// (this board reads about 9 °C indoors). Fine for watching changes, not
/// for absolute readings, but the point of this example is the SD card.
fn read_temperature(imu: &mut Imu) -> f32 {
    let mut bytes = [0u8; 2];
    imu.blocking_write_read(IMU_ADDR, &[OUT_TEMP_L], &mut bytes)
        .expect("IMU did not respond at 0x6A on I2C2 (PB3/PB4)");
    let raw = i16::from_le_bytes(bytes);
    25.0 + raw as f32 / 256.0
}

/// File name, big temperature, and two lines of status
fn draw(display: &mut Display, line1: &str, big_text: &str, line3: &str, line4: &str) {
    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let big = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    let centered = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Top)
        .build();

    display.clear(BinaryColor::Off).unwrap();
    Text::with_text_style(line1, Point::new(64, 0), small, centered)
        .draw(display)
        .unwrap();
    Text::with_text_style(big_text, Point::new(64, 14), big, centered)
        .draw(display)
        .unwrap();
    Text::with_text_style(line3, Point::new(64, 40), small, centered)
        .draw(display)
        .unwrap();
    Text::with_text_style(line4, Point::new(64, 52), small, centered)
        .draw(display)
        .unwrap();
    display.flush().unwrap();
}

/// Show what went wrong and stop here
async fn fail(display: &mut Display, message: &str) -> ! {
    draw(display, "SD card error", "", message, "Check card, reset");
    core::future::pending().await
}

fn read_reg(imu: &mut Imu, reg: u8) -> u8 {
    let mut value = [0u8; 1];
    imu.blocking_write_read(IMU_ADDR, &[reg], &mut value)
        .expect("IMU did not respond at 0x6A on I2C2 (PB3/PB4)");
    value[0]
}

fn write_reg(imu: &mut Imu, reg: u8, value: u8) {
    imu.blocking_write(IMU_ADDR, &[reg, value])
        .expect("IMU did not respond at 0x6A on I2C2 (PB3/PB4)");
}
