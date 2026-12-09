#![no_std]
#![no_main]

use core::fmt::Write;

use defmt::info;
use embassy_executor::Spawner;
use embassy_futures::join::join;
use embassy_stm32::gpio::{Level, Output, OutputType, Speed};
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Blocking;
use embassy_stm32::pac::crs::vals::Syncsrc;
use embassy_stm32::pac::{CRS, RCC};
use embassy_stm32::peripherals::{TIM2, USB};
use embassy_stm32::rng::Rng;
use embassy_stm32::time::Hertz;
use embassy_stm32::timer::simple_pwm::{PwmPin, SimplePwm};
use embassy_stm32::usb::Driver;
use embassy_stm32::{Config, bind_interrupts, peripherals, usb};
use embassy_time::{Instant, Timer};
use embassy_usb::Builder;
use embassy_usb::class::cdc_acm::device::{CdcAcmClass, Config as CdcAcmConfig, State};
use embassy_usb::driver::EndpointError;
use heapless::{String, Vec};
use {defmt_rtt as _, panic_probe as _};

bind_interrupts!(struct Irqs {
    USB_DRD_FS => usb::InterruptHandler<peripherals::USB>;
});

/// The serial port, as seen from this side
type Serial<'d> = CdcAcmClass<'d, Driver<'d, USB>>;

/// The LSM6DS3TR-C on the XIAO, as in 13-imu-level
const IMU_ADDR: u8 = 0x6A;
const WHO_AM_I: u8 = 0x0F;
const CTRL1_XL: u8 = 0x10;
const CTRL3_C: u8 = 0x12;
const OUTX_L_XL: u8 = 0x28;
const G_PER_COUNT: f32 = 0.061 / 1000.0;

const HELP: &str = "\
Commands:
  help              this list
  led on|off|toggle the green LED on the XIAO
  beep              a short beep
  roll              roll a die (hardware RNG)
  tilt              read the IMU's tilt
  uptime            time since reset
";

/// Everything the commands can control, gathered in one place so it can be
/// passed around as a single `&mut Board`
struct Board<'d> {
    led: Output<'d>,
    buzzer: SimplePwm<'d, TIM2>,
    rng: Rng<'d, Blocking>,
    imu: I2c<'d, Blocking, i2c::Master>,
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    // 48 MHz for USB and the RNG from the internal oscillator / 3, kept
    // accurate by the CRS (same as the USB keyboard and air mouse)
    let mut config = Config::default();
    config.rcc.mux.clk48sel = embassy_stm32::rcc::mux::Clksel::Hsidiv3;
    let p = embassy_stm32::init(config);

    RCC.apb1lenr().modify(|w| w.set_crsen(true));
    CRS.cfgr().modify(|w| w.set_syncsrc(Syncsrc::Usb));
    CRS.cr().modify(|w| {
        w.set_autotrimen(true);
        w.set_cen(true);
    });

    // IMU on I2C2 (PB3/PB4), with the AF9 fix from 13-imu-level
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

    // Buzzer on PA3 = TIM2 channel 4, as in 06-pwm-melody
    let mut buzzer = SimplePwm::new(
        p.TIM2,
        None,
        None,
        None,
        Some(PwmPin::new(p.PA3, OutputType::PushPull)),
        Hertz(2000),
        Default::default(),
    );
    buzzer.ch4().set_duty_cycle_fully_off();
    buzzer.ch4().enable();

    let mut board = Board {
        led: Output::new(p.PB12, Level::High, Speed::Low), // active low: off
        buzzer,
        rng: Rng::new_blocking(p.RNG),
        imu,
    };

    // USB device on the USB-C connector (PA12 = D+, PA11 = D-)
    let driver = Driver::new(p.USB, p.PA12, p.PA11, Irqs);
    let mut usb_config = embassy_usb::Config::new(0xc0de, 0xcafe);
    usb_config.manufacturer = Some("Embassy");
    usb_config.product = Some("XIAO STM32C5 shell");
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

    // CDC ACM is the standard USB "serial port" class: macOS, Linux and
    // Windows all show it as a serial port without any driver
    let mut serial = CdcAcmClass::new(&mut builder, &mut state, CdcAcmConfig::new());
    let mut usb = builder.build();

    let shell = async {
        loop {
            // Wait for a terminal program to open the port
            serial.wait_connection().await;
            info!("Terminal connected");
            let _ = run_shell(&mut serial, &mut board).await;
            info!("Terminal disconnected");
        }
    };

    join(usb.run(), shell).await;
}

/// Ends the shell when the USB connection goes away
struct Disconnected;

impl From<EndpointError> for Disconnected {
    fn from(_: EndpointError) -> Self {
        Disconnected
    }
}

