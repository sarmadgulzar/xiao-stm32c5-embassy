//! What the Mac helper (`host/desk_companion.py`) sends, and where it's kept.
//!
//! The helper writes one plain-text line per item over the USB serial
//! port, about once a second:
//!
//! ```text
//! time 14:03:22 Thu 18 Dec
//! cpu 23
//! mem 61
//! bat 87 charging          (or "bat 87 battery", or "bat none")
//! song playing|Artist|Title   (or "song paused|...", or "song none")
//! ```
//!
//! Text is ASCII: the OLED's fonts have nothing else, so the helper
//! replaces other characters before sending.

use core::cell::RefCell;

use defmt::{debug, warn};
use embassy_sync::blocking_mutex::Mutex;
use embassy_sync::blocking_mutex::raw::CriticalSectionRawMutex;
use embassy_time::{Duration, Instant};
use heapless::{String, Vec};
use xiao_board::usb::{Disconnected, Serial};

/// Without a line for this long, the helper counts as gone
const TIMEOUT: Duration = Duration::from_secs(4);

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Playing {
    Playing,
    Paused,
}

#[derive(Clone, Copy)]
pub enum Power {
    Charging,
    Battery,
}

#[derive(Clone)]
pub struct Song {
    pub state: Playing,
    pub artist: String<48>,
    pub title: String<64>,
}

/// The latest of everything the helper has sent
#[derive(Clone, Default)]
pub struct Status {
    last_heard: Option<Instant>,
    /// Hours, minutes, seconds
    pub time: Option<(u32, u32, u32)>,
    /// Like "Thu 18 Dec"
    pub date: String<16>,
    pub cpu: Option<u8>,
    pub mem: Option<u8>,
    pub battery: Option<(u8, Power)>,
    pub song: Option<Song>,
}

impl Status {
    pub const fn new() -> Self {
        Self {
            last_heard: None,
            time: None,
            date: String::new(),
            cpu: None,
            mem: None,
            battery: None,
            song: None,
        }
    }

    /// The helper has sent something recently
    pub fn online(&self, now: Instant) -> bool {
        self.last_heard.is_some_and(|at| now - at < TIMEOUT)
    }
}

/// Shared between the serial reader and the screen. A blocking mutex is
/// fine: each side only holds it for a moment to copy or update fields.
pub static STATUS: Mutex<CriticalSectionRawMutex, RefCell<Status>> =
    Mutex::new(RefCell::new(Status::new()));

/// Read lines until the port closes, updating [`STATUS`].
///
/// Unlike `xiao_board::usb::LineReader`, this doesn't echo: the other end
/// is a program, not a person at a terminal.
pub async fn run(serial: &mut Serial<'_>) -> Result<(), Disconnected> {
    let mut packet = [0u8; 64];
    let mut line: Vec<u8, 160> = Vec::new();
    let mut overflowed = false;

    loop {
        let n = serial.read_packet(&mut packet).await?;
        for &byte in &packet[..n] {
            match byte {
                b'\n' => {
                    if !overflowed && let Ok(text) = core::str::from_utf8(&line) {
                        handle(text.trim_end_matches('\r'));
                    }
                    line.clear();
                    overflowed = false;
                }
                _ => {
                    // Too long: drop the rest of this line, not the next
                    if line.push(byte).is_err() && !overflowed {
                        warn!("Line too long, skipping it");
                        overflowed = true;
                    }
                }
            }
        }
    }
}

fn handle(line: &str) {
    debug!("< {}", line);
    let (command, rest) = line.split_once(' ').unwrap_or((line, ""));
    STATUS.lock(|status| {
        let mut status = status.borrow_mut();
        status.last_heard = Some(Instant::now());
        match command {
            "time" => {
                let (clock, date) = rest.split_once(' ').unwrap_or((rest, ""));
                let mut parts = clock.split(':').map(|p| p.parse::<u32>().ok());
                if let (Some(Some(h)), Some(Some(m)), Some(Some(s))) =
                    (parts.next(), parts.next(), parts.next())
                {
                    status.time = Some((h, m, s));
                }
                status.date = truncated(date);
            }
            "cpu" => status.cpu = rest.parse().ok(),
            "mem" => status.mem = rest.parse().ok(),
            "bat" => {
                let (percent, power) = rest.split_once(' ').unwrap_or((rest, ""));
                status.battery = percent.parse().ok().map(|p| {
                    let power = if power == "charging" {
                        Power::Charging
                    } else {
                        Power::Battery
                    };
                    (p, power)
                });
            }
            "song" => {
                let mut fields = rest.splitn(3, '|');
                let state = match fields.next() {
                    Some("playing") => Some(Playing::Playing),
                    Some("paused") => Some(Playing::Paused),
                    _ => None,
                };
                status.song = state.map(|state| Song {
                    state,
                    artist: truncated(fields.next().unwrap_or("")),
                    title: truncated(fields.next().unwrap_or("")),
                });
            }
            _ => warn!("Unknown line: {}", line),
        }
    });
}

/// As much of `text` as fits
fn truncated<const N: usize>(text: &str) -> String<N> {
    let mut out = String::new();
    for c in text.chars() {
        if out.push(c).is_err() {
            break;
        }
    }
    out
}
