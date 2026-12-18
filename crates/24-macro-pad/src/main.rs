//! A tilt-select macro pad: tilt the board to pick a shortcut from a menu
//! on the OLED, and click to send it to the computer. See README.md.
//!
//! To the computer it's one USB HID device that is both a keyboard (for
//! shortcuts and typing text) and a media-key controller. Both kinds of
//! report share one endpoint, told apart by a report ID in their first
//! byte.

#![no_std]
#![no_main]

mod keys;
mod macros;
mod tilt;
mod ui;

use core::sync::atomic::{AtomicBool, Ordering};

use defmt::{info, unwrap, warn};
use embassy_executor::Spawner;
use embassy_futures::join::join3;
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::{OutputType, Pull};
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Async;
use embassy_stm32::peripherals::{TIM2, USB};
use embassy_stm32::time::Hertz;
use embassy_stm32::timer::simple_pwm::{PwmPin, SimplePwm};
use embassy_stm32::usb::Driver;
use embassy_stm32::{bind_interrupts, dma, peripherals, usb};
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::channel::Channel;
use embassy_sync::signal::Signal;
use embassy_time::{Duration, Instant, Ticker, Timer};
use embassy_usb::Builder;
use embassy_usb::class::hid::composite::{
    COMPOSITE_DESCRIPTOR, IdConsumerReport, IdKeyboardReport,
};
use embassy_usb::class::hid::device::{Config as HidConfig, HidWriter, State};
use embassy_usb::class::hid::{ConsumerReport, HidBootProtocol, HidSubclass, KeyboardReport};
use embassy_usb::driver::EndpointError;
use xiao_board::button::{Gesture, next_gesture};
use xiao_board::imu::{Imu, Rate};
use xiao_board::oled;
use xiao_board::usb as xiao_usb;
use {defmt_rtt as _, panic_probe as _};

use crate::macros::{Macro, PAGES};
use crate::tilt::{Axis, Thresholds};
use crate::ui::{Menu, ROWS};

bind_interrupts!(struct Irqs {
    USB_DRD_FS => usb::InterruptHandler<peripherals::USB>;
    I2C1_EV => i2c::EventInterruptHandler<peripherals::I2C1>;
    I2C1_ERR => i2c::ErrorInterruptHandler<peripherals::I2C1>;
    LPDMA1_CH0 => dma::InterruptHandler<peripherals::LPDMA1_CH0>;
    LPDMA1_CH1 => dma::InterruptHandler<peripherals::LPDMA1_CH1>;
    EXTI1 => exti::InterruptHandler<peripherals::EXTI1>;
});

/// Macros waiting to be sent over USB
static MACROS: Channel<CriticalSectionRawMutex, Macro, 4> = Channel::new();

/// Button gestures, from the button task to the menu
static GESTURES: Channel<CriticalSectionRawMutex, Gesture, 4> = Channel::new();

/// The computer has set the device up and is listening
static CONNECTED: AtomicBool = AtomicBool::new(false);

/// Sounds on the buzzer
#[derive(Clone, Copy)]
enum Beep {
    /// Moved in the menu
    Tick,
    /// Sent a macro
    Fire,
}
static BEEP: Signal<CriticalSectionRawMutex, Beep> = Signal::new();

/// Tilting towards or away from you scrolls the list: about 15° to move,
/// back under about 8° to stop. Holding keeps scrolling, faster past
/// about 30°.
const SCROLL: Thresholds = Thresholds {
    push: 0.26,
    release: 0.14,
    fast: Some(0.5),
};

/// Tilting left or right changes page, one page per tilt: about 10° to
/// change, back under about 5° before the next
const PAGE: Thresholds = Thresholds {
    push: 0.17,
    release: 0.09,
    fast: None,
};

/// An axis only counts while its tilt is this many times the other's
const DOMINANCE: f32 = 1.5;

/// Clicks are ignored while a tilt is scrolling or changing page, and for
/// this long after: gripping the board to tilt it can press the button by
/// accident. A click is reported up to 0.3 s after the press (while it
/// waits to see if a double click follows), so this allows for that too.
const AFTER_TILT: Duration = Duration::from_millis(600);

