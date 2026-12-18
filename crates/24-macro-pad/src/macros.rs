//! The shortcuts on offer, in pages. Edit these to make it yours.
//!
//! The shortcuts are macOS defaults.

use embassy_usb::class::hid::ConsumerReport;

use crate::keys::{ALT, CTRL, GUI, KEY_SPACE, KEY_TAB, KEY_UP, SHIFT, letter};

#[derive(Clone, Copy)]
pub enum Macro {
    /// A shortcut: modifier bits and one key
    Keys(u8, u8),
    /// A media key (Consumer page usage)
    Media(u16),
    /// Type this text, one character at a time
    Text(&'static str),
}

pub struct Item {
    pub name: &'static str,
    pub action: Macro,
}

pub struct Page {
    pub name: &'static str,
    pub items: &'static [Item],
}

const fn item(name: &'static str, action: Macro) -> Item {
    Item { name, action }
}

use Macro::{Keys, Media, Text};

pub const PAGES: &[Page] = &[
    Page {
        name: "System",
        items: &[
            item("Spotlight", Keys(GUI, KEY_SPACE)),
            item("Screenshot", Keys(GUI | SHIFT, 0x20)), // Cmd+Shift+3
            item("Mission Control", Keys(CTRL, KEY_UP)),
            item("Switch app", Keys(GUI, KEY_TAB)),
            item("Emoji picker", Keys(CTRL | GUI, KEY_SPACE)),
            item("Force quit menu", Keys(GUI | ALT, 0x29)), // Cmd+Opt+Esc
            item("Lock screen", Keys(CTRL | GUI, letter(b'q'))),
        ],
    },
    Page {
        name: "Media",
        items: &[
            item("Play / pause", Media(ConsumerReport::PLAY_PAUSE)),
            item("Next track", Media(ConsumerReport::SCAN_NEXT_TRACK)),
            item("Previous track", Media(ConsumerReport::SCAN_PREV_TRACK)),
            item("Mute", Media(ConsumerReport::MUTE)),
            item("Volume up", Media(ConsumerReport::VOLUME_INCREMENT)),
            item("Volume down", Media(ConsumerReport::VOLUME_DECREMENT)),
        ],
    },
    Page {
        name: "Text",
        items: &[
            item("Hello", Text("Hello from a XIAO STM32C5!")),
            item("Thanks", Text("Thanks, sounds good!")),
            item("On my way", Text("On my way!")),
            item("LGTM", Text("LGTM, ship it!")),
        ],
    },
];
