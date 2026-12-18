//! A gyro volume knob: lay the board flat and twist it to turn the
//! computer's volume up or down. The button plays/pauses (click), skips
//! (double click) and mutes (hold). See README.md.
//!
//! To the computer it's a USB "consumer control" device: the kind of HID
//! device that sends media keys, like the volume keys on a keyboard. No
//! driver or app is needed.

#![no_std]
#![no_main]

mod knob;
mod ui;

use core::sync::atomic::{AtomicBool, Ordering};

use defmt::{info, unwrap, warn};
use embassy_executor::Spawner;
use embassy_futures::join::join3;
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::{OutputType, Pull};
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Async;
use embassy_stm32::peripherals::TIM2;
use embassy_stm32::time::Hertz;
use embassy_stm32::timer::simple_pwm::{PwmPin, SimplePwm};
use embassy_stm32::usb::Driver;
use embassy_stm32::{bind_interrupts, dma, peripherals, usb};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Ticker, Timer};
use embassy_usb::Builder;
use embassy_usb::class::hid::device::{Config as HidConfig, HidWriter, State};
use embassy_usb::class::hid::{ConsumerReport, HidBootProtocol, HidSubclass};
use xiao_board::button::{Gesture, next_gesture};
use xiao_board::imu::{Imu, Rate};
use xiao_board::oled;
use xiao_board::usb as xiao_usb;
use {defmt_rtt as _, panic_probe as _};

use crate::ui::Screen;

bind_interrupts!(struct Irqs {
    USB_DRD_FS => usb::InterruptHandler<peripherals::USB>;
    I2C1_EV => i2c::EventInterruptHandler<peripherals::I2C1>;
    I2C1_ERR => i2c::ErrorInterruptHandler<peripherals::I2C1>;
    LPDMA1_CH0 => dma::InterruptHandler<peripherals::LPDMA1_CH0>;
    LPDMA1_CH1 => dma::InterruptHandler<peripherals::LPDMA1_CH1>;
    EXTI1 => exti::InterruptHandler<peripherals::EXTI1>;
});

#[derive(Clone, Copy, defmt::Format)]
pub enum Action {
    VolumeUp,
    VolumeDown,
    Mute,
    PlayPause,
    NextTrack,
}

impl Action {
    /// The media key this sends (HID usage on the Consumer page)
    fn usage(self) -> u16 {
        match self {
            Action::VolumeUp => ConsumerReport::VOLUME_INCREMENT,
            Action::VolumeDown => ConsumerReport::VOLUME_DECREMENT,
            Action::Mute => ConsumerReport::MUTE,
            Action::PlayPause => ConsumerReport::PLAY_PAUSE,
            Action::NextTrack => ConsumerReport::SCAN_NEXT_TRACK,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Action::VolumeUp => "VOL +",
            Action::VolumeDown => "VOL -",
            Action::Mute => "MUTE",
            Action::PlayPause => ">||",
            Action::NextTrack => ">>|",
        }
    }
}

/// Media keys waiting to be sent, from the knob and the button
pub static ACTIONS: Channel<CriticalSectionRawMutex, Action, 16> = Channel::new();

/// The last key sent, for the screen to show
static SENT: Signal<CriticalSectionRawMutex, Action> = Signal::new();

/// The computer has set the device up and is listening
pub static CONNECTED: AtomicBool = AtomicBool::new(false);

/// Make a knob click on the buzzer
pub static CLICK: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// How long the screen shows the last key sent
const SHOW_LAST: Duration = Duration::from_millis(1000);

#[embassy_executor::task]
async fn button_task(mut button: ExtiInput<'static, Async>) {
    loop {
        let action = match next_gesture(&mut button).await {
            Gesture::Click => Action::PlayPause,
            Gesture::DoubleClick => Action::NextTrack,
            Gesture::LongPress => Action::Mute,
        };
        if CONNECTED.load(Ordering::Relaxed) {
            ACTIONS.send(action).await;
        }
    }
}

