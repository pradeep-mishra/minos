//! Finds the PC's memory guards ("IOMMU", Intel's "VT-d"). The firmware describes them in one of its
//! tables, which only the bootloader can find: UEFI tells it where the first of them is.
//!
//! These tables are known as the "ACPI tables". The first one leads to a list of all others, and
//! each begins with four letters that say what it is. The one about memory guards is `DMAR`. What
//! stands in it is worked out in `shared::memory_guard`.

use shared::memory_guard::{self, Guards};
use uefi_raw::table::configuration::ConfigurationTable;

use crate::firmware::Firmware;

/// Bytes every table begins with: its name, its length, its maker.
const HEAD_SIZE: usize = 36;
/// No table is longer than this. A larger number is a mistake in the table.
const LONGEST: usize = 1024 * 1024;

/// All memory guards of this PC. None if it has none, or says nothing about them.
pub fn find(firmware: &Firmware) -> Guards {
    guards_table(firmware)
        .map(memory_guard::read_table)
        .unwrap_or_default()
}

/// Follows the tables to the one about memory guards.
fn guards_table(firmware: &Firmware) -> Option<&'static [u8]> {
    // The newer first table also leads to a list with addresses of 8 bytes, the older only to one
    // with addresses of 4 ("XSDT" and "RSDT").
    let (list, address_size) = if let Some(first) = firmware.table(&ConfigurationTable::ACPI2_GUID)
    {
        // SAFETY: the firmware says that its first table is here; this field ends at byte 32.
        let list = unsafe { (first as *const u8).add(24).cast::<u64>().read_unaligned() };
        (list, 8)
    } else {
        let first = firmware.table(&ConfigurationTable::ACPI_GUID)?;
        // SAFETY: as above; the older table is 20 bytes long, and this field is its last.
        let list = unsafe { (first as *const u8).add(16).cast::<u32>().read_unaligned() };
        (u64::from(list), 4)
    };
    table_at(list)?[HEAD_SIZE..]
        .chunks_exact(address_size)
        .filter_map(|bytes| {
            let mut address = [0; 8];
            address[..address_size].copy_from_slice(bytes);
            table_at(u64::from_le_bytes(address))
        })
        .find(|table| table.starts_with(b"DMAR"))
}

/// The whole table at an address, if one is really there: its length makes sense, and all its bytes
/// add up to 0, as the standard asks.
fn table_at(address: u64) -> Option<&'static [u8]> {
    if address == 0 {
        return None;
    }
    let start = address as *const u8;
    // SAFETY: the address comes from the firmware's own tables, which it keeps in memory that is
    // reachable at its real address. The length stands at byte 4 of every table.
    let length = unsafe { start.add(4).cast::<u32>().read_unaligned() } as usize;
    if !(HEAD_SIZE..=LONGEST).contains(&length) {
        return None;
    }
    // SAFETY: as above, and the table says that it is this long. Nothing changes it.
    let table = unsafe { core::slice::from_raw_parts(start, length) };
    let sum = table
        .iter()
        .fold(0, |sum: u8, &byte| sum.wrapping_add(byte));
    (sum == 0).then_some(table)
}
