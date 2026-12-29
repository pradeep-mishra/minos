//! The shared library: what the bootloader and the kernel both need, and all logic that touches no
//! hardware.
//!
//! It uses no hardware library and takes no memory of its own, so it also builds for the Mac, where
//! its rules with many cases are tested in a moment.

#![no_std]

pub mod calendar;
pub mod cannot_start;
pub mod crash_message;
pub mod device_kinds;
mod grid;
pub mod handover;
pub mod history;
pub mod kernel_file;
pub mod key_decoding;
pub mod key_meeting;
pub mod letters;
pub mod light_screen;
pub mod line_editing;
pub mod look;
pub mod memory_guard;
pub mod picture;
pub mod text_screen;
pub mod usb;
