# 13 · IMU spirit level

A bubble level on the OLED driven by the onboard LSM6DS3TR-C accelerometer. Talks to the IMU registers directly (no driver crate).

**Hardware:** XIAO + Seeed expansion board.

| Part | Pin | Notes |
|------|-----|-------|
| OLED | I2C1: PB6 (SCL), PB7 (SDA), 0x3C | |
| IMU | I2C2: PB3 (SCL), PB4 (SDA) | On the XIAO, `WHO_AM_I` = 0x6A |

```bash
cargo run --bin imu-level
```

> [!NOTE]
> Embassy's chip data at the pinned rev puts PB3/PB4 I2C2 on AF0; the real value is AF9. `main.rs` patches the GPIOB register by hand.
