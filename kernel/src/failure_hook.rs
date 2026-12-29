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
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering, fence};

use shared::crash_message::{self, CrashCause};
use shared::handover::Handover;
use shared::usb::Step;
use x86_64::instructions::interrupts;

/// Where the bootloader's handover is, which says where the screen's picture memory is. Leads
/// nowhere until [`prepare`] is called.
static HANDOVER: AtomicPtr<Handover> = AtomicPtr::new(ptr::null_mut());

/// Whether minos has failed already.
static HAS_FAILED: AtomicBool = AtomicBool::new(false);

/// What the USB test copy is trying on USB. There are two places for it, and a number that says which
/// one counts: a new step goes to the other place first. So whenever minos fails, one whole step is
/// there to be read.
static mut USB_STEPS: [Option<Step>; 2] = [None; 2];
/// Which of the two counts.
static USB_STEP_THAT_COUNTS: AtomicUsize = AtomicUsize::new(0);

/// Remembers the step the USB test copy is about to try. Nobody else calls this.
pub fn remember_usb_step(step: Option<Step>) {
    let other = 1 - USB_STEP_THAT_COUNTS.load(Ordering::Relaxed);
    // SAFETY: only the main loop writes here, and a failure reads only the place that counts, which
    // is not this one. The write is whole before the place counts.
    unsafe { (&raw mut USB_STEPS[other]).write(step) };
    USB_STEP_THAT_COUNTS.store(other, Ordering::Release);
}

/// The step that was being tried when minos failed, if there was one.
fn usb_step() -> Option<Step> {
    let place = USB_STEP_THAT_COUNTS.load(Ordering::Acquire);
    // SAFETY: the place that counts is whole, and nothing is written any more once minos failed.
    unsafe { (&raw const USB_STEPS[place]).read() }
}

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
        crash_message::show(handover.picture, cause, usb_step());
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
