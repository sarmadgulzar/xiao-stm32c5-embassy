#![no_std]
#![no_main]

use defmt::info;
use embassy_executor::Spawner;
use embassy_stm32::exti::{self, ExtiInput};
use embassy_stm32::gpio::{OutputType, Pull};
use embassy_stm32::peripherals::TIM2;
use embassy_stm32::time::Hertz;
use embassy_stm32::timer::simple_pwm::{PwmPin, SimplePwm};
use embassy_stm32::{bind_interrupts, peripherals};
use embassy_time::Timer;
use {defmt_rtt as _, panic_probe as _};

bind_interrupts!(struct Irqs {
    EXTI1 => exti::InterruptHandler<peripherals::EXTI1>;
});

// Note frequencies in Hz, rounded. `REST` means silence.
const REST: u32 = 0;
const E4: u32 = 330;
const F4: u32 = 349;
const G4: u32 = 392;
const AB4: u32 = 415; // A♭4
const A4: u32 = 440;
const BB4: u32 = 466; // B♭4
const C5: u32 = 523;
const D5: u32 = 587;
const E5: u32 = 659;
const F5: u32 = 698;
const G5: u32 = 784;
const AB5: u32 = 831; // A♭5

/// Tempo in quarter notes per minute. The score says 120; a little slower
/// sounds more stately on the buzzer.
const BPM: u64 = 108;

// Note lengths in milliseconds, all worked out from the tempo
const Q: u64 = 60_000 / BPM; // quarter
const W: u64 = Q * 4; // whole
const DH: u64 = Q * 3; // dotted half
const E: u64 = Q / 2; // eighth
const DE: u64 = Q * 3 / 4; // dotted eighth
const S: u64 = Q / 4; // sixteenth
const T: u64 = Q / 6; // sixteenth-note triplet (three in the time of an eighth)

/// A note is (frequency in Hz, length in ms)
type Note = (u32, u64);

/// The national anthem of Pakistan. Music by Ahmed Ghulamali
/// Chagla (1949). Melody line transcribed from the voice and piano score
/// typeset by Johan Schoone on cantorion.org (CC BY-SA 3.0). One bar per row.
#[rustfmt::skip]
const ANTHEM: &[Note] = &[
    (F4, Q), (A4, DE), (BB4, S), (C5, Q), (D5, DE), (BB4, S),
    (C5, W),
    (F5, DE), (F5, S), (C5, DE), (C5, S), (D5, Q), (BB4, E), (A4, T), (BB4, T), (A4, T),
    (G4, W),
    (A4, E), (A4, E), (BB4, E), (G4, E), (A4, E), (C5, E), (D5, E), (E5, E),
    (F5, Q), (E5, E), (D5, E), (C5, E), (BB4, E), (A4, Q),
    (C5, DE), (C5, S), (BB4, DE), (A4, S), (BB4, Q), (A4, DE), (G4, S),
    (F4, DH), (REST, Q),
    (F4, Q), (G4, DE), (BB4, S), (AB4, Q), (G4, DE), (E4, S),
    (F4, DH), (F4, Q),
    (G4, DE), (G4, S), (AB4, DE), (BB4, S), (C5, DE), (C5, S), (D5, DE), (E5, S),
    (F5, W),
    (BB4, Q), (C5, Q), (E5, DE), (E5, S), (F5, Q),
    (G5, E), (AB5, E), (G5, E), (F5, E), (G5, E), (E5, E), (F5, Q),
    (C5, Q), (BB4, DE), (A4, S), (BB4, DE), (BB4, S), (A4, DE), (G4, S),
    (F4, W),
    (F4, DE), (F4, S), (A4, DE), (BB4, S), (C5, DE), (C5, S), (D5, DE), (BB4, S),
    (C5, W),
    (F5, DE), (F5, S), (C5, DE), (C5, S), (D5, DE), (D5, S), (BB4, DE), (A4, S),
    (G4, W),
    (A4, DE), (A4, S), (BB4, E), (G4, E), (A4, E), (C5, E), (D5, E), (E5, E),
    (F5, Q), (E5, E), (D5, E), (C5, E), (BB4, E), (A4, Q),
    (C5, DE), (C5, S), (BB4, DE), (A4, S), (BB4, Q), (A4, DE), (G4, S),
    (F4, W),
];

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // The buzzer on A3 = PA3 is wired to TIM2 channel 4, so the timer can
    // drive the pin directly. Instead of the code toggling the pin (like
    // 03-button-buzzer), the hardware makes the square wave on its own and
    // the CPU is free until the next note. (TIM5 is taken by Embassy's time
    // driver.)
    let pin = PwmPin::new(p.PA3, OutputType::PushPull);
    let mut pwm = SimplePwm::new(
        p.TIM2,
        None,
        None,
        None,
        Some(pin),
        Hertz(F4),
        Default::default(),
    );
    pwm.ch4().set_duty_cycle_fully_off();
    pwm.ch4().enable();

    // Button on D1 = PA1, pressed pulls it low
    let mut button = ExtiInput::new_async(p.PA1, p.EXTI1, Pull::Up, Irqs);

    info!("Press the button to play the anthem of Pakistan");

    loop {
        button.wait_for_falling_edge().await;
        info!("Playing the national anthem of Pakistan");
        play(&mut pwm, ANTHEM).await;
        info!("Done");
    }
}

/// Play each note as a square wave at the note's frequency
async fn play(pwm: &mut SimplePwm<'_, TIM2>, notes: &[Note]) {
    for &(freq, length_ms) in notes {
        if freq == REST {
            pwm.ch4().set_duty_cycle_fully_off();
            Timer::after_millis(length_ms).await;
            continue;
        }

        // The duty cycle is counted in timer ticks, and a new frequency
        // changes how many ticks make up one period, so set it again after
        // changing frequency. 50% gives the loudest square wave.
        pwm.set_frequency(Hertz(freq));
        pwm.ch4().set_duty_cycle_percent(50);
        Timer::after_millis(length_ms * 9 / 10).await;

        // A short silence between notes, so repeated notes sound separate
        pwm.ch4().set_duty_cycle_fully_off();
        Timer::after_millis(length_ms / 10).await;
    }
}
