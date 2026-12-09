#![no_std]
#![no_main]

use core::fmt::Write;

use defmt::info;
use embassy_executor::Spawner;
use embassy_futures::join::join;
use embassy_stm32::gpio::{Level, Output, OutputType, Speed};
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Blocking;
use embassy_stm32::peripherals::TIM2;
use embassy_stm32::rng::Rng;
use embassy_stm32::time::Hertz;
use embassy_stm32::timer::simple_pwm::{PwmPin, SimplePwm};
use embassy_stm32::usb::Driver;
use embassy_stm32::{bind_interrupts, peripherals, usb};
use embassy_time::{Instant, Timer};
use embassy_usb::Builder;
use embassy_usb::class::cdc_acm::device::{CdcAcmClass, Config as CdcAcmConfig, State};
use heapless::String;
use xiao_board::imu::{Imu, Rate};
use xiao_board::usb::{self as xiao_usb, Disconnected, LineReader, Serial, send};
use {defmt_rtt as _, panic_probe as _};

bind_interrupts!(struct Irqs {
    USB_DRD_FS => usb::InterruptHandler<peripherals::USB>;
});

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
    imu: Imu,
}

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    // 48 MHz for USB and the RNG from the internal oscillator / 3, kept
    // accurate by the CRS (same as the air mouse)
    let p = embassy_stm32::init(xiao_usb::config());
    xiao_usb::start_crs();

    // IMU on I2C2 (PB3/PB4)
    let mut imu_config = i2c::Config::default();
    imu_config.frequency = Hertz::khz(400);
    let mut imu = Imu::new(I2c::new_blocking(p.I2C2, p.PB3, p.PB4, imu_config));
    imu.enable_accelerometer(Rate::Hz104);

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

/// Read lines (the reader echoes them and handles backspace) and run each
/// one when Enter is pressed
async fn run_shell(serial: &mut Serial<'_>, board: &mut Board<'_>) -> Result<(), Disconnected> {
    send(serial, "\nXIAO STM32C5 shell. Type 'help'.\n> ").await?;

    let mut reader = LineReader::new();
    loop {
        let line = reader.read_line(serial).await?;
        if !line.is_empty() {
            run_command(serial, board, line).await?;
        }
        send(serial, "> ").await?;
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
        // `send` turns each \n into the \r\n terminals need
        (Some("help"), _) => send(serial, HELP).await?,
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
            writeln!(reply, "You rolled a {}", face).unwrap();
        }
        (Some("tilt"), _) => {
            let (x, y) = board.imu.tilt();
            writeln!(reply, "x {:+.2} g, y {:+.2} g", x, y).unwrap();
        }
        (Some("uptime"), _) => {
            let secs = Instant::now().as_secs();
            writeln!(reply, "Up {} min {} s", secs / 60, secs % 60).unwrap();
        }
        _ => {
            writeln!(reply, "Unknown command '{}'. Type 'help'.", line).unwrap();
        }
    }

    send(serial, &reply).await
}
