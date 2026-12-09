# 04 · Tasks

Two things at once: a spawned task blinks the LED while `main` beeps on button presses.

**Hardware:** XIAO + Seeed expansion board.

| Part | Pin |
|------|-----|
| User LED | PB12 (active low) |
| Button | D1 = PA1 |
| Buzzer | A3 = PA3 |

```bash
cargo run --bin tasks
```
