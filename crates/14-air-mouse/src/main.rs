#![no_std]
#![no_main]

use defmt::{info, warn};
use embassy_executor::Spawner;
use embassy_futures::join::join;
use embassy_stm32::gpio::{Input, Pull};
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Blocking;
use embassy_stm32::pac::crs::vals::Syncsrc;
use embassy_stm32::pac::{CRS, RCC};
use embassy_stm32::time::Hertz;
use embassy_stm32::usb::Driver;
use embassy_stm32::{Config, bind_interrupts, peripherals, usb};
use embassy_time::{Duration, Ticker, Timer};
use embassy_usb::Builder;
use embassy_usb::class::hid::device::{Config as HidConfig, HidWriter, State};
use embassy_usb::class::hid::{HidBootProtocol, HidSubclass, MouseReport};
use {defmt_rtt as _, panic_probe as _};

bind_interrupts!(struct Irqs {
    USB_DRD_FS => usb::InterruptHandler<peripherals::USB>;
});

/// The LSM6DS3TR-C on the XIAO, as in 13-imu-level
const IMU_ADDR: u8 = 0x6A;
const WHO_AM_I: u8 = 0x0F;
const CTRL1_XL: u8 = 0x10;
const CTRL3_C: u8 = 0x12;
const OUTX_L_XL: u8 = 0x28;
const G_PER_COUNT: f32 = 0.061 / 1000.0;

/// How often to send a mouse report: 100 times a second
const REPORT_EVERY: Duration = Duration::from_millis(10);

/// Tilts smaller than this (about 3 degrees) don't move the pointer, so it
/// stays put while the board sits roughly flat
const DEAD_ZONE_G: f32 = 0.05;

/// Pointer speed, in mouse "counts" per report, at a tilt of FULL_TILT_G
/// (about 30 degrees) past the dead zone. Speed grows with the square of the
/// tilt: small tilts for precise moves, big tilts to cross the screen.
const MAX_SPEED: f32 = 20.0;
const FULL_TILT_G: f32 = 0.5;

