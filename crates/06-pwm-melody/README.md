# 06 · PWM melody

Press the button to play the national anthem of Pakistan. The tone comes from hardware PWM (TIM2 CH4), so the CPU is free between notes.

**Hardware:** XIAO + Seeed expansion board.

| Part | Pin | Notes |
|------|-----|-------|
| Button | D1 = PA1 | |
| Buzzer | A3 = PA3 | TIM2 CH4 (TIM5 is used by Embassy's time driver) |

```bash
cargo run --bin pwm-melody
```
