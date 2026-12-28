//! The handover ("boot information"): what the bootloader tells the kernel, once, when it starts
//! it.
//!
//! Both programs are always built and packed together, so this one definition is the whole
//! agreement between them.

use crate::picture::Picture;

/// Memory is handed out and protected in pages of this many bytes.
pub const PAGE_SIZE: u64 = 4096;

/// The lowest address the kernel may use for its own code and data. It is in the highest 2 GB, the
/// same on every PC, and far from the real addresses of memory and devices. A kernel placed like
/// this is called a "higher-half kernel".
///
/// `kernel/memory-layout.ld` places the kernel at this same address.
pub const KERNEL_LOWEST_ADDRESS: u64 = 0xffff_ffff_8000_0000;

/// The first address after the space kept for the kernel's code and data: 64 MB above the lowest.
pub const KERNEL_END_ADDRESS: u64 = KERNEL_LOWEST_ADDRESS + 64 * 1024 * 1024;

/// Where the kernel reaches the registers of the processor's own timer ("local APIC").
pub const TIMER_REGISTERS_ADDRESS: u64 = 0xffff_ffff_a000_0000;

/// The most memory areas the handover can list. Neighbours of the same kind are joined first, so
/// real PCs stay far below this.
pub const MOST_MEMORY_AREAS: usize = 512;

/// A stretch of the PC's memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct MemoryArea {
    /// Its first address, always a multiple of [`PAGE_SIZE`].
    pub start: u64,
    /// Its length in pages.
    pub page_count: u64,
    /// True when the kernel may hand it out; false when the firmware, the kernel itself or its
    /// stack is in it.
    pub free: bool,
}

/// Everything the bootloader tells the kernel. It stays where it is, unchanged, for as long as
/// minos runs.
#[derive(Debug)]
#[repr(C)]
pub struct Handover {
    /// The screen's picture memory ("framebuffer"), already reachable at the address inside.
    pub picture: Picture,
    /// Address of the firmware's `ResetSystem` call, which restarts the PC or switches it off.
    pub reset_system_address: u64,
    /// Lowest address of the kernel's stack. The page below it is left empty (a "guard page"), so
    /// that a full stack is noticed.
    pub stack_lowest_address: u64,
    /// The first address after the kernel's stack, where it starts; it grows downwards.
    pub stack_end_address: u64,
    /// How many of `memory_areas` are filled in.
    pub memory_area_count: usize,
    /// All of the PC's memory, in the firmware's order.
    pub memory_areas: [MemoryArea; MOST_MEMORY_AREAS],
}

impl Handover {
    /// The areas that are filled in.
    pub fn memory_areas(&self) -> &[MemoryArea] {
        &self.memory_areas[..self.memory_area_count]
    }
}

/// The kernel's first function, as the bootloader calls it: it is given the handover's address and
/// never returns. `sysv64` is the "System V calling convention": where a function finds what it is
/// given. Only programs for the PC know this way of calling, so the Mac's tests go without.
#[cfg(target_arch = "x86_64")]
pub type KernelEntry = unsafe extern "sysv64" fn(handover: &'static Handover) -> !;
