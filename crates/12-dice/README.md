# 12 · Dice

Press the button to roll a die on the OLED, using the hardware RNG (needs the 48 MHz clock).

**Hardware:** XIAO + Seeed expansion board.

| Part | Pin |
|------|-----|
| OLED | I2C1: PB6 (SCL), PB7 (SDA), 0x3C |
| Button | D1 = PA1 |

```bash
cargo run --bin dice
```
