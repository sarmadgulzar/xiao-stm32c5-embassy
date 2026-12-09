# 19 · SD logger

Logs the IMU's temperature every 2 s to a new `LOGnnn.CSV` on the SD card. Button pauses/resumes. Each line is flushed, so the card can be pulled at any time.

**Hardware:** XIAO + Seeed expansion board, FAT16/FAT32 microSD card.

| Part | Pin | Notes |
|------|-----|-------|
| SD SCK | D8 = PE2 | SPI3, 400 kHz init then 12 MHz |
| SD MISO | D9 = PB0 | |
| SD MOSI | D10 = PB15 | |
| SD CS | D2 = PA2 | |
| OLED | I2C1: PB6, PB7, 0x3C | |
| IMU | I2C2: PB3, PB4 | Temperature sensor |
| Button | D1 = PA1 | |

```bash
cargo run --bin sd-logger
```

The IMU temperature isn't calibrated (reads low), and file timestamps are fixed since the expansion board RTC has no battery.
