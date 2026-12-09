# 18 · Watchdog

Starts the independent watchdog (IWDG) and pets it while blinking the LED. Press the button to freeze the program on purpose; ~1 s later the watchdog resets the chip and the OLED reports why.

**Hardware:** XIAO + Seeed expansion board.

| Part | Pin |
|------|-----|
| OLED | I2C1: PB6, PB7, 0x3C |
| User LED | PB12 (active low) |
| Button | D1 = PA1 |

```bash
cargo run --bin watchdog
```

> [!NOTE]
> The TinyUF2 bootloader clears the RCC reset flags, so the reset reason comes from a marker left in a TAMP backup register before freezing. Other resets usually show "Unknown".