/// How long the header says "Sent!"
const SHOW_SENT: Duration = Duration::from_millis(600);

#[embassy_executor::task]
async fn button_task(mut button: ExtiInput<'static, Async>) {
    loop {
        GESTURES.send(next_gesture(&mut button).await).await;
    }
}

/// Quiet blips: a low duty cycle drives the buzzer only briefly each cycle
#[embassy_executor::task]
async fn beep_task(mut pwm: SimplePwm<'static, TIM2>) {
    loop {
        let (freq, ms) = match BEEP.wait().await {
            Beep::Tick => (4000, 4),
            Beep::Fire => (2000, 40),
        };
        pwm.set_frequency(Hertz(freq));
        pwm.ch4().set_duty_cycle_percent(5);
        Timer::after_millis(ms).await;
        pwm.ch4().set_duty_cycle_fully_off();
    }
}

type Writer<'d> = HidWriter<'d, Driver<'d, USB>, 16>;

/// Press a combination, then let go of everything
async fn press_keys(writer: &mut Writer<'_>, modifiers: u8, key: u8) -> Result<(), EndpointError> {
    let press = KeyboardReport {
        modifiers,
        keycodes: [key, 0, 0, 0, 0, 0],
    };
    writer
        .write(&IdKeyboardReport::new(press).to_bytes())
        .await?;
    let release = KeyboardReport::default();
    writer
        .write(&IdKeyboardReport::new(release).to_bytes())
        .await
}

