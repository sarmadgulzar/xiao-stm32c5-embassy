//! A desk companion: the OLED shows the time, the Mac's CPU, memory and
//! battery, and what's playing, sent over USB serial by a small helper
//! script on the Mac (`host/desk_companion.py`). Twisting the board turns
//! the volume and the button controls playback. See README.md.
//!
//! To the computer it's two USB devices in one: a serial port (CDC ACM)
//! for the helper's data, and a media-key device (HID consumer control)
//! for the controls, which work even without the helper.

#![no_std]
#![no_main]

mod knob;
mod link;
mod ui;

use core::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use defmt::{info, unwrap, warn};
use embassy_executor::Spawner;
use embassy_futures::join::join4;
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
use embassy_usb::class::cdc_acm::device::{CdcAcmClass, Config as CdcConfig, State as CdcState};
use embassy_usb::class::hid::device::{Config as HidConfig, HidWriter, State as HidState};
use embassy_usb::class::hid::{ConsumerReport, HidBootProtocol, HidSubclass};
use xiao_board::button::{Gesture, next_gesture};
use xiao_board::imu::{Imu, Rate};
use xiao_board::oled;
use xiao_board::usb as xiao_usb;
use {defmt_rtt as _, panic_probe as _};

use crate::link::STATUS;
use crate::ui::{Frame, Page};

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
    PlayPause,
    NextTrack,
}

impl Action {
    fn usage(self) -> u16 {
        match self {
            Action::VolumeUp => ConsumerReport::VOLUME_INCREMENT,
            Action::VolumeDown => ConsumerReport::VOLUME_DECREMENT,
            Action::PlayPause => ConsumerReport::PLAY_PAUSE,
            Action::NextTrack => ConsumerReport::SCAN_NEXT_TRACK,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Action::VolumeUp => "Volume +",
            Action::VolumeDown => "Volume -",
            Action::PlayPause => "Play/pause",
            Action::NextTrack => "Next track",
        }
    }
}

/// Media keys waiting to be sent
static ACTIONS: Channel<CriticalSectionRawMutex, Action, 16> = Channel::new();

/// The last media key sent, for the header
static SENT: Signal<CriticalSectionRawMutex, Action> = Signal::new();

/// The computer has set up the USB device
static CONFIGURED: AtomicBool = AtomicBool::new(false);

/// Which page is showing (an index into `Page::ALL`)
static PAGE: AtomicUsize = AtomicUsize::new(0);

/// A knob click on the buzzer
static CLICK: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// How long the header shows the last media key
const SHOW_SENT: Duration = Duration::from_millis(1000);

/// Queue a media key, if the computer is listening. Never waits: if a fast
/// twist fills the queue, the extra steps are dropped.
pub fn act(action: Action) {
    if CONFIGURED.load(Ordering::Relaxed) {
        let _ = ACTIONS.try_send(action);
        if matches!(action, Action::VolumeUp | Action::VolumeDown) {
            CLICK.signal(());
        }
    }
}

#[embassy_executor::task]
async fn button_task(mut button: ExtiInput<'static, Async>) {
    loop {
        match next_gesture(&mut button).await {
            Gesture::Click => act(Action::PlayPause),
            Gesture::LongPress => act(Action::NextTrack),
            Gesture::DoubleClick => {
                let next = (PAGE.load(Ordering::Relaxed) + 1) % Page::ALL.len();
                PAGE.store(next, Ordering::Relaxed);
            }
        }
    }
}

/// A very short, quiet blip per volume step (low duty cycle = quiet)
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

    // IMU on I2C2 (PB3/PB4): gyro to twist, accelerometer to check it's flat
    let mut config = i2c::Config::default();
    config.frequency = Hertz::khz(400);
    let mut imu = Imu::new(I2c::new_blocking(p.I2C2, p.PB3, p.PB4, config));
    imu.enable_gyroscope(Rate::Hz104);
    imu.enable_accelerometer(Rate::Hz104);

    // OLED over async I2C with DMA, so frames don't hold up USB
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

    // Buzzer on A3 = PA3, TIM2 channel 4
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

    // USB: the helper finds the board by this product name
    let driver = Driver::new(p.USB, p.PA12, p.PA11, Irqs);
    let mut usb_config = embassy_usb::Config::new(0xc0de, 0xcafe);
    usb_config.manufacturer = Some("Embassy");
    usb_config.product = Some("XIAO STM32C5 desk companion");
    usb_config.serial_number = Some("12345678");
    usb_config.max_power = 100;

    let mut config_descriptor = [0; 256];
    let mut bos_descriptor = [0; 256];
    let mut control_buf = [0; 64];
    let mut cdc_state = CdcState::new();
    let mut hid_state = HidState::new();
    let mut builder = Builder::new(
        driver,
        usb_config,
        &mut config_descriptor,
        &mut bos_descriptor,
        &mut [],
        &mut control_buf,
    );

    // Two classes on one device. embassy-usb groups each class's
    // interfaces (an "interface association"), so the computer loads the
    // right driver for each.
    let mut serial = CdcAcmClass::new(&mut builder, &mut cdc_state, CdcConfig::new());
    let hid_config = HidConfig {
        report_descriptor: ConsumerReport::DESCRIPTOR,
        request_handler: None,
        poll_ms: 10,
        max_packet_size: 2,
        hid_subclass: HidSubclass::No,
        hid_boot_protocol: HidBootProtocol::None,
        interface_name: None,
    };
    let mut keys = HidWriter::<_, 2>::new(&mut builder, &mut hid_state, hid_config);
    let mut usb = builder.build();

    // Read the helper's lines whenever it has the port open
    let reader = async {
        loop {
            serial.wait_connection().await;
            info!("Helper connected");
            let _ = link::run(&mut serial).await;
            info!("Helper disconnected");
        }
    };

    // Send media keys: press, then release
    let sender = async {
        loop {
            keys.ready().await;
            CONFIGURED.store(true, Ordering::Relaxed);
            let action = ACTIONS.receive().await;
            let press = ConsumerReport::from_key(action.usage()).to_bytes();
            match keys.write(&press).await {
                Ok(()) => {
                    let _ = keys.write(&ConsumerReport::release().to_bytes()).await;
                    info!("Sent {}", action);
                    SENT.signal(action);
                }
                Err(e) => {
                    warn!("USB write failed: {}", e);
                    CONFIGURED.store(false, Ordering::Relaxed);
                }
            }
        }
    };

    let screen = async {
        let start = Instant::now();
        let mut last_sent: Option<(Action, Instant)> = None;
        let mut ticker = Ticker::every(Duration::from_millis(40));
        loop {
            let now = Instant::now();
            if let Some(action) = SENT.try_take() {
                last_sent = Some((action, now));
            }
            let flash = last_sent
                .filter(|&(_, at)| now - at < SHOW_SENT)
                .map(|(action, _)| action.label());

            // Copy the status out, so the lock isn't held while drawing
            let status = STATUS.lock(|s| s.borrow().clone());
            let frame = Frame {
                page: Page::ALL[PAGE.load(Ordering::Relaxed)],
                online: status.online(now),
                status: &status,
                flash,
                millis: (now - start).as_millis(),
            };
            unwrap!(ui::draw(&mut display, &frame).ok());
            unwrap!(display.flush().await.ok());
            ticker.next().await;
        }
    };

    join4(usb.run(), reader, sender, screen).await;
}
