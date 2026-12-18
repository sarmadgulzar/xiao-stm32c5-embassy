//! Short tunes on the buzzer (A3 = PA3, TIM2 channel 4), played by their
//! own task so the timer never waits for a tune to end.

use embassy_stm32::peripherals::TIM2;
use embassy_stm32::time::Hertz;
use embassy_stm32::timer::simple_pwm::SimplePwm;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_sync::signal::Signal;
use embassy_time::Timer;

#[derive(Clone, Copy, defmt::Format)]
pub enum Chime {
    /// A button press did something
    Tick,
    /// Focus started or resumed: you can't see the screen, so hear it
    Start,
    Pause,
    GiveUp,
    FocusDone,
    BreakDone,
}

/// The chime to play next. A new one cuts off the one playing.
pub static CHIME: Signal<CriticalSectionRawMutex, Chime> = Signal::new();

const REST: u32 = 0;
const G4: u32 = 392;
const C5: u32 = 523;
const E5: u32 = 659;
const G5: u32 = 784;
const C6: u32 = 1047;

/// (frequency in Hz, length in ms)
type Note = (u32, u64);

impl Chime {
    fn notes(self) -> &'static [Note] {
        match self {
            Chime::Tick => &[(C6, 25)],
            Chime::Start => &[(C5, 80), (G5, 120)],
            Chime::Pause => &[(G5, 80), (C5, 120)],
            Chime::GiveUp => &[(E5, 120), (C5, 120), (G4, 300)],
            // Loud and repeated: you may have walked away
            #[rustfmt::skip]
            Chime::FocusDone => &[
                (C5, 120), (E5, 120), (G5, 120), (C6, 360), (REST, 400),
                (C5, 120), (E5, 120), (G5, 120), (C6, 360), (REST, 400),
                (C5, 120), (E5, 120), (G5, 120), (C6, 600),
            ],
            Chime::BreakDone => &[(G5, 150), (REST, 60), (G5, 150), (C6, 400)],
        }
    }
}

#[embassy_executor::task]
pub async fn task(mut pwm: SimplePwm<'static, TIM2>) {
    loop {
        let mut chime = CHIME.wait().await;
        'play: loop {
            for &(freq, length_ms) in chime.notes() {
                if freq != REST {
                    // A new frequency changes the period, so set the duty
                    // cycle again after it (see 06-pwm-melody)
                    pwm.set_frequency(Hertz(freq));
                    pwm.ch4().set_duty_cycle_percent(50);
                }
                Timer::after_millis(length_ms).await;
                pwm.ch4().set_duty_cycle_fully_off();

                if let Some(next) = CHIME.try_take() {
                    chime = next;
                    continue 'play;
                }
            }
            break;
        }
    }
}