/// Read characters, echo them, and run each line when Enter is pressed
async fn run_shell(serial: &mut Serial<'_>, board: &mut Board<'_>) -> Result<(), Disconnected> {
    send(serial, "\r\nXIAO STM32C5 shell. Type 'help'.\r\n> ").await?;

    let mut line: Vec<u8, 64> = Vec::new();
    let mut packet = [0u8; 64];

    loop {
        // USB delivers whatever arrived, up to 64 bytes. A terminal usually
        // sends one keypress at a time, but a paste can be many at once.
        let n = serial.read_packet(&mut packet).await?;

        for &byte in &packet[..n] {
            match byte {
                // Enter: terminals send \r, some \n, some both
                b'\r' | b'\n' => {
                    send(serial, "\r\n").await?;
                    if !line.is_empty() {
                        let text = core::str::from_utf8(&line).unwrap_or("");
                        run_command(serial, board, text).await?;
                        line.clear();
                    }
                    send(serial, "> ").await?;
                }
                // Backspace (terminals send 0x7F or 0x08): drop the last
                // character, and erase it on screen by going back, printing
                // a space over it, and going back again
                0x7F | 0x08 => {
                    if line.pop().is_some() {
                        send(serial, "\x08 \x08").await?;
                    }
                }
                // Printable characters: keep and echo them. Terminals don't
                // show what you type by themselves; the device echoes it.
                b' '..=b'~' => {
                    if line.push(byte).is_ok() {
                        serial.write_packet(&[byte]).await?;
                    }
                }
                _ => {} // ignore other control characters
            }
        }
    }
}

async fn run_command(
    serial: &mut Serial<'_>,
    board: &mut Board<'_>,
    line: &str,
) -> Result<(), Disconnected> {
    info!("Command: {}", line);
    let mut words = line.split_whitespace();
    let mut reply: String<128> = String::new();

    match (words.next(), words.next()) {
        (Some("help"), _) => {
            // The help text uses \n; terminals need \r\n
            for text_line in HELP.lines() {
                send(serial, text_line).await?;
                send(serial, "\r\n").await?;
            }
        }
        (Some("led"), Some("on")) => board.led.set_low(),
        (Some("led"), Some("off")) => board.led.set_high(),
        (Some("led"), Some("toggle")) => board.led.toggle(),
        (Some("beep"), _) => {
            board.buzzer.ch4().set_duty_cycle_percent(50);
            Timer::after_millis(150).await;
            board.buzzer.ch4().set_duty_cycle_fully_off();
        }
        (Some("roll"), _) => {
            let face = board.rng.blocking_next_u32() % 6 + 1;
            write!(reply, "You rolled a {}\r\n", face).unwrap();
        }
        (Some("tilt"), _) => {
            let (x, y) = read_tilt(&mut board.imu);
            write!(reply, "x {:+.2} g, y {:+.2} g\r\n", x, y).unwrap();
        }
        (Some("uptime"), _) => {
            let secs = Instant::now().as_secs();
            write!(reply, "Up {} min {} s\r\n", secs / 60, secs % 60).unwrap();
        }
        _ => {
            write!(reply, "Unknown command '{}'. Type 'help'.\r\n", line).unwrap();
        }
    }

    send(serial, &reply).await
}

/// Send a string in pieces. Each USB packet holds at most 64 bytes, and a
/// packet of exactly 64 tells the computer "more is coming", so stick to
/// 32-byte pieces to keep things simple.
async fn send(serial: &mut Serial<'_>, text: &str) -> Result<(), Disconnected> {
    for chunk in text.as_bytes().chunks(32) {
        serial.write_packet(chunk).await?;
    }
    Ok(())
}

/// Tilt in g with x to the right and y downward (same mapping as 13 and 14)
fn read_tilt(imu: &mut I2c<'_, Blocking, i2c::Master>) -> (f32, f32) {
    let mut raw = [0u8; 6];
    imu.blocking_write_read(IMU_ADDR, &[OUTX_L_XL], &mut raw)
        .expect("IMU read failed");
    let axis = |i: usize| i16::from_le_bytes([raw[i], raw[i + 1]]) as f32 * G_PER_COUNT;
    (axis(2), axis(0))
}

fn read_reg(imu: &mut I2c<'_, Blocking, i2c::Master>, reg: u8) -> u8 {
    let mut value = [0u8; 1];
    imu.blocking_write_read(IMU_ADDR, &[reg], &mut value)
        .expect("IMU did not respond at 0x6A on I2C2 (PB3/PB4)");
    value[0]
}

fn write_reg(imu: &mut I2c<'_, Blocking, i2c::Master>, reg: u8, value: u8) {
    imu.blocking_write(IMU_ADDR, &[reg, value])
        .expect("IMU did not respond at 0x6A on I2C2 (PB3/PB4)");
}
