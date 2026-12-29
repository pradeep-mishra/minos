//! The PC's memory: how much there is, and the one place that hands it out, page by page. Nothing
//! is ever given back. Almost all is taken at startup; the driver for USB takes some for a device
//! that is plugged in later, and uses the same again for the next one.
//!
//! Such a part is called a "physical memory allocator" or "page allocator". One as simple as this,
//! which only moves a mark forward, is a "bump allocator".

use shared::handover::{MemoryArea, PAGE_SIZE};

/// Hands out memory and keeps the account.
pub struct Memory {
    /// All memory, in bytes.
    total: u64,
    /// Memory nobody has taken, in bytes.
    free: u64,
    /// The first address not handed out yet. All memory comes from the largest free area.
    next: u64,
    /// The first address after that area.
    end: u64,
}

impl Memory {
    /// Starts the account from the bootloader's list.
    pub fn new(areas: &[MemoryArea]) -> Memory {
        let mut memory = Memory {
            total: 0,
            free: 0,
            next: 0,
            end: 0,
        };
        for area in areas {
            let size = area.page_count * PAGE_SIZE;
            memory.total += size;
            if area.free {
                memory.free += size;
                if size > memory.end - memory.next {
                    memory.next = area.start;
                    memory.end = area.start + size;
                }
            }
        }
        memory
    }

    /// Takes memory for `count` values, each set to `value`, for as long as minos runs. Gives
    /// nothing when there is not enough left in one piece.
    pub fn take<T: Copy>(&mut self, count: usize, value: T) -> Option<&'static mut [T]> {
        const { assert!(align_of::<T>() as u64 <= PAGE_SIZE) };

        let size = count.checked_mul(size_of::<T>())? as u64;
        let taken = size.checked_next_multiple_of(PAGE_SIZE)?;
        if taken > self.end - self.next {
            return None;
        }
        let place = self.next as *mut T;
        self.next += taken;
        self.free -= taken;
        for index in 0..count {
            // SAFETY: the bootloader says this memory is free, and it is reachable at its real
            // address. It has just been taken off the account, so nobody else gets it.
            unsafe { place.add(index).write(value) };
        }
        // SAFETY: as above, and every value has just been written.
        Some(unsafe { core::slice::from_raw_parts_mut(place, count) })
    }

    /// All of the PC's memory, in bytes.
    pub fn total(&self) -> u64 {
        self.total
    }

    /// The memory nobody has taken yet, in bytes.
    pub fn free(&self) -> u64 {
        self.free
    }
}
