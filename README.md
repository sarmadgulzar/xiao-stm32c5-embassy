# XIAO STM32C5 Embassy

Embassy-based Rust examples for the Seeed Studio XIAO STM32C5 (STM32C5A3CGU6, Cortex-M33, 1 MB flash, 256 KB RAM). This repository uses a workspace layout under `crates/` and provides a repeatable pattern for creating and running new firmware crates.

## Examples

Each crate in `crates/` has a README with wiring and run instructions. Most use the Seeed XIAO expansion board (OLED, button, buzzer, SD slot).

| Crate | | Crate | |
|-------|-|-------|-|
| [01-blinky](crates/01-blinky) | LED blink | [14-air-mouse](crates/14-air-mouse) | USB HID tilt mouse |
| [02-button](crates/02-button) | EXTI button | [15-usb-shell](crates/15-usb-shell) | USB serial shell |
| [03-button-buzzer](crates/03-button-buzzer) | Software beep | [16-gyro-dial](crates/16-gyro-dial) | Gyro angle dial |
| [04-tasks](crates/04-tasks) | Spawned tasks | [17-tilt-game](crates/17-tilt-game) | Tilt marble game |
| [05-signal](crates/05-signal) | `Signal` between tasks | [18-watchdog](crates/18-watchdog) | IWDG reset demo |
| [06-pwm-melody](crates/06-pwm-melody) | PWM buzzer melody | [19-sd-logger](crates/19-sd-logger) | SD card CSV logger |
| [07-select](crates/07-select) | Reaction game | [20-stepper](crates/20-stepper) | 28BYJ-48 stepper |
| [08-oled](crates/08-oled) | SSD1306 OLED | [21-usb-stepper](crates/21-usb-stepper) | Stepper over USB serial |
| [09-button-gestures](crates/09-button-gestures) | Click/double/long | [22-pomodoro](crates/22-pomodoro) | Flip-to-focus timer |
| [10-animation](crates/10-animation) | Ticker animation | [23-volume-knob](crates/23-volume-knob) | Gyro media knob |
| [11-async-i2c](crates/11-async-i2c) | Async I2C + DMA | [24-macro-pad](crates/24-macro-pad) | Tilt-select macro pad |
| [12-dice](crates/12-dice) | Hardware RNG die | [25-desk-companion](crates/25-desk-companion) | Mac stats + media |
| [13-imu-level](crates/13-imu-level) | Accelerometer spirit level | [xiao-board](crates/xiao-board) | Shared helpers |

## Setup

The repository includes a `rust-toolchain.toml`, so `rustup` installs the stable toolchain and the ARM Cortex-M33 (with FPU) target, `thumbv8m.main-none-eabihf`, the first time you build. Edition 2024 needs Rust 1.85 or newer. The project has been tested with Rust 1.100.

Install [probe-rs](https://probe.rs/docs/getting-started/installation) for flashing and debugging. STM32C5 support was added after the probe-rs 0.32.0 release, so until a newer release ships, install it from git:

```bash
cargo install --git https://github.com/probe-rs/probe-rs probe-rs-tools --locked
```

> [!IMPORTANT]
> With the Raspberry Pi Debug Probe, and probably other CMSIS-DAP probes, upstream probe-rs can't connect to the STM32C5 and fails with `Failed to write AP register CSW` ([probe-rs#4832](https://github.com/probe-rs/probe-rs/issues/4832)). The chip needs a short pause (at least 2 SWD idle cycles) after certain writes, and probe-rs always uses 0. Until this is fixed upstream, build a patched probe-rs instead:
>
> ```bash
> git clone https://github.com/probe-rs/probe-rs
> cd probe-rs
> sed -i.bak 's/idle_cycles: 0,/idle_cycles: 2,/' probe-rs/src/probe/cmsisdap/mod.rs
> cargo install --path probe-rs-tools --locked
> ```
>
> ST-LINK and J-Link probes haven't been tested.

Check that probe-rs knows the chip:

```bash
probe-rs chip list | grep STM32C5A3CG
```

Plain `probe-rs info` can't auto-detect ST chips, so it reports "The connected chip could not automatically be determined" even when everything is working. Use `probe-rs info --verbose` to see the connected chip. `cargo run` passes `--chip` and isn't affected.

> [!NOTE]
> The factory TinyUF2 bootloader occupies `0x08000000..0x08008000` and is write-protected by the option bytes, so `memory.x` links applications at `0x08008000`. The bootloader starts the application after reset. Flashing over SWD replaces the factory demo app, and double-tapping reset still opens the `XIAOC5BOOT` UF2 drive.

## Embassy version

STM32C5 support is not in a crates.io release of `embassy-stm32` yet, so all Embassy crates come from a pinned git revision in the root `Cargo.toml`. If you add more Embassy crates (`embassy-sync`, `embassy-usb`, ...), add them to `[workspace.dependencies]` using the same `git` and `rev`.

## Start a new crate

Create a new crate inside `crates/` and set the crate name:

```bash
cargo new crates/07-cool-project --name cool-project
```

## Update `Cargo.toml`

Replace `crates/07-cool-project/Cargo.toml` with:

```toml
[package]
name = "cool-project"
edition.workspace = true
license.workspace = true
version.workspace = true
publish.workspace = true
build = "../../build.rs"

[dependencies]
embassy-executor.workspace = true
embassy-time.workspace = true
embassy-stm32.workspace = true

defmt.workspace = true
defmt-rtt.workspace = true
panic-probe.workspace = true

cortex-m.workspace = true
cortex-m-rt.workspace = true
```

## Update `src/main.rs`

Replace `crates/07-cool-project/src/main.rs` with:

```rust
#![no_std]
#![no_main]

use defmt::info;
use embassy_executor::Spawner;
use embassy_stm32::gpio::{Level, Output, Speed};
use embassy_time::Timer;
use {defmt_rtt as _, panic_probe as _};

#[embassy_executor::main]
async fn main(_spawner: Spawner) {
    let p = embassy_stm32::init(Default::default());

    // Initialize the green user LED on PB12 (active low), starting off
    let mut led = Output::new(p.PB12, Level::High, Speed::Low);

    info!("Starting blinky...");

    loop {
        info!("LED on");
        led.set_low();
        Timer::after_millis(500).await;

        info!("LED off");
        led.set_high();
        Timer::after_millis(500).await;
    }
}
```

## Run the new crate

From the repository root, run:

```bash
cargo run --bin cool-project
```
