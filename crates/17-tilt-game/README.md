# 17 · Tilt game

Tilt the board to roll a marble around the OLED and catch as many dots as you can in 30 s. Chirps on each catch; press the button to start a new round.

**Hardware:** XIAO + Seeed expansion board.

| Part | Pin |
|------|-----|
| OLED | I2C1: PB6, PB7, 0x3C |
| IMU | I2C2: PB3, PB4 |
| Buzzer | A3 = PA3 (TIM2 CH4) |
| Button | D1 = PA1 |

```bash
cargo run --bin tilt-game
```

Hold the board level at startup; it calibrates from there.
