# 16 · Gyro dial

Integrates the gyro's Z rate into an angle and shows it as a dial on the OLED. Spin the board flat on the desk; press the button to zero it.

**Hardware:** XIAO + Seeed expansion board.

| Part | Pin |
|------|-----|
| OLED | I2C1: PB6, PB7, 0x3C (async + DMA) |
| IMU | I2C2: PB3, PB4 |
| Button | D1 = PA1 |

```bash
cargo run --bin gyro-dial
```

Keep the board still at startup while it measures the gyro bias. It will still drift slowly over time.
