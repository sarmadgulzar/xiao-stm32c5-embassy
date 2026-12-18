//! The timer itself, with no hardware in it: flips, button gestures and
//! the passing of time go in; sounds to play and what to show come out.

use embassy_time::{Duration, Instant};
use xiao_board::button::Gesture;

use crate::chime::Chime;
use crate::face::Face;

/// Focus lengths to choose from with a click on the ready screen, in minutes
const FOCUS_CHOICES: [u64; 3] = [25, 50, 15];
const SHORT_BREAK: u64 = 5;
const LONG_BREAK: u64 = 15;

/// Every this many focus sessions, take the long break
pub const SESSIONS_PER_CYCLE: u32 = 4;

/// Minutes, or seconds with the `demo` feature so a whole cycle fits in a
/// short video
fn minutes(n: u64) -> Duration {
    if cfg!(feature = "demo") {
        Duration::from_secs(n)
    } else {
        Duration::from_secs(n * 60)
    }
}

#[derive(Clone, Copy, defmt::Format)]
enum Phase {
    /// Waiting for the board to be turned face-down
    Ready,
    /// Counting down while face-down
    Focus { ends: Instant },
    /// Turned face-up during focus: the clock is stopped
    Paused { left: Duration },
    /// Counting down whichever way up the board lies
    Break { ends: Instant, long: bool },
}

pub struct Pomodoro {
    phase: Phase,
    choice: usize,
    /// Focus sessions finished since power-on
    sessions: u32,
}

/// Everything the screen needs to draw one frame
pub struct View {
    pub label: &'static str,
    pub left: Duration,
    /// How much of the current countdown has gone, 0.0 to 1.0
    pub progress: Option<f32>,
    pub hint: Option<&'static str>,
    /// Dots to fill in this cycle, out of `SESSIONS_PER_CYCLE`
    pub dots: u32,
}

impl Pomodoro {
    pub const fn new() -> Self {
        Self {
            phase: Phase::Ready,
            choice: 0,
            sessions: 0,
        }
    }

    fn focus_length(&self) -> Duration {
        minutes(FOCUS_CHOICES[self.choice])
    }

    fn break_length(long: bool) -> Duration {
        minutes(if long { LONG_BREAK } else { SHORT_BREAK })
    }

    /// The board was turned over
    pub fn flipped(&mut self, face: Face, now: Instant) -> Option<Chime> {
        match (self.phase, face) {
            (Phase::Ready, Face::Down) => {
                self.phase = Phase::Focus {
                    ends: now + self.focus_length(),
                };
                Some(Chime::Start)
            }
            (Phase::Focus { ends }, Face::Up) => {
                self.phase = Phase::Paused {
                    left: ends.saturating_duration_since(now),
                };
                Some(Chime::Pause)
            }
            (Phase::Paused { left }, Face::Down) => {
                self.phase = Phase::Focus { ends: now + left };
                Some(Chime::Start)
            }
            // A break runs whichever way up the board is
            _ => None,
        }
    }

    pub fn gesture(&mut self, gesture: Gesture) -> Option<Chime> {
        match (self.phase, gesture) {
            (Phase::Ready, Gesture::Click) => {
                self.choice = (self.choice + 1) % FOCUS_CHOICES.len();
                Some(Chime::Tick)
            }
            (Phase::Ready, Gesture::LongPress) => {
                self.sessions = 0;
                Some(Chime::Tick)
            }
            (Phase::Paused { .. }, Gesture::LongPress) => {
                self.phase = Phase::Ready;
                Some(Chime::GiveUp)
            }
            (Phase::Break { .. }, Gesture::Click | Gesture::LongPress) => {
                self.phase = Phase::Ready;
                Some(Chime::Tick)
            }
            _ => None,
        }
    }

    /// Move the clock on; call this often
    pub fn tick(&mut self, now: Instant) -> Option<Chime> {
        match self.phase {
            Phase::Focus { ends } if now >= ends => {
                self.sessions += 1;
                let long = self.sessions.is_multiple_of(SESSIONS_PER_CYCLE);
                self.phase = Phase::Break {
                    ends: now + Self::break_length(long),
                    long,
                };
                Some(Chime::FocusDone)
            }
            Phase::Break { ends, .. } if now >= ends => {
                self.phase = Phase::Ready;
                Some(Chime::BreakDone)
            }
            _ => None,
        }
    }

    pub fn view(&self, now: Instant) -> View {
        let in_cycle = self.sessions % SESSIONS_PER_CYCLE;
        let progress = |ends: Instant, total: Duration| {
            let left = ends.saturating_duration_since(now);
            1.0 - left.as_millis() as f32 / total.as_millis() as f32
        };

        match self.phase {
            Phase::Ready => View {
                label: "READY",
                left: self.focus_length(),
                progress: None,
                hint: Some("flip over to focus"),
                dots: in_cycle,
            },
            Phase::Focus { ends } => View {
                label: "FOCUS",
                left: ends.saturating_duration_since(now),
                progress: Some(progress(ends, self.focus_length())),
                hint: None,
                dots: in_cycle,
            },
            Phase::Paused { left } => View {
                label: "PAUSED",
                left,
                progress: None,
                hint: Some("flip=resume hold=quit"),
                dots: in_cycle,
            },
            Phase::Break { ends, long } => View {
                label: if long { "LONG BREAK" } else { "BREAK" },
                left: ends.saturating_duration_since(now),
                progress: Some(progress(ends, Self::break_length(long))),
                hint: None,
                // Show the cycle full during the long break that ends it
                dots: if long { SESSIONS_PER_CYCLE } else { in_cycle },
            },
        }
    }

    pub fn sessions(&self) -> u32 {
        self.sessions
    }
}
