//! minos itself. The bootloader jumps to [`start_kernel`], which owns the PC from then on: it
//! prepares each part once, in order, and hands over to the prompt, which never ends.
//!
//! Nothing here waits for time to pass, so the prompt appears as soon as it can.

#![no_std]
#![no_main]

mod clock;
mod commands;
mod failure_hook;
mod faults;
mod firmware;
mod keyboard;
mod memory;
mod pci;
mod processor;
mod processor_tables;
mod prompt;
mod system;
mod timer;

use shared::handover::{Handover, KernelEntry};
use shared::history::History;
use shared::text_screen::{Cell, TextScreen};

use crate::clock::Clock;
use crate::firmware::Firmware;
use crate::memory::Memory;
use crate::system::System;

/// Fails to build if [`start_kernel`] is not what the bootloader expects to call.
const _: KernelEntry = start_kernel;

/// The kernel's first function ("entry point"), called by the bootloader with its own stack already
/// in use.
// SAFETY: no other function in the kernel has this name.
#[unsafe(no_mangle)]
extern "sysv64" fn start_kernel(handover: &'static Handover) -> ! {
    // From here on a failure can be shown, so these two come first.
    failure_hook::prepare(handover);
    processor_tables::prepare(handover);

    let mut memory = Memory::new(handover.memory_areas());
    let cells = memory
        .take(TextScreen::cells_needed(&handover.picture), Cell::EMPTY)
        .expect("there is no memory for the text screen");
    let screen = TextScreen::new(handover.picture, cells);

    keyboard::prepare();
    timer::start();

    prompt::run(System {
        screen,
        history: History::new(),
        memory,
        clock: Clock::start(),
        // SAFETY: the address comes from the handover.
        firmware: unsafe { Firmware::new(handover.reset_system_address) },
    })
}

/// Stops the PC for good. The screen stays as it is.
fn stop() -> ! {
    loop {
        x86_64::instructions::interrupts::disable();
        x86_64::instructions::hlt();
    }
}
