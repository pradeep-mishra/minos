//! Makes sense of the firmware's memory list ("UEFI memory map"): what is memory, who still needs
//! it, and what the kernel gets to hear about it.

use shared::handover::{MOST_MEMORY_AREAS, MemoryArea, PAGE_SIZE};
use uefi_raw::table::boot::{MemoryAttribute, MemoryDescriptor, MemoryType};

use crate::address_space::Access;
use crate::firmware::MemoryMap;

/// Whether an entry is ordinary memory. The list also holds devices and reserved addresses.
fn is_memory(entry: &MemoryDescriptor) -> bool {
    matches!(
        entry.ty,
        MemoryType::LOADER_CODE
            | MemoryType::LOADER_DATA
            | MemoryType::BOOT_SERVICES_CODE
            | MemoryType::BOOT_SERVICES_DATA
            | MemoryType::RUNTIME_SERVICES_CODE
            | MemoryType::RUNTIME_SERVICES_DATA
            | MemoryType::CONVENTIONAL
            | MemoryType::ACPI_RECLAIM
            | MemoryType::ACPI_NON_VOLATILE
    )
}

/// Whether the kernel may use the memory of an entry. What the bootloader has taken is not among
/// it: the kernel itself, its stack, its tables and the handover are there.
fn is_free(entry: &MemoryDescriptor) -> bool {
    matches!(
        entry.ty,
        MemoryType::CONVENTIONAL | MemoryType::BOOT_SERVICES_CODE | MemoryType::BOOT_SERVICES_DATA
    )
}

/// How an entry stays reachable at its real address once the kernel runs ("identity mapping"), if
/// it does: all memory, and every device area the firmware asks to keep for its restart call.
pub fn access_at_real_address(entry: &MemoryDescriptor) -> Option<Access> {
    match entry.ty {
        // The bootloader's own code still runs while the layout is switched.
        MemoryType::RUNTIME_SERVICES_CODE | MemoryType::LOADER_CODE => Some(Access::CodeAndData),
        _ if is_memory(entry) => Some(Access::Data),
        _ if entry.att.contains(MemoryAttribute::RUNTIME) => Some(Access::Device),
        _ => None,
    }
}

/// Fills in the kernel's list of memory areas, and gives their number.
///
/// The page at address zero is never free, because it is left out of the memory layout: a program
/// that uses address zero (a "null pointer") has nearly always made a mistake.
pub fn fill_areas(map: &MemoryMap, areas: &mut [MemoryArea; MOST_MEMORY_AREAS]) -> usize {
    let mut count: usize = 0;
    let mut add = |area: MemoryArea| {
        if area.page_count == 0 {
            return;
        }
        if let Some(previous) = count.checked_sub(1).map(|last| &mut areas[last])
            && previous.free == area.free
            && previous.start + previous.page_count * PAGE_SIZE == area.start
        {
            previous.page_count += area.page_count;
        } else if count < MOST_MEMORY_AREAS {
            areas[count] = area;
            count += 1;
        }
    };
    for entry in map.entries().filter(is_memory) {
        let pages_at_zero = u64::from(entry.phys_start == 0);
        add(MemoryArea {
            start: entry.phys_start,
            page_count: pages_at_zero,
            free: false,
        });
        add(MemoryArea {
            start: entry.phys_start + pages_at_zero * PAGE_SIZE,
            page_count: entry.page_count - pages_at_zero,
            free: is_free(&entry),
        });
    }
    count
}
