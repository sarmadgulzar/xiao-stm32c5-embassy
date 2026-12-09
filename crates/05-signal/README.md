# 05 · Signal

Each button press sends a new blink speed to the LED task through an `embassy-sync` `Signal`.

**Hardware:** XIAO + Seeed expansion board.

| Part | Pin |
|------|-----|
| User LED | PB12 (active low) |
| Button | D1 = PA1 |

```bash
cargo run --bin signal
```
