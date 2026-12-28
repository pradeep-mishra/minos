//! The processor's fault handlers: what the processor calls when an instruction cannot go on, such
//! as one that uses memory it must not touch (a "page fault"). The processor's manuals call all of
//! these "exceptions".

use shared::handover::Handover;
use x86_64::VirtAddr;
use x86_64::structures::idt::InterruptDescriptorTable;

use crate::processor_tables::CRASH_STACK_INDEX;

/// Tells the processor which function to call for which fault. Called at startup, while the table
/// is not in use yet.
///
/// Only the double fault has a handler. The processor raises it whenever it cannot call the handler
/// of another fault, so for now every fault ends up there.
pub fn add_handlers(handlers: &mut InterruptDescriptorTable, _handover: &'static Handover) {
    let address = VirtAddr::new(stop_after_fault as *const () as u64);
    // SAFETY: the function never returns, so it need not know how the processor calls handlers. It
    // runs on the crash stack, which `processor_tables` sets up.
    unsafe {
        handlers
            .double_fault
            .set_handler_addr(address)
            .set_stack_index(CRASH_STACK_INDEX);
    }
}

/// Stops the PC here for good.
extern "sysv64" fn stop_after_fault() -> ! {
    crate::stop()
}
