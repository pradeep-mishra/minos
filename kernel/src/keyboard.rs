//! The driver for the built-in (PS/2) keyboard. The timer moves the keyboard's codes into a queue;
//! the main loop takes them out one by one.

/// Prepares the keyboard. A PC without one is noticed after a short count, never waited for.
pub fn prepare() {}

/// Gives the next code from the keyboard, oldest first. While there is none, the processor sleeps.
///
/// The codes are the classic PC numbering ("scan code set 1"), as
/// `shared::key_decoding::KeyDecoder` takes them.
pub fn wait_for_code() -> u8 {
    todo!("part A")
}
