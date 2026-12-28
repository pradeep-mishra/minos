//! The bootloader: the UEFI program the PC's firmware starts from the USB stick. It finds the
//! kernel file, checks that it is whole, puts it in memory, collects what the kernel must know,
//! ends the firmware's control and jumps to the kernel.

#![no_std]
#![no_main]

use core::panic::PanicInfo;

use uefi_raw::table::system::SystemTable;
use uefi_raw::{Handle, Status};

/// The first function, called by the firmware. `program` stands for this program itself, and
/// `system_table` holds the way to everything the firmware offers.
// SAFETY: no other function in the bootloader has this name.
#[unsafe(no_mangle)]
extern "efiapi" fn efi_main(_program: Handle, _system_table: *mut SystemTable) -> Status {
    Status::UNSUPPORTED
}

/// Rust's failure hook: stops the PC here for good.
#[panic_handler]
fn stop_after_failure(_failure: &PanicInfo) -> ! {
    loop {
        x86_64::instructions::hlt();
    }
}
