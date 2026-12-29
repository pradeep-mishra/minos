//! Builds the kernel's memory layout: which address leads to which real memory, and what may be
//! done there. The processor looks every address up in these tables.
//!
//! This is called "paging", and the tables are the "page tables". An address a program uses is a
//! "virtual address"; the real one it leads to is a "physical address".
//!
//! The tables form a tree four levels deep, with 512 entries in each table. An entry of the lowest
//! level stands for a page of 4 KB. An entry one level up can stand for a large page of 2 MB at
//! once ("huge page"), which saves a whole table. From the top down, the processor's manuals call
//! the four kinds of table PML4, PDPT, PD and PT; the `x86_64` library calls them level 4 to 1.

use shared::cannot_start::CannotStart;
use shared::handover::PAGE_SIZE;
use x86_64::structures::paging::page_table::PageTableEntry;
use x86_64::structures::paging::{PageTable, PageTableFlags};
use x86_64::{PhysAddr, VirtAddr};

use crate::firmware::Firmware;

/// Entries in a table, and so also small pages in a large one.
const TABLE_ENTRIES: u64 = 512;
/// Bytes in a large page.
const LARGE_PAGE_SIZE: u64 = TABLE_ENTRIES * PAGE_SIZE;

/// What may be done with a piece of memory.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Access {
    /// Read only.
    Constant,
    /// Read and write.
    Data,
    /// Read and run.
    Code,
    /// All three. Only for the firmware's own code, and for the bootloader while it hands over.
    CodeAndData,
    /// Read and write a device: every access goes straight to it, in order ("uncacheable").
    Device,
    /// Write a picture: writes are gathered and sent in large pieces ("write combining").
    Picture,
}

impl Access {
    /// The marks ("flags") in a table entry that stand for this. "Not runnable" is the "NX bit"
    /// ("no execute").
    fn flags(self) -> PageTableFlags {
        let present = PageTableFlags::PRESENT;
        let writable = PageTableFlags::WRITABLE;
        let not_runnable = PageTableFlags::NO_EXECUTE;
        match self {
            Access::Constant => present | not_runnable,
            Access::Data => present | writable | not_runnable,
            Access::Code => present,
            Access::CodeAndData => present | writable,
            Access::Device => {
                present
                    | writable
                    | not_runnable
                    | PageTableFlags::NO_CACHE
                    | PageTableFlags::WRITE_THROUGH
            }
            // This mark alone stands for the second of the processor's kinds of memory, which
            // `kernel_start` has set to "gather writes" (entry 1 of the PAT).
            Access::Picture => present | writable | not_runnable | PageTableFlags::WRITE_THROUGH,
        }
    }
}

/// The tables while they are being built.
pub struct AddressSpace<'a> {
    /// Gives the memory for the tables.
    firmware: &'a Firmware,
    /// Real address of the topmost table.
    top_table: u64,
}

impl<'a> AddressSpace<'a> {
    /// A layout in which no address leads anywhere yet.
    pub fn new(firmware: &'a Firmware) -> Result<AddressSpace<'a>, CannotStart> {
        Ok(AddressSpace {
            firmware,
            top_table: take_table(firmware)?,
        })
    }

    /// Real address of the topmost table, which is what the processor needs to use the layout. Its
    /// register for that is CR3.
    pub fn top_table(&self) -> u64 {
        self.top_table
    }

    /// Makes `page_count` pages from `address` on lead to ("maps" them to) the memory from
    /// `real_address` on. Both must be the start of a page.
    pub fn map(
        &mut self,
        address: u64,
        real_address: u64,
        page_count: u64,
        access: Access,
    ) -> Result<(), CannotStart> {
        let mut done = 0;
        while done < page_count {
            let from = address + done * PAGE_SIZE;
            let to = real_address + done * PAGE_SIZE;
            let large = from.is_multiple_of(LARGE_PAGE_SIZE)
                && to.is_multiple_of(LARGE_PAGE_SIZE)
                && page_count - done >= TABLE_ENTRIES;
            let entry = self.entry(from, large)?;
            if large {
                entry.set_addr(
                    PhysAddr::new(to),
                    access.flags() | PageTableFlags::HUGE_PAGE,
                );
                done += TABLE_ENTRIES;
            } else {
                entry.set_addr(PhysAddr::new(to), access.flags());
                done += 1;
            }
        }
        Ok(())
    }

    /// Adds all tables for a stretch of addresses that lead nowhere yet, so that the kernel only has
    /// to fill in the last entries. Both numbers must be multiples of 2 MB.
    pub fn leave_empty(&mut self, address: u64, size: u64) -> Result<(), CannotStart> {
        for start in (address..address + size).step_by(LARGE_PAGE_SIZE as usize) {
            self.entry(start, false)?;
        }
        Ok(())
    }

    /// Finds the entry for an address, in the lowest level or, for a large page, one above it. On
    /// the way down it adds the tables that are not there yet.
    fn entry(&mut self, address: u64, large: bool) -> Result<&mut PageTableEntry, CannotStart> {
        let address = VirtAddr::new(address);
        let upper_levels = [address.p4_index(), address.p3_index(), address.p2_index()];
        let (steps, last) = if large {
            (&upper_levels[..2], address.p2_index())
        } else {
            (&upper_levels[..], address.p1_index())
        };
        let mut table = table_at(self.top_table);
        for &index in steps {
            let entry = &mut table[index];
            if entry.is_unused() {
                // What may be done is decided in the last entry; the ones above allow everything.
                let everything = PageTableFlags::PRESENT | PageTableFlags::WRITABLE;
                entry.set_addr(PhysAddr::new(take_table(self.firmware)?), everything);
            }
            table = table_at(entry.addr().as_u64());
        }
        Ok(&mut table[last])
    }
}

/// The table at a real address, which must come from [`take_table`].
fn table_at<'a>(address: u64) -> &'a mut PageTable {
    // SAFETY: `take_table` made a whole table there and nothing gives the memory back. The one
    // caller, `AddressSpace::entry`, goes down the tree one table at a time, so there is never a
    // second reference to the same table.
    unsafe { &mut *(address as *mut PageTable) }
}

/// Takes memory for a table and empties it.
fn take_table(firmware: &Firmware) -> Result<u64, CannotStart> {
    let address = firmware.take_pages(1)?;
    // SAFETY: the page was just taken for this, and a table is exactly one page.
    unsafe { (address as *mut PageTable).write(PageTable::new()) };
    Ok(address)
}
