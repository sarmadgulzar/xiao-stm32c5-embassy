# 21 · USB stepper

Control the 28BYJ-48 from a serial terminal over USB. Moves queue up; the OLED shows the shaft position.

**Hardware:** same as [20-stepper](../20-stepper/README.md), plus USB-C to your computer.

```bash
cargo run --bin usb-stepper
screen /dev/tty.usbmodem* 115200   # in another terminal
```

| Command | Action |
|---------|--------|
| `move <deg>` | Turn by an angle (+ is clockwise) |
| `turn <n>` | Turn n full turns |
| `goto <deg>` | Go to an angle from home, the short way |
| `home` / `sethome` | Return to / set home |
| `speed [rpm]` | Show or set speed (1–15 RPM) |
| `stop` | Stop now and clear the queue |
| `off` | De-energise the coils |
| `where` | Position and state |
