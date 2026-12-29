//! What happens when minos itself fails: the last thing it does is say so on the screen.
//!
//! Rust's failure hook ("panic handler") is here: Rust calls it when minos's own code finds
//! something wrong, such as a number that grew too big or a place outside a list. The processor's
//! fault handlers, in `faults`, end up here too, in [`stop_with_message`].
//!
//! Nothing here can rely on the rest of minos, since that has just failed. So it takes no memory,
//! waits for nothing, and asks nobody for the screen.

use core::panic::PanicInfo;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering, fence};

use shared::crash_message::{self, CrashCause};
use shared::handover::Handover;
use x86_64::instructions::interrupts;

/// Where the bootloader's handover is, which says where the screen's picture memory is. Leads
/// nowhere until [`prepare`] is called.
static HANDOVER: AtomicPtr<Handover> = AtomicPtr::new(ptr::null_mut());

/// Whether minos has failed already.
static HAS_FAILED: AtomicBool = AtomicBool::new(false);

/// Remembers what a crash needs to draw its message. Called first at startup.
pub fn prepare(handover: &'static Handover) {
    HANDOVER.store(ptr::from_ref(handover).cast_mut(), Ordering::Relaxed);
}

/// Shows what went wrong and stops the PC for good.
///
/// When something fails while the message is being drawn, this is called a second time. Drawing
/// again would most likely fail again, without end. So the PC then stops with what is on the screen.
pub fn stop_with_message(cause: CrashCause) -> ! {
    // The timer must not go on running a part of minos beside this.
    interrupts::disable();
    let failed_before = HAS_FAILED.swap(true, Ordering::Relaxed);
    // SAFETY: the pointer leads nowhere or to the handover, which stays unchanged for as long as
    // minos runs.
    let handover = unsafe { HANDOVER.load(Ordering::Relaxed).as_ref() };
    if let Some(handover) = handover
        && !failed_before
    {
        crash_message::show(handover.picture, cause, None);
        // The processor gathers what is written to the picture memory before it sends it on. A
        // stopped processor might keep the last of it for ever, so this makes it send everything.
        fence(Ordering::SeqCst);
    }
    crate::stop()
}

/// What Rust calls when minos's own code fails: shows Rust's words for it, and the source line.
#[panic_handler]
fn stop_after_failure(failure: &PanicInfo) -> ! {
    let reason = failure.message();
    let (file, line) = match failure.location() {
        Some(place) => (place.file(), place.line()),
        // Today's Rust always knows the place, but does not promise it.
        None => ("an unknown file", 0),
    };
    stop_with_message(CrashCause::OwnCode {
        reason: &reason,
        file,
        line,
    })
}
