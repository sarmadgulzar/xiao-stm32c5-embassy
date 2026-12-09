# 10 · Animation

A bouncing ball at ~30 FPS using a `Ticker`. The button pauses/resumes it via a shared atomic. Logs how long each blocking I2C frame takes.

**Hardware:** XIAO + Seeed expansion board.

| Part | Pin |
|------|-----|
| OLED | I2C1: PB6 (SCL), PB7 (SDA), 0x3C |
| Button | D1 = PA1 |

```bash
cargo run --bin animation
```
