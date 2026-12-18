# 23 · Gyro volume knob

Lay the board flat and twist it to turn the computer's volume up or down. The button controls playback. To the computer it's a USB media-key device, like the volume keys on a keyboard, so it needs no driver or app.

**Hardware:** XIAO + Seeed expansion board, USB-C to your computer.

| Part | Pin | Notes |
|------|-----|-------|
| IMU | I2C2: PB3 (SCL), PB4 (SDA) | Gyro Z for turning, accelerometer Z to check it's flat |
| OLED | I2C1: PB6 (SCL), PB7 (SDA), 0x3C | Async I2C + DMA, so frames don't delay the gyro |
| Buzzer | PA3, TIM2 CH4 | A faint click per volume step |
| Button | PA1 | Media keys |
| USB | PA12 (D+), PA11 (D-) | HID consumer control |

```bash
cargo run --release --bin volume-knob
```

Keep the board still for the first second while it measures the gyro's resting error.

| Do this | Sends |
|---------|-------|
| Twist clockwise 15° | Volume Up |
| Twist anticlockwise 15° | Volume Down |
| Click | Play/Pause |
| Double click | Next track |
| Hold | Mute |

Turns only count while the board lies flat and face-up, so picking it up doesn't change the volume. macOS has 16 volume steps, so a 240° twist covers the whole range.

## How it works

- `knob.rs` adds up the gyro's Z rotation rate into an angle, as in `16-gyro-dial`, and turns every `DETENT` (15°) of it into a key. Rotation slower than 3 °/s counts as still, so leftover gyro error can't creep the volume on its own. If clockwise turns the volume down, flip `DIRECTION`.
- `main.rs` sends each key as a press and then a release over a HID consumer-control interface, using `ConsumerReport` from `embassy-usb`.
- `ui.rs` draws a knob whose notches turn with the board, and shows the last key sent for a second.
- The gestures come from `xiao_board::button`.