/// A very short, quiet blip per volume step, so it feels like a knob
/// with detents. Quiet because the duty cycle is low: the buzzer is only
/// driven for a small part of each cycle.
#[embassy_executor::task]
async fn click_task(mut pwm: SimplePwm<'static, TIM2>) {
    loop {
        CLICK.wait().await;
        pwm.ch4().set_duty_cycle_percent(5);
        Timer::after_millis(4).await;
        pwm.ch4().set_duty_cycle_fully_off();
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    // USB needs the 48 MHz clock set up (see `xiao_board::usb`)
    let p = embassy_stm32::init(xiao_usb::config());
    xiao_usb::start_crs();

    // IMU on I2C2 (PB3/PB4): the gyro for turning, the accelerometer to
    // tell whether the board is lying flat
    let mut config = i2c::Config::default();
    config.frequency = Hertz::khz(400);
    let mut imu = Imu::new(I2c::new_blocking(p.I2C2, p.PB3, p.PB4, config));
    imu.enable_gyroscope(Rate::Hz104);
    imu.enable_accelerometer(Rate::Hz104);

    // OLED over async I2C with DMA, so sending a frame doesn't hold up the
    // gyro's 100 readings a second (as in 16-gyro-dial)
    let mut config = i2c::Config::default();
    config.frequency = Hertz::khz(400);
    let oled_i2c = I2c::new(
        p.I2C1,
        p.PB6,
        p.PB7,
        p.LPDMA1_CH0,
        p.LPDMA1_CH1,
        Irqs,
        config,
    );
    let mut display = oled::new_async(oled_i2c).await;

    // Buzzer on A3 = PA3, TIM2 channel 4, for the knob clicks
    let pin = PwmPin::new(p.PA3, OutputType::PushPull);
    let mut pwm = SimplePwm::new(
        p.TIM2,
        None,
        None,
        None,
        Some(pin),
        Hertz(4000),
        Default::default(),
    );
    pwm.ch4().set_duty_cycle_fully_off();
    pwm.ch4().enable();

    let button = ExtiInput::new_async(p.PA1, p.EXTI1, Pull::Up, Irqs);

    spawner.spawn(unwrap!(knob::task(imu)));
    spawner.spawn(unwrap!(button_task(button)));
    spawner.spawn(unwrap!(click_task(pwm)));

    // USB full-speed device on the USB-C connector (PA12 = D+, PA11 = D-)
    let driver = Driver::new(p.USB, p.PA12, p.PA11, Irqs);
    let mut usb_config = embassy_usb::Config::new(0xc0de, 0xcafe);
    usb_config.manufacturer = Some("Embassy");
    usb_config.product = Some("XIAO STM32C5 volume knob");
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
        &mut [],
        &mut control_buf,
    );

    // Each report is a 2-byte media key code, or 0 for "no key pressed".
    // Unlike a mouse, there's no boot protocol for media keys.
    let hid_config = HidConfig {
        report_descriptor: ConsumerReport::DESCRIPTOR,
        request_handler: None,
        poll_ms: 10,
        max_packet_size: 2,
        hid_subclass: HidSubclass::No,
        hid_boot_protocol: HidBootProtocol::None,
        interface_name: None,
    };
    let mut writer = HidWriter::<_, 2>::new(&mut builder, &mut state, hid_config);
    let mut usb = builder.build();

    // Send queued keys: press, then release, the way a keyboard does. The
    // computer acts on the press; without the release it would think the
    // key is held down.
    let keys = async {
        loop {
            writer.ready().await;
            if !CONNECTED.swap(true, Ordering::Relaxed) {
                info!("USB connected");
            }
            let action = ACTIONS.receive().await;
            let press = ConsumerReport::from_key(action.usage()).to_bytes();
            let release = ConsumerReport::release().to_bytes();
            match writer.write(&press).await {
                Ok(()) => {
                    let _ = writer.write(&release).await;
                    info!("Sent {}", action);
                    SENT.signal(action);
                }
                Err(e) => {
                    warn!("USB write failed: {}", e);
                    CONNECTED.store(false, Ordering::Relaxed);
                }
            }
        }
    };

    let screen = async {
        let mut last: Option<(Action, Instant)> = None;
        let mut ticker = Ticker::every(Duration::from_millis(33));
        loop {
            if let Some(action) = SENT.try_take() {
                last = Some((action, Instant::now()));
            }
            let recent = last
                .filter(|&(_, at)| at.elapsed() < SHOW_LAST)
                .map(|(action, _)| action);

            let screen = if !CONNECTED.load(Ordering::Relaxed) {
                Screen::Unplugged
            } else if knob::CALIBRATING.load(Ordering::Relaxed) {
                Screen::Calibrating
            } else if !knob::FLAT.load(Ordering::Relaxed) {
                Screen::NotFlat
            } else {
                Screen::Knob {
                    angle: f32::from_bits(knob::ANGLE.load(Ordering::Relaxed)),
                    last: recent,
                }
            };
            unwrap!(ui::draw(&mut display, &screen).ok());
            unwrap!(display.flush().await.ok());
            ticker.next().await;
        }
    };

    join3(usb.run(), keys, screen).await;
}
