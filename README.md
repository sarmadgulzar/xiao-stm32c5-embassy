# XIAO STM32C5 Embassy

Embassy-based Rust examples for the Seeed Studio XIAO STM32C5 (STM32C5A3CGU6, Cortex-M33, 1 MB flash, 256 KB RAM). This repository uses a workspace layout under `crates/` and provides a repeatable pattern for creating and running new firmware crates.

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
