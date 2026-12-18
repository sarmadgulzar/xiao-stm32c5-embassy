//! Keyboard key codes (HID usage page 0x07) and typing text with them.
//!
//! A keyboard doesn't send characters, it sends which keys are down. So
//! "A" is Shift + the A key, and which character a key makes depends on
//! the layout set on the computer. This assumes a US layout.

/// Modifier bits in a keyboard report
pub const CTRL: u8 = 1 << 0;
pub const SHIFT: u8 = 1 << 1;
pub const ALT: u8 = 1 << 2; // Option on a Mac
pub const GUI: u8 = 1 << 3; // Command on a Mac

pub const KEY_A: u8 = 0x04; // A..Z are 0x04..0x1D
pub const KEY_1: u8 = 0x1E; // 1..9 are 0x1E..0x26, then 0 is 0x27
pub const KEY_0: u8 = 0x27;
pub const KEY_ENTER: u8 = 0x28;
pub const KEY_TAB: u8 = 0x2B;
pub const KEY_SPACE: u8 = 0x2C;
pub const KEY_UP: u8 = 0x52;

/// Letters as key codes, for shortcuts like Cmd+Shift+A
pub const fn letter(c: u8) -> u8 {
    KEY_A + (c.to_ascii_lowercase() - b'a')
}

/// The (modifiers, key) that types one ASCII character on a US layout,
/// or `None` for characters there's no key for
pub fn for_char(c: u8) -> Option<(u8, u8)> {
    let plain = |key| Some((0, key));
    let shifted = |key| Some((SHIFT, key));
    match c {
        b'a'..=b'z' => plain(letter(c)),
        b'A'..=b'Z' => shifted(letter(c)),
        b'1'..=b'9' => plain(KEY_1 + (c - b'1')),
        b'0' => plain(KEY_0),
        b'\n' => plain(KEY_ENTER),
        b'\t' => plain(KEY_TAB),
        b' ' => plain(KEY_SPACE),
        // The other keys in order, with what Shift gives on each
        _ => {
            const KEYS: [(u8, u8, u8); 11] = [
                (b'-', b'_', 0x2D),
                (b'=', b'+', 0x2E),
                (b'[', b'{', 0x2F),
                (b']', b'}', 0x30),
                (b'\\', b'|', 0x31),
                (b';', b':', 0x33),
                (b'\'', b'"', 0x34),
                (b'`', b'~', 0x35),
                (b',', b'<', 0x36),
                (b'.', b'>', 0x37),
                (b'/', b'?', 0x38),
            ];
            // Shift + a number key gives these
            const NUMBER_SHIFTED: &[u8; 10] = b"!@#$%^&*()";
            if let Some(i) = NUMBER_SHIFTED.iter().position(|&s| s == c) {
                return shifted(KEY_1 + i as u8);
            }
            KEYS.iter().find_map(|&(normal, shift, key)| {
                if c == normal {
                    Some((0, key))
                } else if c == shift {
                    Some((SHIFT, key))
                } else {
                    None
                }
            })
        }
    }
}