async fn send(writer: &mut Writer<'_>, action: Macro) -> Result<(), EndpointError> {
    match action {
        Macro::Keys(modifiers, key) => press_keys(writer, modifiers, key).await,
        Macro::Media(usage) => {
            let press = ConsumerReport::from_key(usage);
            writer
                .write(&IdConsumerReport::new(press).to_bytes())
                .await?;
            let release = ConsumerReport::release();
            writer
                .write(&IdConsumerReport::new(release).to_bytes())
                .await
        }
        Macro::Text(text) => {
            // Each character is a press and a release. Releasing between
            // characters is what lets a double letter ("ll") type twice.
            for c in text.bytes() {
                match keys::for_char(c) {
                    Some((modifiers, key)) => press_keys(writer, modifiers, key).await?,
                    None => warn!("No key for {=u8:#04x}", c),
                }
            }
            Ok(())
        }
    }
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    // USB needs the 48 MHz clock set up (see `xiao_board::usb`)
    let p = embassy_stm32::init(xiao_usb::config());
    xiao_usb::start_crs();

    // IMU on I2C2 (PB3/PB4)
    let mut config = i2c::Config::default();
    config.frequency = Hertz::khz(400);
    let mut imu = Imu::new(I2c::new_blocking(p.I2C2, p.PB3, p.PB4, config));
    imu.enable_accelerometer(Rate::Hz104);

    // OLED over async I2C with DMA, so a frame doesn't hold up USB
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
    spawner.spawn(unwrap!(button_task(button)));
    spawner.spawn(unwrap!(beep_task(pwm)));

    // USB full-speed device on the USB-C connector (PA12 = D+, PA11 = D-)
    let driver = Driver::new(p.USB, p.PA12, p.PA11, Irqs);
    let mut usb_config = embassy_usb::Config::new(0xc0de, 0xcafe);
    usb_config.manufacturer = Some("Embassy");
    usb_config.product = Some("XIAO STM32C5 macro pad");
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

    // Embassy's composite descriptor declares a keyboard, mouse, media keys
    // and gamepad, each with its own report ID. Only the keyboard and media
    // keys are used here. The longest report (keyboard: ID + 8 bytes) fits
    // in a 16-byte packet.
    let hid_config = HidConfig {
        report_descriptor: COMPOSITE_DESCRIPTOR,
        request_handler: None,
        poll_ms: 10,
        max_packet_size: 16,
        hid_subclass: HidSubclass::No,
        hid_boot_protocol: HidBootProtocol::None,
        interface_name: None,
    };
    let mut writer: Writer = HidWriter::new(&mut builder, &mut state, hid_config);
    let mut usb = builder.build();

    let sender = async {
        loop {
            writer.ready().await;
            if !CONNECTED.swap(true, Ordering::Relaxed) {
                info!("USB connected");
            }
            let action = MACROS.receive().await;
            if let Err(e) = send(&mut writer, action).await {
                warn!("USB write failed: {}", e);
                CONNECTED.store(false, Ordering::Relaxed);
            }
        }
    };

    let menu_loop = async {
        // "Level" is however the board is held at startup, or when the
        // button is held down
        Timer::after_millis(200).await;
        let mut zero = level(&mut imu).await;

        let mut menu = Menu {
            page: 0,
            item: 0,
            top: 0,
            sent: false,
            connected: false,
        };
        let mut sent_at: Option<Instant> = None;
        let mut last_tilted = Instant::MIN;
        let mut scroll = Axis::new(SCROLL);
        let mut pages = Axis::new(PAGE);
        let mut ticker = Ticker::every(Duration::from_millis(20));

        loop {
            let now = Instant::now();
            let (x, y) = imu.tilt();
            let (x, y) = (x - zero.0, y - zero.1);

            // A hand tilting the board forward also rolls it a little
            // sideways, and the other way round. So an axis only counts
            // while it's clearly the main direction of the tilt; the other
            // reads as level.
            let y_main = y.abs() > DOMINANCE * x.abs();
            let x_main = x.abs() > DOMINANCE * y.abs();

            // Tilt towards you (y > 0) moves down the list; tilt right goes
            // to the next page. Both wrap around.
            let dy = scroll.update(if y_main { y } else { 0.0 }, now);
            let dx = pages.update(if x_main { x } else { 0.0 }, now);
            if scroll.is_pushed() || pages.is_pushed() {
                last_tilted = now;
            }
            if dx != 0 || dy != 0 {
                info!("Step x {} y {} (tilt x {} g, y {} g)", dx, dy, x, y);
            }
            if dx != 0 {
                menu.page = wrap(menu.page, dx, PAGES.len());
                menu.item = 0;
                BEEP.signal(Beep::Tick);
            }
            if dy != 0 {
                menu.item = wrap(menu.item, dy, PAGES[menu.page].items.len());
                BEEP.signal(Beep::Tick);
            }

            while let Ok(gesture) = GESTURES.try_receive() {
                match gesture {
                    Gesture::Click | Gesture::DoubleClick => {
                        let item = &PAGES[menu.page].items[menu.item];
                        if now - last_tilted < AFTER_TILT {
                            info!("Ignored a click while tilted");
                        } else if CONNECTED.load(Ordering::Relaxed) {
                            info!("Sending {}", item.name);
                            MACROS.send(item.action).await;
                            BEEP.signal(Beep::Fire);
                            sent_at = Some(now);
                        }
                    }
                    Gesture::LongPress => {
                        zero = level(&mut imu).await;
                        menu.page = 0;
                        menu.item = 0;
                        BEEP.signal(Beep::Tick);
                    }
                }
            }

            // Scroll the window so the selection stays on screen
            if menu.item < menu.top {
                menu.top = menu.item;
            } else if menu.item >= menu.top + ROWS {
                menu.top = menu.item + 1 - ROWS;
            }
            menu.sent = sent_at.is_some_and(|at| now - at < SHOW_SENT);
            menu.connected = CONNECTED.load(Ordering::Relaxed);

            unwrap!(ui::draw(&mut display, &menu).ok());
            unwrap!(display.flush().await.ok());
            ticker.next().await;
        }
    };

    join3(usb.run(), sender, menu_loop).await;
}

/// The average tilt over a moment, taken as "level"
async fn level(imu: &mut Imu) -> (f32, f32) {
    let (mut zx, mut zy) = (0.0, 0.0);
    for _ in 0..16 {
        let (x, y) = imu.tilt();
        zx += x / 16.0;
        zy += y / 16.0;
        Timer::after_millis(10).await;
    }
    info!("Level: x {} g, y {} g", zx, zy);
    (zx, zy)
}

/// Step `i` by `delta` in a list of `len`, wrapping at both ends
fn wrap(i: usize, delta: i32, len: usize) -> usize {
    (i as i32 + delta).rem_euclid(len as i32) as usize
}
