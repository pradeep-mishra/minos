//! Rust's failure hook: Rust calls it when minos's own code finds something wrong, such as a number
//! that grew too big or a place outside a list.

use core::panic::PanicInfo;

use shared::handover::Handover;

/// Remembers what a crash needs to draw its message. Called first at startup.
pub fn prepare(_handover: &'static Handover) {}

/// Stops the PC here for good.
#[panic_handler]
fn stop_after_failure(_failure: &PanicInfo) -> ! {
    loop {
        x86_64::instructions::interrupts::disable();
        x86_64::instructions::hlt();
    }
}
