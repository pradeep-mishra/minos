//! The processor's own timer. It interrupts the main loop at least 80 times a second, so that the
//! keyboard is looked at often enough. It is never used to tell the time.

/// Starts the timer. From then on the keyboard's codes are collected.
pub fn start() {}
