# 20 · Stepper

Turns a 28BYJ-48 stepper one turn clockwise, pauses, one turn back, forever, with the shaft angle on the OLED.

**Hardware:** XIAO + Seeed expansion board, 28BYJ-48 + ULN2003 driver board.

## Wiring

| ULN2003 | XIAO |
|---------|------|
| IN1 | D0 = PA0 |
| IN2 | D6 = PA9 |
| IN3 | D7 = PA10 |
| IN4 | D8 = PE2 |
| + (VCC) | 5V |
| − (GND) | GND |

The motor plugs into the ULN2003's white connector. OLED is on I2C1 (PB6/PB7).

```bash
cargo run --bin stepper
```

The motor task runs on an `InterruptExecutor` (borrowing UART4's interrupt) so the ~25 ms blocking OLED flush can't make it skip steps. Driver code is in `xiao-board::stepper`.
