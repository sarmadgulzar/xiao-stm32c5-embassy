# 08 · OLED

Counts button presses on the SSD1306 OLED (blocking I2C).

**Hardware:** XIAO + Seeed expansion board.

| Part | Pin | Notes |
|------|-----|-------|
| OLED SCL | D5 = PB6 | I2C1, 400 kHz, address 0x3C |
| OLED SDA | D4 = PB7 | |
| Button | D1 = PA1 | |

```bash
cargo run --bin oled
```