type Imu<'d> = I2c<'d, Blocking, i2c::Master>;

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    // USB needs a 48 MHz clock; the XIAO has no crystal, so use the internal
    // oscillator / 3, kept accurate by the CRS below (same as the USB
    // keyboard example)
    let mut config = Config::default();
    config.rcc.mux.clk48sel = embassy_stm32::rcc::mux::Clksel::Hsidiv3;
    let p = embassy_stm32::init(config);

    // The internal oscillator is only accurate to about 1%, but USB needs
    // 0.25%. The clock recovery system (CRS) trims it against the packets
    // the computer sends every millisecond. Embassy has no CRS driver for
    // the C5 yet, so turn it on through the registers.
    RCC.apb1lenr().modify(|w| w.set_crsen(true));
    CRS.cfgr().modify(|w| w.set_syncsrc(Syncsrc::Usb));
    CRS.cr().modify(|w| {
        w.set_autotrimen(true);
        w.set_cen(true);
    });

    // IMU on I2C2: SCL = PB3, SDA = PB4, with the AF9 fix from 13-imu-level
    let mut imu_config = i2c::Config::default();
    imu_config.frequency = Hertz::khz(400);
    let mut imu = I2c::new_blocking(p.I2C2, p.PB3, p.PB4, imu_config);
    embassy_stm32::pac::GPIOB.afr(0).modify(|w| {
        w.set_afr(3, 9);
        w.set_afr(4, 9);
    });
    assert_eq!(read_reg(&mut imu, WHO_AM_I), 0x6A, "IMU not found on I2C2");
    write_reg(&mut imu, CTRL3_C, 0x44); // whole readings, auto-increment
    write_reg(&mut imu, CTRL1_XL, 0x40); // 104 readings/s, ±2 g

    // The button is the left mouse button. Reading its level every report
    // (100 times a second) is simpler than an interrupt here, and the 10 ms
    // between reads also hides contact bounce.
    let button = Input::new(p.PA1, Pull::Up);

    // USB full-speed device on the USB-C connector (PA12 = D+, PA11 = D-)
    let driver = Driver::new(p.USB, p.PA12, p.PA11, Irqs);

    let mut usb_config = embassy_usb::Config::new(0xc0de, 0xcafe);
    usb_config.manufacturer = Some("Embassy");
    usb_config.product = Some("XIAO STM32C5 air mouse");
    usb_config.serial_number = Some("12345678");
    usb_config.max_power = 100;

    let mut config_descriptor = [0; 256];
    let mut bos_descriptor = [0; 256];
    let mut control_buf = [0; 64];
    let mut state = State::new();

    let mut builder = Builder::new(
        driver,
        usb_config,
        &mut config_descriptor,
        &mut bos_descriptor,
        &mut [], // no Microsoft OS descriptors
        &mut control_buf,
    );

    // A standard "boot" mouse: 4-byte reports of buttons, x, y and wheel.
    // The computer asks for a report every 10 ms.
    let hid_config = HidConfig {
        report_descriptor: MouseReport::DESCRIPTOR,
        request_handler: None,
        poll_ms: 10,
        max_packet_size: 4,
        hid_subclass: HidSubclass::Boot,
        hid_boot_protocol: HidBootProtocol::Mouse,
        interface_name: None,
    };
    let mut writer = HidWriter::<_, 4>::new(&mut builder, &mut state, hid_config);

    let mut usb = builder.build();

    let mouse = async {
        // Calibrate: whatever tilt the board has while it sits still now is
        // "level". This cancels both a sloped desk and the sensor's own small
        // offset (13-imu-level read about 1.3 degrees on a flat desk).
        info!("Calibrating, keep the board still...");
        Timer::after_millis(200).await; // let the first readings settle
        let (mut zero_x, mut zero_y) = (0.0, 0.0);
        for _ in 0..32 {
            let (x, y) = read_tilt(&mut imu);
            zero_x += x / 32.0;
            zero_y += y / 32.0;
            Timer::after_millis(10).await;
        }
        info!("Level is x {} g, y {} g", zero_x, zero_y);

        // Wait until the computer has set the mouse up
        writer.ready().await;
        info!("USB mouse ready: tilt to move, button to click");

        // Leftover fractions of a count, carried to the next report, so slow
        // tilts still move the pointer instead of rounding down to 0
        let (mut carry_x, mut carry_y) = (0.0f32, 0.0f32);
        let mut ticker = Ticker::every(REPORT_EVERY);

        loop {
            let (x, y) = read_tilt(&mut imu);
            carry_x += speed(x - zero_x);
            carry_y += speed(y - zero_y);

            // Send the whole counts, keep the fractions
            let dx = carry_x.clamp(-127.0, 127.0) as i8;
            let dy = carry_y.clamp(-127.0, 127.0) as i8;
            carry_x -= dx as f32;
            carry_y -= dy as f32;

            let report = MouseReport {
                buttons: if button.is_low() { MouseReport::BUTTON_LEFT } else { 0 },
                x: dx,
                y: dy,
                wheel: 0,
            };
            if let Err(e) = writer.write(&report.to_bytes()).await {
                warn!("Failed to send report: {}", e);
            }

            ticker.next().await;
        }
    };

    // `usb.run()` answers the computer's USB requests; it has to keep
    // running alongside the mouse loop, so join the two
    join(usb.run(), mouse).await;
}

/// Turn a tilt (in g, already relative to level) into pointer speed
fn speed(tilt: f32) -> f32 {
    let past_dead_zone = tilt.abs() - DEAD_ZONE_G;
    if past_dead_zone <= 0.0 {
        return 0.0;
    }
    let fraction = past_dead_zone / FULL_TILT_G;
    let magnitude = MAX_SPEED * fraction * fraction;
    if tilt < 0.0 { -magnitude } else { magnitude }
}

/// Read the tilt in g, with axes matching the screen (and the mouse): x
/// grows to the right, y grows downward. Same mapping as 13-imu-level:
/// the IMU's X and Y are swapped relative to the board's layout.
fn read_tilt(imu: &mut Imu<'_>) -> (f32, f32) {
    let mut raw = [0u8; 6];
    imu.blocking_write_read(IMU_ADDR, &[OUTX_L_XL], &mut raw)
        .expect("IMU read failed");
    let axis = |i: usize| i16::from_le_bytes([raw[i], raw[i + 1]]) as f32 * G_PER_COUNT;
    let (imu_x, imu_y) = (axis(0), axis(2));
    (imu_y, imu_x)
}

fn read_reg(imu: &mut Imu<'_>, reg: u8) -> u8 {
    let mut value = [0u8; 1];
    imu.blocking_write_read(IMU_ADDR, &[reg], &mut value)
        .expect("IMU did not respond at 0x6A on I2C2 (PB3/PB4)");
    value[0]
}

fn write_reg(imu: &mut Imu<'_>, reg: u8, value: u8) {
    imu.blocking_write(IMU_ADDR, &[reg, value])
        .expect("IMU did not respond at 0x6A on I2C2 (PB3/PB4)");
}
