//! The last steps: lays out the kernel's memory, writes the handover, ends the firmware's control
//! and jumps to the kernel.

use core::arch::asm;

use shared::cannot_start::CannotStart;
use shared::handover::{
    DEVICE_WINDOW_ADDRESS, DEVICE_WINDOW_SIZE, Handover, MOST_MEMORY_AREAS, MemoryArea, PAGE_SIZE,
    TIMER_REGISTERS_ADDRESS,
};
use shared::kernel_file::KernelFile;
use shared::text_screen::{Cell, TextScreen};
use x86_64::instructions::interrupts;
use x86_64::registers::control::{Cr0, Cr0Flags, Efer, EferFlags};
use x86_64::registers::model_specific::{ApicBase, Msr};

use crate::address_space::{Access, AddressSpace};
use crate::firmware::Firmware;
use crate::kernel_loading;
use crate::memory_list;
use crate::screen::Screen;
use crate::{Never, counter, guards};

/// Pages of the kernel's stack: 32 of 4 KB, so 128 KB. The history alone, which starts out there,
/// takes 21 KB of that.
const STACK_PAGES: u64 = 32;
/// Lowest address of the kernel's stack, far above the kernel itself. Nothing leads to the page
/// below it (a "guard page"), so that a full stack is noticed.
const STACK_LOWEST_ADDRESS: u64 = 0xffff_ffff_9000_0000;
/// The page the picture memory starts in, as the kernel reaches it. There is room for 1 GB.
const PICTURE_ADDRESS: u64 = 0xffff_ffff_c000_0000;

/// Starts the kernel. Comes back only when something fails before the firmware's control ends.
pub fn start(
    firmware: &Firmware,
    screen: &Screen,
    kernel: &KernelFile,
) -> Result<Never, CannotStart> {
    let mut layout = AddressSpace::new(firmware)?;
    for segment in kernel.segments() {
        let access = match (segment.runnable, segment.writable) {
            (true, _) => Access::Code,
            (false, true) => Access::Data,
            (false, false) => Access::Constant,
        };
        let real_address = kernel_loading::load(firmware, &segment)?;
        let page_count = segment.memory_size.div_ceil(PAGE_SIZE);
        layout.map(segment.address, real_address, page_count, access)?;
    }

    let stack = firmware.take_pages(STACK_PAGES as usize)?;
    layout.map(STACK_LOWEST_ADDRESS, stack, STACK_PAGES, Access::Data)?;

    let picture_start = screen.address() % PAGE_SIZE;
    let picture_page = screen.address() - picture_start;
    layout.map(
        PICTURE_ADDRESS,
        picture_page,
        screen.page_count(),
        Access::Picture,
    )?;

    let timer_registers = ApicBase::read().0.start_address().as_u64();
    layout.map(TIMER_REGISTERS_ADDRESS, timer_registers, 1, Access::Device)?;
    layout.leave_empty(DEVICE_WINDOW_ADDRESS, DEVICE_WINDOW_SIZE)?;

    let text_cell_count = TextScreen::cells_needed(&screen.picture());
    let text_cells_size = text_cell_count * size_of::<Cell>();
    let text_cells_address = firmware.take_pages(text_cells_size.div_ceil(PAGE_SIZE as usize))?;

    // Everything the kernel must reach at its real address. Taking more memory changes who uses a
    // piece of it, but not what is memory, so the list can be read before the last pages are taken.
    let mut memory_map = firmware.take_room_for_memory_map()?;
    firmware.read_memory_map(&mut memory_map)?;
    for entry in memory_map.entries() {
        if let Some(access) = memory_list::access_at_real_address(&entry) {
            let page_zero = u64::from(entry.phys_start == 0);
            let start = entry.phys_start + page_zero * PAGE_SIZE;
            layout.map(start, start, entry.page_count - page_zero, access)?;
        }
    }

    let handover_pages = size_of::<Handover>().div_ceil(PAGE_SIZE as usize);
    let handover = firmware.take_pages(handover_pages)? as *mut Handover;
    let counter_steps_per_millisecond = counter::steps_per_millisecond(firmware);
    let guards = guards::find(firmware);
    let reset_system_address = firmware.reset_system_address();

    interrupts::disable();
    firmware.end(&mut memory_map)?;

    // The firmware's control has ended. Nothing below can fail or ask it for anything.
    let nothing = MemoryArea {
        start: 0,
        page_count: 0,
        free: false,
    };
    let mut memory_areas = [nothing; MOST_MEMORY_AREAS];
    let memory_area_count = memory_list::fill_areas(&memory_map, &mut memory_areas);
    // SAFETY: the pages were taken for the handover and are large enough. The picture memory was
    // laid out above for exactly this address.
    unsafe {
        handover.write(Handover {
            picture: screen.picture_at(PICTURE_ADDRESS + picture_start),
            text_cells_address,
            text_cell_count,
            counter_steps_per_millisecond,
            guards,
            reset_system_address,
            stack_lowest_address: STACK_LOWEST_ADDRESS,
            stack_end_address: STACK_LOWEST_ADDRESS + STACK_PAGES * PAGE_SIZE,
            memory_area_count,
            memory_areas,
        });
    }
    prepare_processor();
    // CR3 is the register that says which page tables are in use, `rsp` the one that says where the
    // stack is, and `rdi` holds a function's first argument ("System V calling convention").
    // SAFETY: the layout holds the kernel, its stack, the handover, and this code, which is still
    // running when the layout changes. The entry address was checked with the kernel file. `call`
    // leaves the stack as a function expects to find it.
    unsafe {
        asm!(
            "mov cr3, {layout}",
            "mov rsp, {stack_end}",
            "xor ebp, ebp",
            "call {entry}",
            "ud2",
            layout = in(reg) layout.top_table(),
            stack_end = in(reg) STACK_LOWEST_ADDRESS + STACK_PAGES * PAGE_SIZE,
            entry = in(reg) kernel.entry_address(),
            in("rdi") handover,
            options(noreturn),
        )
    }
}

/// Switches on what the new memory layout relies on. The three switches are in special registers of
/// the processor: two "model-specific registers" (MSRs) and the "control register" CR0.
fn prepare_processor() {
    /// The register that says what kinds of memory there are; a table entry picks one of eight. It
    /// is the "page attribute table" (PAT).
    const KINDS_OF_MEMORY: u32 = 0x277;
    /// The place of the second kind in that register, which nothing else uses.
    const SECOND_KIND: u32 = 8;
    /// Its value for "gather writes and send them in large pieces" ("write combining").
    const GATHER_WRITES: u64 = 1;

    let mut kinds = Msr::new(KINDS_OF_MEMORY);
    // SAFETY: every 64-bit processor has this register. Only the picture memory uses the second
    // kind, and only once the new layout is in use.
    unsafe {
        let others = kinds.read() & !(0xff << SECOND_KIND);
        kinds.write(others | GATHER_WRITES << SECOND_KIND);
    }
    // The "no-execute enable" bit (NXE) of the register EFER.
    // SAFETY: "not runnable" marks have no meaning in the old layout, or are already obeyed there.
    unsafe { Efer::update(|flags| flags.insert(EferFlags::NO_EXECUTE_ENABLE)) };
    // The "write protect" bit (WP) of CR0.
    // SAFETY: from here on, read-only memory is read-only for us as well. The bootloader writes
    // only to its own stack before the kernel starts.
    unsafe { Cr0::update(|flags| flags.insert(Cr0Flags::WRITE_PROTECT)) };
}
