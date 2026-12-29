//! The way to the registers of devices that are reached through memory addresses ("memory-mapped
//! I/O"): USB controllers and memory guards.
//!
//! Such a register looks like a place in memory, but behind the address is a device. The bootloader
//! left an empty stretch of addresses for them, with all tables of the memory layout ready but
//! nothing in their last entries. Here the kernel fills those in, once it knows a device's real
//! address.

use shared::handover::{DEVICE_WINDOW_ADDRESS, DEVICE_WINDOW_SIZE, PAGE_SIZE};
use shared::memory_guard::MOST_GUARDS;
use shared::usb::MOST_CONTROLLERS;
use x86_64::instructions::tlb;
use x86_64::registers::control::Cr3;
use x86_64::structures::paging::{PageTable, PageTableFlags};
use x86_64::{PhysAddr, VirtAddr};

/// Bytes kept for the registers of one USB controller. No controller has more.
pub const CONTROLLER_SIZE: u64 = 64 * 1024;
/// Where in the stretch the memory guards begin: after room for 16 controllers.
const GUARDS_START: u64 = 1024 * 1024;

const _: () = assert!(MOST_CONTROLLERS as u64 * CONTROLLER_SIZE <= GUARDS_START);
const _: () = assert!(GUARDS_START + MOST_GUARDS as u64 * PAGE_SIZE <= DEVICE_WINDOW_SIZE);

/// Makes the registers of a USB controller reachable, and gives their address. `index` counts the
/// controllers from 0. Gives nothing if `real_address` cannot be one.
pub fn open_for_controller(index: usize, real_address: u64) -> Option<u64> {
    open(
        index as u64 * CONTROLLER_SIZE,
        real_address,
        CONTROLLER_SIZE / PAGE_SIZE,
    )
}

/// The same for a memory guard, whose registers minos needs only the first page of.
pub fn open_for_guard(index: usize, real_address: u64) -> Option<u64> {
    open(GUARDS_START + index as u64 * PAGE_SIZE, real_address, 1)
}

/// Makes some pages of the stretch lead to a device.
fn open(place: u64, real_address: u64, page_count: u64) -> Option<u64> {
    if real_address == 0 || !real_address.is_multiple_of(PAGE_SIZE) {
        return None;
    }
    let address = DEVICE_WINDOW_ADDRESS + place;
    for offset in (0..page_count * PAGE_SIZE).step_by(PAGE_SIZE as usize) {
        let page = VirtAddr::new(address + offset);
        let real_page = PhysAddr::try_new(real_address.checked_add(offset)?).ok()?;
        // Every access goes straight to the device, one by one and in order ("uncacheable").
        let flags = PageTableFlags::PRESENT
            | PageTableFlags::WRITABLE
            | PageTableFlags::NO_EXECUTE
            | PageTableFlags::NO_CACHE
            | PageTableFlags::WRITE_THROUGH;
        // SAFETY: the page is inside the stretch, and `last_table` has the entry for it. The tables
        // are ordinary memory, reachable at their real addresses, and nobody else uses them now.
        let table = unsafe { &mut *last_table(page) };
        table[page.p1_index()].set_addr(real_page, flags);
        tlb::flush(page);
    }
    Some(address)
}

/// The lowest table for an address inside the stretch. The processor's register CR3 says where the
/// topmost is; each leads to the next.
fn last_table(address: VirtAddr) -> *mut PageTable {
    let mut table = Cr3::read().0.start_address().as_u64() as *mut PageTable;
    for index in [address.p4_index(), address.p3_index(), address.p2_index()] {
        // SAFETY: the bootloader made all three upper tables for the whole stretch.
        let upper = unsafe { &*table };
        table = upper[index].addr().as_u64() as *mut PageTable;
    }
    table
}
