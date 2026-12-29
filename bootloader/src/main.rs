//! The bootloader: the UEFI program ("UEFI application") the PC's firmware starts from the USB
//! stick. It finds the kernel file, checks that it is whole, puts it in memory, collects what the
//! kernel must know, ends the firmware's control ("exit boot services") and jumps to the kernel.
//!
//! When it cannot do that, it says why on the screen and stops.

#![no_std]
#![no_main]

mod address_space;
mod counter;
mod firmware;
mod guards;
mod kernel_loading;
mod kernel_start;
mod memory_list;
mod screen;

use core::panic::PanicInfo;

use shared::cannot_start::CannotStart;
use uefi_raw::table::system::SystemTable;
use uefi_raw::{Handle, Status};

use crate::firmware::Firmware;
use crate::screen::Screen;

/// The first function ("entry point"), called by the firmware. `program` stands for this program
/// itself (its "image handle"), and `system_table`, the "UEFI system table", holds the way to
/// everything the firmware offers.
// SAFETY: no other function in the bootloader has this name.
#[unsafe(no_mangle)]
extern "efiapi" fn efi_main(program: Handle, system_table: *mut SystemTable) -> Status {
    // SAFETY: these are the very values the firmware started this program with, and its services
    // are only used until `kernel_start` ends them.
    let firmware = unsafe { Firmware::new(program, system_table) };
    let Some(screen) = screen::find(&firmware) else {
        firmware.print_message(CannotStart::NoScreen);
        stop()
    };
    let problem = match start_minos(&firmware, &screen) {
        Ok(never) => match never {},
        Err(problem) => problem,
    };
    problem.show(screen.picture());
    stop()
}

/// A type without values: a function that returns it on success never comes back when it succeeds.
enum Never {}

/// Does the whole work, one step after the other. Comes back only when a step fails.
fn start_minos(firmware: &Firmware, screen: &Screen) -> Result<Never, CannotStart> {
    let file = kernel_loading::read_file(firmware)?;
    let kernel = shared::kernel_file::check(file)?;
    kernel_start::start(firmware, screen, &kernel)
}

/// Stops the PC for good. With interrupts off, nothing of the firmware runs any more either: not
/// its watchdog, which would restart the PC after 5 minutes and wipe the message away.
fn stop() -> ! {
    loop {
        x86_64::instructions::interrupts::disable();
        x86_64::instructions::hlt();
    }
}

/// Rust's failure hook ("panic handler"), for a mistake in the bootloader's own code.
#[panic_handler]
fn stop_after_failure(_failure: &PanicInfo) -> ! {
    stop()
}
