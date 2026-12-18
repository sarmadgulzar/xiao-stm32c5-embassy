//! Code shared by the examples, so it's written (and fixed) once.
//!
//! Each example still shows its own pin choices and setup in `main`; this
//! crate holds the parts that would otherwise be copied from crate to
//! crate.
//!
//! - [`button`]: click, double click and long press on the expansion
//!   board button
//! - [`imu`]: the LSM6DS3TR-C accelerometer/gyroscope on the XIAO
//! - [`oled`]: the SSD1306 display on the expansion board
//! - [`seg7`]: big seven-segment digits for the OLED
//! - [`usb`]: 48 MHz USB clock without a crystal, and a serial line reader
//! - [`stepper`]: a 28BYJ-48 on a ULN2003 board, with ramped moves and an
//!   OLED dial

#![no_std]

pub mod button;
pub mod imu;
pub mod oled;
pub mod seg7;
pub mod stepper;
pub mod usb;
