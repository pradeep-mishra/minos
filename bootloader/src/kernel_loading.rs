//! Reads the kernel file from the stick minos was started from, and puts its parts ("ELF segments")
//! into memory. The firmware itself knows how to read the stick's file system, FAT32.

use core::ptr::null_mut;

use shared::cannot_start::CannotStart;
use shared::handover::PAGE_SIZE;
use shared::kernel_file::Segment;
use uefi_raw::Status;
use uefi_raw::protocol::file_system::{
    FileAttribute, FileMode, FileProtocolV1, SimpleFileSystemProtocol,
};
use uefi_raw::protocol::loaded_image::LoadedImageProtocol;

use crate::firmware::Firmware;

/// The kernel file's name in the first folder ("root directory"), one 16-bit number per character
/// ("UTF-16") and a zero at the end, as the firmware wants it.
const KERNEL_FILE_NAME: [u16; 11] = {
    let name = b"KERNEL.ELF";
    let mut wide = [0; 11];
    let mut index = 0;
    while index < name.len() {
        wide[index] = name[index] as u16;
        index += 1;
    }
    wide
};

/// Reads the whole kernel file. It is opened for reading only: minos never writes to a disk.
pub fn read_file(firmware: &Firmware) -> Result<&'static [u8], CannotStart> {
    let folder = open_first_folder(firmware).ok_or(CannotStart::FirmwareRefused)?;
    let mut file: *mut FileProtocolV1 = null_mut();
    // SAFETY: `folder` is an open folder, the name ends in a zero, and both live through the call.
    let status = unsafe {
        ((*folder).open)(
            folder,
            &mut file,
            KERNEL_FILE_NAME.as_ptr(),
            FileMode::READ,
            FileAttribute::empty(),
        )
    };
    match status {
        Status::SUCCESS => {}
        Status::NOT_FOUND => return Err(CannotStart::KernelMissing),
        _ => return Err(CannotStart::KernelDamaged),
    }

    let length = length_of(file).ok_or(CannotStart::KernelDamaged)?;
    let address = firmware.take_pages(length.div_ceil(PAGE_SIZE as usize).max(1))?;
    let mut read = 0;
    while read < length {
        let mut amount = length - read;
        // SAFETY: `file` is open, and from this place on there are `amount` bytes left of the
        // memory just taken.
        let status =
            unsafe { ((*file).read)(file, &mut amount, (address as usize + read) as *mut _) };
        if !status.is_success() {
            return Err(CannotStart::KernelDamaged);
        }
        if amount == 0 {
            break;
        }
        read += amount;
    }
    // SAFETY: the memory was taken for this file, `read` bytes of it are filled, and nothing
    // changes them any more.
    Ok(unsafe { core::slice::from_raw_parts(address as *const u8, read) })
}

/// Opens the first folder of the stick this program was started from.
fn open_first_folder(firmware: &Firmware) -> Option<*mut FileProtocolV1> {
    let own_image: *mut LoadedImageProtocol = firmware.own_interface(&LoadedImageProtocol::GUID)?;
    // SAFETY: the firmware gave this as the description of this program, and keeps it in place.
    let stick = unsafe { (*own_image).device_handle };
    let files: *mut SimpleFileSystemProtocol =
        firmware.interface(stick, &SimpleFileSystemProtocol::GUID)?;
    let mut folder = null_mut();
    // SAFETY: the firmware gave this as the stick's file system.
    let status = unsafe { ((*files).open_volume)(files, &mut folder) };
    status.is_success().then_some(folder)
}

/// Finds out how long an open file is: goes to its end, asks where that is, and goes back.
fn length_of(file: *mut FileProtocolV1) -> Option<usize> {
    /// The firmware takes this place to mean the end of the file.
    const END: u64 = u64::MAX;

    let mut length = 0;
    // SAFETY: the caller has just opened `file`, and `length` lives through the calls.
    let statuses = unsafe {
        [
            ((*file).set_position)(file, END),
            ((*file).get_position)(file, &mut length),
            ((*file).set_position)(file, 0),
        ]
    };
    statuses
        .iter()
        .all(|status| status.is_success())
        .then_some(length as usize)
}

/// Puts one part of the kernel into memory of its own, and gives the real ("physical") address of
/// that. What the file does not fill is set to zero; that is the part linkers call `.bss`.
pub fn load(firmware: &Firmware, segment: &Segment) -> Result<u64, CannotStart> {
    let page_count = segment.memory_size.div_ceil(PAGE_SIZE) as usize;
    let address = firmware.take_pages(page_count)?;
    // SAFETY: the memory was just taken for this and nobody else knows of it.
    let memory = unsafe {
        core::slice::from_raw_parts_mut(address as *mut u8, page_count * PAGE_SIZE as usize)
    };
    let (contents, rest) = memory.split_at_mut(segment.contents.len());
    contents.copy_from_slice(segment.contents);
    rest.fill(0);
    Ok(address)
}
