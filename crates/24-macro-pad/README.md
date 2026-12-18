# 24 · Tilt-select macro pad

A menu of shortcuts on the OLED: tilt the board to pick one and click to send it to the computer. To the computer it's a USB keyboard and media-key device, so it needs no driver or app.

**Hardware:** XIAO + Seeed expansion board, USB-C to your computer.

| Part | Pin | Notes |
|------|-----|-------|
| IMU | I2C2: PB3 (SCL), PB4 (SDA) | Accelerometer tilt |
| OLED | I2C1: PB6 (SCL), PB7 (SDA), 0x3C | Async I2C + DMA |
| Buzzer | PA3, TIM2 CH4 | Quiet ticks and a send beep |
| Button | PA1 | Send / re-level |
| USB | PA12 (D+), PA11 (D-) | HID keyboard + consumer control |

```bash
cargo run --release --bin macro-pad
```

Hold the board the way you'll use it for the first moment after it starts, because that angle becomes "level".

| Do this | Result |
|---------|--------|
| Tilt towards / away from you (about 15°) | Scroll down / up. Hold to keep scrolling, faster past about 30° |
| Tilt right / left (about 10°) | Next / previous page |
| Click | Send the selected item |
| Hold | Make the current angle "level", back to the first item |

| Page | Items |
|------|-------|
| System | Spotlight, Screenshot, Mission Control, Switch app, Emoji picker, Force quit menu, Lock screen |
| Media | Play/pause, Next, Previous, Mute, Volume up/down |
| Text | Types a short phrase |

The first time it's plugged in, macOS may open Keyboard Setup Assistant; just close it. Typing text assumes a US keyboard layout.

## Make it yours

The pages live in `src/macros.rs`. Each item is a name and one of:

- `Keys(modifiers, key)`: a shortcut, e.g. `Keys(GUI | SHIFT, letter(b'a'))` for Cmd+Shift+A
- `Media(usage)`: a media key from `ConsumerReport`
- `Text("...")`: typed one character at a time

The tilt thresholds are `SCROLL` and `PAGE` at the top of `src/main.rs`.

## How it works

- `tilt.rs` turns a tilt into joystick steps. A step happens when the tilt passes `push`, and the tilt has to drop back under the lower `release` before the next one, so a tilt held at the threshold doesn't flicker. Holding a scroll tilt repeats.
- An axis only counts while its tilt is 1.5× the other's. A hand tilting the board forward also rolls it a little sideways, and without this the roll changed pages.
- Clicks are ignored while a tilt is scrolling or changing page, and for 0.6 s after. Gripping the board to tilt it can press the edge-mounted button by accident.
- Embassy's `COMPOSITE_DESCRIPTOR` puts keyboard and media-key reports on one endpoint, told apart by a report ID in the first byte.
- `keys.rs` maps ASCII to key codes. A keyboard sends keys, not characters, so "A" is Shift + the A key.
