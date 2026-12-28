//! The processor's own timer. It interrupts the main loop at least 80 times a second, so that the
//! keyboard is looked at often enough. It is never used to tell the time.
//!
//! The timer is part of the "local APIC", a small unit inside every 64-bit processor that also
//! delivers its interrupts. Older processors reach the unit's registers through memory ("xAPIC");
//! the firmware may have switched a newer one to a faster way ("x2APIC"), through "model-specific
//! registers" (MSRs). Both are used here as they are found.

use core::arch::naked_asm;

use shared::handover::TIMER_REGISTERS_ADDRESS;
use x86_64::VirtAddr;
use x86_64::instructions::interrupts;
use x86_64::instructions::port::Port;
use x86_64::registers::model_specific::{ApicBase, ApicBaseFlags, Msr};
use x86_64::structures::idt::InterruptDescriptorTable;

use crate::keyboard;

/// The timer's interrupt number ("vector"). The first 32 numbers belong to the processor's faults.
const TIMER_INTERRUPT: u8 = 32;
/// The number for interrupts that were taken back at the last moment ("spurious interrupts").
const TAKEN_BACK_INTERRUPT: u8 = 255;

/// What the timer counts down from, again and again. On a timer of 24 MHz that gives 100 looks a
/// second; the slowest known, 19.2 MHz, gives 80. Faster ones only look more often, which does no
/// harm. A fixed number needs no measuring at startup, which would mean waiting.
const COUNT: u32 = 24_000_000 / 100;

/// The unit's registers, by their place in memory. The names in quotes are the manuals'.
#[derive(Clone, Copy)]
#[repr(u32)]
enum Register {
    /// Written when an interrupt has been dealt with: "EOI".
    EndOfInterrupt = 0x0b0,
    /// Switches the whole unit on: "spurious interrupt vector register".
    Switch = 0x0f0,
    /// What the timer does when it reaches zero: "LVT timer register".
    TimerAction = 0x320,
    /// What the timer counts down from: "initial count". Writing it starts the timer.
    TimerCount = 0x380,
    /// By how much the timer's clock is slowed down: "divide configuration".
    TimerDivider = 0x3e0,
}

/// Writes one of the unit's registers.
fn write(register: Register, value: u32) {
    /// Where the registers start in the newer way; each takes 1 place there instead of 16.
    const FIRST_IN_NEWER_WAY: u32 = 0x800;

    let place = register as u32;
    if ApicBase::read().1.contains(ApicBaseFlags::X2APIC_ENABLE) {
        let mut register = Msr::new(FIRST_IN_NEWER_WAY + place / 16);
        // SAFETY: the unit was just seen to use the newer way, and all of `Register` exist there.
        unsafe { register.write(u64::from(value)) };
    } else {
        let address = TIMER_REGISTERS_ADDRESS + u64::from(place);
        // SAFETY: the bootloader made this page lead to the unit's registers.
        unsafe { (address as *mut u32).write_volatile(value) };
    }
}

/// Tells the processor what to call when the timer interrupts. Called at startup, while the table
/// is not in use yet.
///
/// Every number above the faults gets the same function, so that a stray interrupt from a device
/// only causes one more look at the keyboard.
pub fn add_handler(handlers: &mut InterruptDescriptorTable) {
    let address = VirtAddr::new(handle_interrupt as *const () as u64);
    for handler in handlers.slice_mut(TIMER_INTERRUPT..) {
        // SAFETY: `handle_interrupt` keeps all registers and returns as a handler must.
        unsafe { handler.set_handler_addr(address) };
    }
}

/// Starts the timer and allows interrupts. From then on the keyboard's codes are collected.
pub fn start() {
    /// Bit 8 of the switch register.
    const ON: u32 = 1 << 8;
    /// Bit 17 of the action register: start again after reaching zero ("periodic mode").
    const AGAIN_AND_AGAIN: u32 = 1 << 17;
    /// The divider's odd way to write "by one".
    const FULL_SPEED: u32 = 0b1011;

    silence_old_interrupts();
    write(Register::Switch, ON | u32::from(TAKEN_BACK_INTERRUPT));
    write(Register::TimerDivider, FULL_SPEED);
    write(
        Register::TimerAction,
        AGAIN_AND_AGAIN | u32::from(TIMER_INTERRUPT),
    );
    write(Register::TimerCount, COUNT);
    interrupts::enable();
}

/// Tells the PC's two old interrupt controllers to let nothing through. minos uses no device that
/// interrupts, and their numbers would be taken for faults. Each is a "programmable interrupt
/// controller" (PIC), of the kind called 8259.
fn silence_old_interrupts() {
    /// Where each controller takes the list of what to hold back ("interrupt mask").
    const HOLD_BACK_PORTS: [u16; 2] = [0x21, 0xa1];
    /// One bit for each of a controller's 8 lines.
    const EVERYTHING: u8 = 0xff;

    for port in HOLD_BACK_PORTS {
        // SAFETY: these ports only change which interrupts come through.
        unsafe { Port::new(port).write(EVERYTHING) };
    }
}

/// What the processor calls when the timer interrupts.
///
/// An interrupt can come between any two instructions, so every register must be left as it was.
/// Rust functions save half of them; this saves the other half around the call. The kernel is
/// built without the registers for fractions, so those need no saving.
// SAFETY: the instructions below are the whole function. They leave every register and the stack as
// they found them, and end with the return that belongs to an interrupt.
#[unsafe(naked)]
extern "sysv64" fn handle_interrupt() {
    naked_asm!(
        "push rax",
        "push rcx",
        "push rdx",
        "push rsi",
        "push rdi",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "cld",
        "call {tick}",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rdi",
        "pop rsi",
        "pop rdx",
        "pop rcx",
        "pop rax",
        "iretq",
        tick = sym tick,
    )
}

/// One look at the keyboard.
extern "sysv64" fn tick() {
    keyboard::collect_codes();
    write(Register::EndOfInterrupt, 0);
}
