//! USB on the XIAO: the 48 MHz clock it needs, and a serial (CDC ACM)
//! line reader for shells

use embassy_stm32::pac::crs::vals::Syncsrc;
use embassy_stm32::pac::{CRS, RCC};
use embassy_stm32::peripherals::USB;
use embassy_stm32::usb::Driver;
use embassy_usb::class::cdc_acm::device::CdcAcmClass;
use embassy_usb::driver::EndpointError;
use heapless::Vec;

/// A chip config with the 48 MHz USB clock taken from the internal
/// oscillator / 3. Pass it to `embassy_stm32::init`, then call
/// [`start_crs`].
pub fn config() -> embassy_stm32::Config {
    let mut config = embassy_stm32::Config::default();
    config.rcc.mux.clk48sel = embassy_stm32::rcc::mux::Clksel::Hsidiv3;
    config
}

/// Keep the 48 MHz clock accurate enough for USB.
///
/// The clocks here run from the chip's internal oscillator, which alone is
/// only accurate to about 1%, against the 0.25% USB needs. (Seeed's wiki
/// says the board also has an external crystal, but these examples don't
/// set it up yet.) The CRS (clock
/// recovery system) fixes that: it measures the oscillator against the
/// 1 ms start-of-frame packets the computer sends, and trims it to match.
/// Embassy leaves the CRS out on this chip, so set its registers directly.
pub fn start_crs() {
    RCC.apb1lenr().modify(|w| w.set_crsen(true));
    CRS.cfgr().modify(|w| w.set_syncsrc(Syncsrc::Usb));
    CRS.cr().modify(|w| {
        w.set_autotrimen(true);
        w.set_cen(true);
    });
}

/// The serial port, as seen from this side
pub type Serial<'d> = CdcAcmClass<'d, Driver<'d, USB>>;

/// The terminal went away (unplugged, or the port was closed)
pub struct Disconnected;

impl From<EndpointError> for Disconnected {
    fn from(_: EndpointError) -> Self {
        Disconnected
    }
}

/// Send a string in pieces. Each USB packet holds at most 64 bytes, and a
/// packet of exactly 64 tells the computer "more is coming", so stick to
/// 32-byte pieces to keep things simple. `\n` is sent as `\r\n`, which
/// terminals need to start a new line at the left edge.
pub async fn send(serial: &mut Serial<'_>, text: &str) -> Result<(), Disconnected> {
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        for chunk in line.as_bytes().chunks(32) {
            serial.write_packet(chunk).await?;
        }
        if lines.peek().is_some() {
            serial.write_packet(b"\r\n").await?;
        }
    }
    Ok(())
}

/// Reads typed lines from a terminal, echoing as it goes (terminals don't
/// show what you type by themselves; the device echoes it)
pub struct LineReader {
    line: Vec<u8, 64>,
    /// USB delivers whatever arrived, up to 64 bytes. A terminal usually
    /// sends one keypress at a time, but a paste can be several lines at
    /// once, so keep what's left over for the next call.
    packet: [u8; 64],
    len: usize,
    pos: usize,
}

impl LineReader {
    pub const fn new() -> Self {
        Self {
            line: Vec::new(),
            packet: [0; 64],
            len: 0,
            pos: 0,
        }
    }

    /// Wait for Enter, and return the line typed (possibly empty)
    pub async fn read_line(&mut self, serial: &mut Serial<'_>) -> Result<&str, Disconnected> {
        self.line.clear();
        loop {
            if self.pos == self.len {
                self.len = serial.read_packet(&mut self.packet).await?;
                self.pos = 0;
            }
            let byte = self.packet[self.pos];
            self.pos += 1;

            match byte {
                // Enter: terminals send \r, some \n, some both
                b'\r' | b'\n' => {
                    serial.write_packet(b"\r\n").await?;
                    return Ok(core::str::from_utf8(&self.line).unwrap_or(""));
                }
                // Backspace (terminals send 0x7F or 0x08): drop the last
                // character, and erase it on screen by going back, printing
                // a space over it, and going back again
                0x7F | 0x08 => {
                    if self.line.pop().is_some() {
                        serial.write_packet(b"\x08 \x08").await?;
                    }
                }
                // Printable characters: keep and echo them (unless the
                // line is full)
                b' '..=b'~' if self.line.push(byte).is_ok() => {
                    serial.write_packet(&[byte]).await?;
                }
                _ => {} // ignore other control characters
            }
        }
    }
}

impl Default for LineReader {
    fn default() -> Self {
        Self::new()
    }
}
