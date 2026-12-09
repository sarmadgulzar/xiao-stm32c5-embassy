# 02 · Button

Toggles the LED on each button press, using an async EXTI interrupt instead of polling.

**Hardware:** XIAO + Seeed expansion board.

| Part | Pin | Notes |
|------|-----|-------|
| User LED | PB12 | Active low |
| Button | D1 = PA1 | Pull-up, pressed = low |

```bash
cargo run --bin button
```
