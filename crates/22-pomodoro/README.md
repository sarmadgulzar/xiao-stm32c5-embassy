# 22 · Flip-to-focus Pomodoro timer

A focus timer you control by turning it over. Lay the board face-down to start a 25-minute focus session; the screen switches off so it can't distract you. Pick it up and it pauses. When the time is up it chimes and counts down a break.

**Hardware:** XIAO + Seeed expansion board. Nothing to wire.

| Part | Pin | Notes |
|------|-----|-------|
| OLED | I2C1: PB6 (SCL), PB7 (SDA), 0x3C | Off while face-down |
| IMU | I2C2: PB3 (SCL), PB4 (SDA) | Accelerometer Z axis tells face-up from face-down |
| Buzzer | PA3, TIM2 CH4 | Chimes play from their own task |
| Button | PA1 | Click / long press |

```bash
cargo run --release --bin pomodoro
cargo run --release --bin pomodoro --features demo   # seconds instead of minutes, for filming
```

## How to use it

| State | Do this | Result |
|-------|---------|--------|
| Ready | Turn face-down | Focus starts (rising beep) |
| Ready | Click | Focus length: 25 → 50 → 15 min |
| Ready | Hold | Reset the session count |
| Focus | Turn face-up | Pause (falling beep) |
| Paused | Turn face-down | Resume |
| Paused | Hold | Give up, back to Ready |
| Focus ends | — | Chime, then a 5 min break (15 min after every 4th session) |
| Break | Click | Skip the break |
| Break ends | — | Chime, back to Ready |

The dots in the top right count sessions in the current cycle of four.

## How it works

- `face.rs` turns accelerometer readings into face-up/face-down. A new side has to hold for 0.6 s, and tilted positions (on its edge, in your hand) keep the old side, so bumps and peeks don't count.
- `pomodoro.rs` is the state machine, with no hardware in it. Flips, gestures and time go in; chimes and a `View` come out. Times are stored as end `Instant`s, so the countdown doesn't drift however late a frame runs.
- `ui.rs` draws the big digits as seven-segment rectangles, because `embedded-graphics`' largest built-in font is 10x20.
- `chime.rs` plays tunes from its own task. A new chime cuts off the old one.
- The button gestures come from `xiao_board::button` (the same logic as `09-button-gestures`).
