# xiao-board

Shared library code for the examples (not a binary).

| Module | What it does |
|--------|--------------|
| `button` | Click, double click and long press detection on the expansion board button (PA1) |
| `imu` | LSM6DS3TR-C accelerometer/gyro/temperature on I2C2 (PB3/PB4), incl. the AF9 pin fix |
| `oled` | SSD1306 128×64 setup on I2C1 (0x3C) |
| `seg7` | Big 20×36 seven-segment digits ("12:34") for the OLED |
| `usb` | 48 MHz USB clock from HSI + CRS (no crystal), CDC-ACM serial helpers and line reader |
| `stepper` | 28BYJ-48 / ULN2003 half-step driver, ramped moves, status, OLED dial |

Use it from an example with `xiao-board.workspace = true` in `[dependencies]`.
