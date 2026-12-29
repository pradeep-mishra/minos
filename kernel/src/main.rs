//! minos itself. The bootloader jumps to [`start_kernel`], which owns the PC from then on: it
//! prepares each part once, in order, and hands over to the prompt, which never ends.
//!
//! Only looking for USB keyboards takes time, 2 seconds at most. The prompt comes as soon as all that
//! is plugged in has been tried.

#![no_std]
#![no_main]

mod clock;
mod commands;
mod device_window;
mod failure_hook;
mod faults;
mod firmware;
mod guard;
mod keyboard;
mod keys;
mod memory;
mod pci;
mod processor;
mod processor_tables;
mod prompt;
mod system;
mod test_copy;
mod timer;
mod usb;
mod waiting;

use shared::handover::{Handover, KernelEntry};
use shared::history::History;
use shared::text_screen::{Cell, TextScreen};

use crate::clock::Clock;
use crate::firmware::Firmware;
use crate::keys::Keys;
use crate::memory::Memory;
use crate::system::System;
use crate::usb::Usb;
use crate::waiting::Waiting;

/// Whether this is the USB test copy of minos, which shows each USB step in place of the prompt.
const IS_USB_TEST_COPY: bool = cfg!(feature = "usb-test");

/// Fails to build if [`start_kernel`] is not what the bootloader expects to call.
const _: KernelEntry = start_kernel;

/// The kernel's first function ("entry point"), called by the bootloader with its own stack already
/// in use.
///
/// The order below matters. Each step can only be shown, or is only safe, because of the ones
/// before it.
// SAFETY: no other function in the kernel has this name.
#[unsafe(no_mangle)]
extern "sysv64" fn start_kernel(handover: &'static Handover) -> ! {
    // From here on a failure can be shown, so these two come first.
    failure_hook::prepare(handover);
    processor_tables::prepare(handover);
    // The bootloader has taken the memory for this, so it works before minos hands out any itself.
    // In the USB test copy each later step is on the screen before it is tried.
    // SAFETY: the bootloader took this memory for exactly so many cells, and this function runs once.
    let cells = unsafe { text_cells(handover.text_cells_address, handover.text_cell_count) };
    let mut screen = TextScreen::new(handover.picture, cells);

    // `uptime` counts from here, and so do the 2 seconds for USB.
    let clock = Clock::start();
    let waiting = Waiting::begin(handover.counter_steps_per_millisecond);
    // SAFETY: this function runs once.
    let mut usb = unsafe { Usb::new(waiting) };
    usb.show(&mut screen);

    // The firmware may still be using the USB controllers. Until they have stopped they may write
    // into memory that counts as free, so nobody gets any of that yet.
    usb.find_controllers();
    while !usb.decisions().all_have_stopped() {
        usb.look(None, &mut screen);
    }
    // Nothing writes to memory any more, so what guards it can go.
    guard::switch_off_for_usb(&handover.guards, &mut usb, &mut screen, &waiting);

    // The firmware may have passed USB keys on as if they came from the PS/2 keyboard. It has let
    // go by now, so what comes from there is real.
    usb.ps2_was_asked();
    usb.show(&mut screen);
    keyboard::prepare();
    timer::start();

    let memory = Memory::new(handover.memory_areas());
    usb.decisions().memory_is_ready();
    let mut system = System {
        screen,
        history: History::new(),
        memory,
        clock,
        // SAFETY: the address comes from the handover.
        firmware: unsafe { Firmware::new(handover.reset_system_address) },
        usb,
        keys: Keys::new(),
    };
    if IS_USB_TEST_COPY {
        test_copy::run(system)
    }
    // Looks without pause, so that the prompt comes as soon as it can.
    loop {
        let System {
            screen,
            memory,
            usb,
            ..
        } = &mut system;
        let now = usb.now();
        if usb.decisions().may_prompt_come(now) {
            break;
        }
        usb.look(Some(memory), screen);
    }
    prompt::run(system)
}

/// Makes text cells, all empty, out of the memory the bootloader took for them.
///
/// # Safety
///
/// There must be memory for `count` cells at `address`, and nobody else may use it.
unsafe fn text_cells(address: u64, count: usize) -> &'static mut [Cell] {
    let cells = address as *mut Cell;
    for index in 0..count {
        // SAFETY: as the caller promises. All memory is reachable at its real address.
        unsafe { cells.add(index).write(Cell::EMPTY) };
    }
    // SAFETY: the same, and every cell has just been filled in.
    unsafe { core::slice::from_raw_parts_mut(cells, count) }
}

/// Stops the PC for good. The screen stays as it is.
fn stop() -> ! {
    loop {
        x86_64::instructions::interrupts::disable();
        x86_64::instructions::hlt();
    }
}
