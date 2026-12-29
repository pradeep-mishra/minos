//! Measures the processor's own counter, so that the kernel can wait for a known time once the
//! firmware is gone.
//!
//! The counter ("time stamp counter", TSC) takes the same number of steps every second, but how
//! many differs from PC to PC, and not every processor says it. So it is read before and after a
//! wait of the firmware's that lasts one thousandth of a second.

use core::arch::x86_64::{_mm_lfence, _rdtsc};
use core::ops::RangeInclusive;

use crate::firmware::Firmware;

/// How often to measure. Something else may keep the PC busy during a wait, which makes the result
/// larger, never smaller. So the smallest of a few is the right one.
const TRIES: usize = 3;

/// What a real processor can give: from 100 million steps a second to 20,000 million.
const SENSIBLE: RangeInclusive<u64> = 100_000..=20_000_000;
/// What to take in place of a result that makes no sense: more than any processor of today. Then
/// every wait lasts too long, which costs a moment. One that is too short would fail a device.
const RATHER_TOO_MUCH: u64 = 10_000_000;

/// How many steps the counter takes in a thousandth of a second.
pub fn steps_per_millisecond(firmware: &Firmware) -> u64 {
    (0..TRIES)
        .filter_map(|_| {
            let before = read();
            firmware
                .wait_a_millisecond()
                .then(|| read().wrapping_sub(before))
        })
        .min()
        .filter(|steps| SENSIBLE.contains(steps))
        .unwrap_or(RATHER_TOO_MUCH)
}

/// Reads the counter, once everything before this has been done.
fn read() -> u64 {
    // SAFETY: every 64-bit processor has both instructions. The first only waits for what came
    // before, and the second only reads.
    unsafe {
        _mm_lfence();
        _rdtsc()
    }
}
