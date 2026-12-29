//! Waiting for a known time. The clock chip tells the time, but only in whole seconds, and USB needs
//! waits of a few thousandths of a second. For those the processor's own counter is used ("time
//! stamp counter", TSC), whose speed the bootloader has measured.
//!
//! Nothing here ever tells the time of day: `date` and `uptime` go by the clock chip alone.

use core::arch::x86_64::{_mm_lfence, _rdtsc};
use core::hint::spin_loop;

use shared::usb::Moment;

/// Counts thousandths of a second from the moment minos began to look at USB.
#[derive(Clone, Copy)]
pub struct Waiting {
    /// What the counter showed then.
    began: u64,
    /// How many steps it takes in a thousandth of a second.
    steps_per_millisecond: u64,
}

impl Waiting {
    /// Begins to count. The speed is the one from the bootloader's handover.
    pub fn begin(steps_per_millisecond: u64) -> Waiting {
        Waiting {
            began: read_counter(),
            // Dividing by zero would crash minos.
            steps_per_millisecond: steps_per_millisecond.max(1),
        }
    }

    /// Thousandths of a second since the beginning.
    pub fn now(&self) -> Moment {
        read_counter().wrapping_sub(self.began) / self.steps_per_millisecond
    }

    /// Does nothing for at least this many thousandths of a second.
    pub fn rest(&self, milliseconds: u64) {
        self.until(milliseconds, || false);
    }

    /// Looks again and again until something is so, but gives up after this many thousandths of a
    /// second. Tells whether it became so.
    pub fn until(&self, milliseconds: u64, mut is_so: impl FnMut() -> bool) -> bool {
        // Counted in the counter's own small steps, so that a wait is never too short.
        let started = read_counter();
        let steps = milliseconds * self.steps_per_millisecond;
        loop {
            if is_so() {
                return true;
            }
            if read_counter().wrapping_sub(started) > steps {
                return false;
            }
            spin_loop();
        }
    }
}

/// Reads the counter, once everything before this has been done.
fn read_counter() -> u64 {
    // SAFETY: every 64-bit processor has both instructions. The first only waits for what came
    // before, and the second only reads.
    unsafe {
        _mm_lfence();
        _rdtsc()
    }
}
