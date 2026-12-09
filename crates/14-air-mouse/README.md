# 14 · Air mouse

The XIAO becomes a USB HID mouse: tilt to move the pointer, button to left-click.

**Hardware:** XIAO + Seeed expansion board, USB-C to your computer.

| Part | Pin |
|------|-----|
| IMU | I2C2: PB3 (SCL), PB4 (SDA) |
| Button | D1 = PA1 (left click) |
| USB | PA12 (D+), PA11 (D-) |

```bash
cargo run --bin air-mouse
```

Keep the board still for a moment after it enumerates: it calibrates "level" from its starting tilt.
