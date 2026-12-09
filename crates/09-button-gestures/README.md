# 09 · Button gestures

Detects click, double click and long press with `with_timeout`, and shows the result on the OLED.

**Hardware:** XIAO + Seeed expansion board.

| Part | Pin |
|------|-----|
| OLED | I2C1: PB6 (SCL), PB7 (SDA), 0x3C |
| Button | D1 = PA1 |

```bash
cargo run --bin button-gestures
```
