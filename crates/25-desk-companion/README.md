# 25 · Desk companion

A small screen for your desk that shows the time, your Mac's CPU, memory and battery, and what's playing. A helper script on the Mac sends the data over USB serial. Twisting the board turns the volume and the button controls playback; those work as media keys even without the helper.

**Hardware:** XIAO + Seeed expansion board, USB-C to your Mac.

| Part | Pin | Notes |
|------|-----|-------|
| OLED | I2C1: PB6 (SCL), PB7 (SDA), 0x3C | Async I2C + DMA |
| IMU | I2C2: PB3 (SCL), PB4 (SDA) | Gyro twist for volume, accelerometer to check it's flat |
| Buzzer | PA3, TIM2 CH4 | A faint click per volume step |
| Button | PA1 | Playback and pages |
| USB | PA12 (D+), PA11 (D-) | Serial (CDC ACM) + media keys (HID) |

```bash
cargo run --release --bin desk-companion   # flash the board
uv run host/desk_companion.py              # on the Mac, from the repo root
```

The helper needs [uv](https://docs.astral.sh/uv/) and nothing else: its dependencies (`pyserial`, `psutil`) are listed inside the script, and uv fetches them into its cache on the first run. It finds the board by its USB product name and reconnects if the board is unplugged or reset.

The first time it reads Music or Spotify, macOS asks whether your terminal may control the app. Allow it, or the Now playing page stays empty.

| Do this | Result |
|---------|--------|
| Twist clockwise / anticlockwise 15° (lying flat) | Volume up / down |
| Click | Play/pause |
| Double click | Next page: Clock → System → Now playing |
| Hold | Next track |

Keep the board still for the first second while it measures the gyro's resting error.

## The protocol

The helper sends plain-text lines about once a second, so you can also test the board from any serial terminal:

```text
time 14:03:22 Thu 18 Dec
cpu 23
mem 61
bat 87 charging              (or "bat 87 battery", or "bat none")
song playing|Artist|Title    (or "song paused|...", or "song none")
```

Text is ASCII only, because the OLED's fonts have nothing else, and the helper turns "Beyoncé" into "Beyonce". If no line arrives for 4 seconds, the board shows "Waiting for Mac".

## How it works

- `link.rs` reads lines from the serial port without echoing them (the other end is a program), parses them, and keeps the latest values in a `Mutex<RefCell<Status>>`.
- `ui.rs` draws the pages. Long titles scroll sideways, and the clock uses the shared `xiao_board::seg7` digits.
- `knob.rs` is the volume twist from `23-volume-knob`.
- `main.rs` puts a serial port and a HID media-key interface on one USB device. embassy-usb groups each class's interfaces, so macOS loads the right driver for each.
- `host/desk_companion.py` reads Music and Spotify through AppleScript, but only if the app is already running, so it never launches them. It does that on its own thread, so a slow AppleScript or a pending permission dialog can't stall the clock.
