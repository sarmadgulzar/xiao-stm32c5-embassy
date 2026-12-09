# 15 · USB shell

A USB serial (CDC-ACM) command shell.

**Hardware:** XIAO + Seeed expansion board, USB-C to your computer.

| Part | Pin |
|------|-----|
| User LED | PB12 (active low) |
| Buzzer | A3 = PA3 (TIM2 CH4) |
| IMU | I2C2: PB3, PB4 |
| USB | PA12 (D+), PA11 (D-) |

```bash
cargo run --bin usb-shell
screen /dev/tty.usbmodem* 115200   # in another terminal (any serial terminal works)
```

Commands: `help`, `led on|off|toggle`, `beep`, `roll`, `tilt`, `uptime`.
