#![no_std]
#![no_main]

use core::fmt::Write;

use defmt::info;
use embassy_executor::Spawner;
use embassy_stm32::Config;
use embassy_stm32::gpio::{Input, OutputType, Pull};
use embassy_stm32::i2c::{self, I2c};
use embassy_stm32::mode::Blocking;
use embassy_stm32::rcc::mux::Clksel;
use embassy_stm32::rng::Rng;
use embassy_stm32::time::Hertz;
use embassy_stm32::timer::simple_pwm::{PwmPin, SimplePwm};
use embassy_time::{Duration, Instant, Ticker, Timer};
use embedded_graphics::mono_font::MonoTextStyle;
use embedded_graphics::mono_font::ascii::{FONT_6X10, FONT_10X20};
use embedded_graphics::pixelcolor::BinaryColor;
use embedded_graphics::prelude::*;
use embedded_graphics::primitives::{Circle, PrimitiveStyle, Rectangle};
use embedded_graphics::text::{Alignment, Baseline, Text, TextStyleBuilder};
use heapless::String;
use xiao_board::imu::{Imu, Rate};
use xiao_board::oled;
use {defmt_rtt as _, panic_probe as _};

/// The playing field: everything below the 10-pixel score bar
const FIELD_TOP: f32 = 11.0;
const FIELD_BOTTOM: f32 = 63.0;
const FIELD_LEFT: f32 = 0.0;
const FIELD_RIGHT: f32 = 127.0;

const MARBLE_RADIUS: f32 = 4.0;
const DOT_RADIUS: f32 = 2.0;

/// Physics, all per frame (30 frames a second):
/// - how much a 1 g tilt speeds the marble up, in pixels/frame per frame
const PUSH: f32 = 1.2;
/// - fraction of speed kept each frame; the rest is lost to friction
const FRICTION: f32 = 0.96;
/// - fraction of speed kept when bouncing off a wall
const BOUNCE: f32 = 0.5;

