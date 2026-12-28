//! The processor's fault handlers: what the processor calls when an instruction cannot go on, such
//! as one that uses memory it must not touch (a "page fault"). The processor's manuals call all of
//! these "exceptions".
//!
//! minos cannot repair any of them. Each handler finds out what happened and has it shown.

use core::arch::naked_asm;
use core::sync::atomic::{AtomicU64, Ordering};

use shared::crash_message::CrashCause;
use shared::handover::{Handover, PAGE_SIZE};
use x86_64::VirtAddr;
use x86_64::registers::control::Cr2;
use x86_64::structures::idt::{Entry, InterruptDescriptorTable};

use crate::failure_hook::stop_with_message;
use crate::processor_tables::CRASH_STACK_INDEX;

/// The processor's number for the use of memory that must not be touched: a "page fault".
const PAGE_FAULT: u8 = 14;

/// The faults for which the processor leaves one more number on the stack, on top of the rest: an
/// "error code" with details.
const FAULTS_WITH_DETAILS: [u8; 10] = [8, 10, 11, 12, 13, PAGE_FAULT, 17, 21, 29, 30];

/// The lowest address of the kernel's stack. The page below it is the one left empty.
static STACK_LOWEST_ADDRESS: AtomicU64 = AtomicU64::new(0);

/// Tells the processor which function to call for which fault. Called at startup, while the table
/// is not in use yet.
///
/// The numbers are the processor's own. Those that are missing here are reserved, and never come.
pub fn add_handlers(handlers: &mut InterruptDescriptorTable, handover: &'static Handover) {
    STACK_LOWEST_ADDRESS.store(handover.stack_lowest_address, Ordering::Relaxed);

    add(&mut handlers.divide_error, handle::<0>);
    add(&mut handlers.debug, handle::<1>);
    add(&mut handlers.non_maskable_interrupt, handle::<2>);
    add(&mut handlers.breakpoint, handle::<3>);
    add(&mut handlers.overflow, handle::<4>);
    add(&mut handlers.bound_range_exceeded, handle::<5>);
    add(&mut handlers.invalid_opcode, handle::<6>);
    add(&mut handlers.device_not_available, handle::<7>);
    // The processor could not even call the handler of another fault.
    add(&mut handlers.double_fault, handle::<8>);
    add(&mut handlers.invalid_tss, handle::<10>);
    add(&mut handlers.segment_not_present, handle::<11>);
    add(&mut handlers.stack_segment_fault, handle::<12>);
    add(&mut handlers.general_protection_fault, handle::<13>);
    add(&mut handlers.page_fault, handle::<PAGE_FAULT>);
    add(&mut handlers.x87_floating_point, handle::<16>);
    add(&mut handlers.alignment_check, handle::<17>);
    add(&mut handlers.machine_check, handle::<18>);
    add(&mut handlers.simd_floating_point, handle::<19>);
    add(&mut handlers.virtualization, handle::<20>);
    add(&mut handlers.cp_protection_exception, handle::<21>);
    add(&mut handlers.hv_injection_exception, handle::<28>);
    add(&mut handlers.vmm_communication_exception, handle::<29>);
    add(&mut handlers.security_exception, handle::<30>);
}

/// Puts one handler in the table. `Kind` is the library's note of how a handler in that place would
/// have to return, which does not matter to one that never does.
fn add<Kind>(entry: &mut Entry<Kind>, handler: extern "sysv64" fn() -> !) {
    let address = VirtAddr::new(handler as *const () as u64);
    // SAFETY: `handle` is made to be called by the processor, and never returns. It runs on the
    // crash stack, which `processor_tables` sets up. That one still has room when the usual stack
    // is full; without it the processor could call no handler then, and would restart the PC.
    unsafe {
        entry
            .set_handler_addr(address)
            .set_stack_index(CRASH_STACK_INDEX);
    }
}

/// What the processor calls when a fault happens. The compiler makes one copy for each fault, since
/// the processor does not say which one it was.
///
/// It only brings the processor's way of calling in line with Rust's: the fault's number and the
/// place of what the processor left on the stack become the first two things given to [`report`].
/// A Rust function also wants the stack at a multiple of 16, and the direction flag cleared.
// SAFETY: the instructions below are the whole function. They never return, so there is no need to
// keep what was in the registers.
#[unsafe(naked)]
extern "sysv64" fn handle<const NUMBER: u8>() -> ! {
    naked_asm!(
        "cld",
        "mov edi, {number}",
        "mov rsi, rsp",
        "and rsp, -16",
        "call {report}",
        "ud2",
        number = const NUMBER,
        report = sym report,
    )
}

/// Finds out what a fault means, and stops minos with a message that says so.
///
/// # Safety
///
/// `left_by_processor` must be where the stack ended when the processor called the handler of the
/// fault with this number.
unsafe extern "sysv64" fn report(number: u8, left_by_processor: *const u64) -> ! {
    if number == PAGE_FAULT {
        // The processor keeps the address that was used in a register of its own, CR2.
        let address = Cr2::read_raw();
        let stack_lowest_address = STACK_LOWEST_ADDRESS.load(Ordering::Relaxed);
        let empty_page = stack_lowest_address - PAGE_SIZE..stack_lowest_address;
        // A stack grows downwards. When it is full, the next thing put on it goes to the empty page.
        stop_with_message(if empty_page.contains(&address) {
            CrashCause::OutOfStack
        } else {
            CrashCause::BadMemory { address }
        })
    }

    // The address of the instruction comes first, or second if there are details.
    let place = usize::from(FAULTS_WITH_DETAILS.contains(&number));
    // SAFETY: the caller promises that the processor left its numbers here.
    let address = unsafe { *left_by_processor.add(place) };
    stop_with_message(CrashCause::ProcessorFault { number, address })
}
