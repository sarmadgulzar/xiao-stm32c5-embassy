# 11 · Async I2C + DMA

Same bouncing ball as 10, but the frame goes out over async I2C with DMA. An LED task runs alongside and the screen shows how late its toggles are (should be ~0 ms, compared with up to a frame in 10).

**Hardware:** XIAO + Seeed expansion board.

| Part | Pin | Notes |
|------|-----|-------|
| OLED | I2C1: PB6 (SCL), PB7 (SDA), 0x3C | LPDMA1 CH0/CH1 |
| User LED | PB12 | Active low |

```bash
cargo run --bin async-i2c
```