const ROUND: Duration = Duration::from_secs(30);
const FRAME: Duration = Duration::from_millis(33);

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    // 48 MHz for the RNG (see 12-dice)
    let mut config = Config::default();
    config.rcc.mux.clk48sel = Clksel::Hsidiv3;
    let p = embassy_stm32::init(config);

    let mut rng = Rng::new_blocking(p.RNG);

    // OLED on I2C1 (PB6/PB7), as in 08-oled
    let mut oled_config = i2c::Config::default();
    oled_config.frequency = Hertz::khz(400);
    let oled_i2c = I2c::new_blocking(p.I2C1, p.PB6, p.PB7, oled_config);
    let mut display = oled::new(oled_i2c);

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
        Hertz(1500),
        Default::default(),
    );
    buzzer.ch4().set_duty_cycle_fully_off();
    buzzer.ch4().enable();

    let button = Input::new(p.PA1, Pull::Up);

    let small = MonoTextStyle::new(&FONT_6X10, BinaryColor::On);
    let big = MonoTextStyle::new(&FONT_10X20, BinaryColor::On);
    let centered = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Top)
        .build();
    let filled = PrimitiveStyle::with_fill(BinaryColor::On);
    let outline = PrimitiveStyle::with_stroke(BinaryColor::On, 1);

    // Calibrate "level" while the board sits still, as in 14-air-mouse
    Timer::after_millis(200).await;
    let (mut zero_x, mut zero_y) = (0.0, 0.0);
    for _ in 0..32 {
        let (x, y) = imu.tilt();
        zero_x += x / 32.0;
        zero_y += y / 32.0;
        Timer::after_millis(10).await;
    }

    let mut best = 0u32;

    loop {
        // ---- One round ----
        let (mut x, mut y) = (64.0f32, 37.0f32); // marble position
        let (mut vx, mut vy) = (0.0f32, 0.0f32); // marble velocity
        let mut dot = random_spot(&mut rng);
        let mut score = 0u32;
        let mut chirp_frames = 0u32;
        let end = Instant::now() + ROUND;
        let mut ticker = Ticker::every(FRAME);
        info!("Go!");

        while Instant::now() < end {
            // Tilt speeds the marble up in that direction...
            let (tx, ty) = imu.tilt();
            vx += (tx - zero_x) * PUSH;
            vy += (ty - zero_y) * PUSH;
            // ...friction slows it down a little every frame...
            vx *= FRICTION;
            vy *= FRICTION;
            // ...and its velocity moves it
            x += vx;
            y += vy;

            // Bounce off the walls: put it back inside and reverse its speed
            // (losing some, like a real bounce)
            if x < FIELD_LEFT + MARBLE_RADIUS {
                x = FIELD_LEFT + MARBLE_RADIUS;
                vx = -vx * BOUNCE;
            }
            if x > FIELD_RIGHT - MARBLE_RADIUS {
                x = FIELD_RIGHT - MARBLE_RADIUS;
                vx = -vx * BOUNCE;
            }
            if y < FIELD_TOP + MARBLE_RADIUS {
                y = FIELD_TOP + MARBLE_RADIUS;
                vy = -vy * BOUNCE;
            }
            if y > FIELD_BOTTOM - MARBLE_RADIUS {
                y = FIELD_BOTTOM - MARBLE_RADIUS;
                vy = -vy * BOUNCE;
            }

            // Caught the dot? They touch when the distance between centers
            // is less than the two radii added together.
            let (dx, dy) = (x - dot.0, y - dot.1);
            if libm::sqrtf(dx * dx + dy * dy) < MARBLE_RADIUS + DOT_RADIUS {
                score += 1;
                dot = random_spot(&mut rng);
                // Start a short chirp; it's turned off a few frames later
                // instead of waiting here, so the game keeps running
                buzzer.ch4().set_duty_cycle_percent(50);
                chirp_frames = 3;
            }
            if chirp_frames > 0 {
                chirp_frames -= 1;
                if chirp_frames == 0 {
                    buzzer.ch4().set_duty_cycle_fully_off();
                }
            }

            // Draw: score bar, field border, dot, marble
            let secs_left = (end - Instant::now()).as_secs() + 1;
            let mut status: String<24> = String::new();
            write!(status, "Score {}   Time {}", score, secs_left).unwrap();

            display.clear(BinaryColor::Off).unwrap();
            Text::with_baseline(&status, Point::new(0, 0), small, Baseline::Top)
                .draw(&mut display)
                .unwrap();
            Rectangle::with_corners(
                Point::new(FIELD_LEFT as i32, FIELD_TOP as i32 - 1),
                Point::new(FIELD_RIGHT as i32, FIELD_BOTTOM as i32),
            )
            .into_styled(outline)
            .draw(&mut display)
            .unwrap();
            Circle::with_center(
                Point::new(dot.0 as i32, dot.1 as i32),
                (DOT_RADIUS * 2.0) as u32 + 1,
            )
            .into_styled(filled)
            .draw(&mut display)
            .unwrap();
            Circle::with_center(
                Point::new(x as i32, y as i32),
                (MARBLE_RADIUS * 2.0) as u32 + 1,
            )
            .into_styled(filled)
            .draw(&mut display)
            .unwrap();
            display.flush().unwrap();

            ticker.next().await;
        }

        // ---- Round over ----
        buzzer.ch4().set_duty_cycle_fully_off();
        best = best.max(score);
        info!("Round over: {} dots (best {})", score, best);

        let mut result: String<16> = String::new();
        write!(result, "{} dots", score).unwrap();
        let mut best_text: String<16> = String::new();
        write!(best_text, "Best: {}", best).unwrap();

        display.clear(BinaryColor::Off).unwrap();
        Text::with_text_style("Time's up!", Point::new(64, 2), small, centered)
            .draw(&mut display)
            .unwrap();
        Text::with_text_style(&result, Point::new(64, 16), big, centered)
            .draw(&mut display)
            .unwrap();
        Text::with_text_style(&best_text, Point::new(64, 40), small, centered)
            .draw(&mut display)
            .unwrap();
        Text::with_text_style("Button: play again", Point::new(64, 52), small, centered)
            .draw(&mut display)
            .unwrap();
        display.flush().unwrap();

        // Wait for a fresh press (let go first, in case it's still held)
        while button.is_low() {
            Timer::after_millis(10).await;
        }
        while button.is_high() {
            Timer::after_millis(10).await;
        }
        Timer::after_millis(200).await;
    }
}

/// A random spot inside the field, away from the walls
fn random_spot(rng: &mut Rng<'_, Blocking>) -> (f32, f32) {
    let margin = 6.0;
    let w = FIELD_RIGHT - FIELD_LEFT - 2.0 * margin;
    let h = FIELD_BOTTOM - FIELD_TOP - 2.0 * margin;
    // Turn a random 32-bit number into a fraction between 0 and 1
    let fx = rng.blocking_next_u32() as f32 / u32::MAX as f32;
    let fy = rng.blocking_next_u32() as f32 / u32::MAX as f32;
    (FIELD_LEFT + margin + fx * w, FIELD_TOP + margin + fy * h)
}
