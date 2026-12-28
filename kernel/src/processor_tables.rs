//! The tables the processor itself reads while minos runs: which kinds of memory there are, which
//! stack to use when all else has failed, and which function to call for each fault or interrupt.
//!
//! They are known by their short names: GDT, TSS and IDT, in that order.

use shared::handover::Handover;
use x86_64::VirtAddr;
use x86_64::instructions::segmentation::{CS, DS, ES, SS, Segment};
use x86_64::instructions::tables::load_tss;
use x86_64::structures::gdt::{Descriptor, GlobalDescriptorTable};
use x86_64::structures::idt::InterruptDescriptorTable;
use x86_64::structures::tss::TaskStateSegment;

use crate::{faults, timer};

/// Bytes in the crash stack.
const CRASH_STACK_SIZE: usize = 16 * 1024;

/// The processor's number for the crash stack: fault handlers name it to run on it. They need a
/// stack of their own because the usual one may be the very thing that is broken.
///
/// It is a place in the "interrupt stack table" (IST), which is part of the TSS. The library counts
/// from 0; the processor's manuals call this first one IST1.
pub const CRASH_STACK_INDEX: u16 = 0;

/// The tables, and the memory of the crash stack.
struct Tables {
    /// The "global descriptor table" (GDT): the old "segments", of which a 64-bit processor uses
    /// little more than the names. It still wants a table with one for code and one for data.
    segments: GlobalDescriptorTable,
    /// The "task state segment" (TSS): tells the processor where the crash stack is.
    stacks: TaskStateSegment,
    /// The "interrupt descriptor table" (IDT): the function to call for each of the 256 faults and
    /// interrupts. Not there until startup makes it.
    handlers: Option<InterruptDescriptorTable>,
    /// The crash stack itself.
    crash_stack: CrashStack,
}

/// The crash stack's memory. The processor wants a stack to start at a multiple of 16.
#[repr(align(16))]
struct CrashStack([u8; CRASH_STACK_SIZE]);

/// The tables stay in one place for as long as minos runs, since the processor remembers where
/// they are. Only [`prepare`] touches them.
static mut TABLES: Tables = Tables {
    segments: GlobalDescriptorTable::new(),
    stacks: TaskStateSegment::new(),
    handlers: None,
    crash_stack: CrashStack([0; CRASH_STACK_SIZE]),
};

/// Fills in the tables and makes the processor use them. Called once, at startup, while nothing
/// can interrupt.
pub fn prepare(handover: &'static Handover) {
    let tables = &raw mut TABLES;
    // SAFETY: this runs once, so this is the only reference there ever is.
    let tables = unsafe { &mut *tables };

    // A stack grows downwards, so it starts at its end.
    let crash_stack_end = tables.crash_stack.0.as_ptr_range().end;
    tables.stacks.interrupt_stack_table[usize::from(CRASH_STACK_INDEX)] =
        VirtAddr::from_ptr(crash_stack_end);

    let code = tables.segments.append(Descriptor::kernel_code_segment());
    let data = tables.segments.append(Descriptor::kernel_data_segment());
    let stacks = tables
        .segments
        .append(Descriptor::tss_segment(&tables.stacks));
    tables.segments.load();
    // SAFETY: the three names were just given out by the table that is now in use, each for the
    // kind of thing it is used for here.
    unsafe {
        CS::set_reg(code);
        SS::set_reg(data);
        DS::set_reg(data);
        ES::set_reg(data);
        load_tss(stacks);
    }

    // The handlers remember the code segment in use, so they come after it.
    let handlers = tables.handlers.insert(InterruptDescriptorTable::new());
    faults::add_handlers(handlers, handover);
    timer::add_handler(handlers);
    handlers.load();
}
