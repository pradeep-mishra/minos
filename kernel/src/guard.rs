//! Switches off the memory guard that stands before the USB controllers ("IOMMU", Intel's "VT-d").
//!
//! The firmware may have left it on, with tables that know nothing of minos. The controllers could
//! then not reach the lists minos makes for them. Which guard matters is decided in
//! `shared::memory_guard`; the section numbers here are those of the VT-d standard, version 4.0.
//!
//! Called only once every USB controller has stopped: with the guard gone, one that still ran could
//! write to a wrong place in memory.

use shared::memory_guard::{self, Guards, Task};
use shared::text_screen::TextScreen;
use shared::usb::{GuardFacts, GuardResult, GuardState};

use crate::device_window;
use crate::pci;
use crate::usb::Usb;
use crate::waiting::Waiting;

/// Thousandths of a second a guard gets for each of the two steps.
const PATIENCE: u64 = 100;

/// Its registers, by their place. The names in quotes are the standard's.
#[derive(Clone, Copy)]
#[repr(u64)]
enum Register {
    /// What it can do: "capability", the lower half (11.4.2).
    Abilities = 0x08,
    /// Takes orders: "global command" (11.4.4.1).
    Orders = 0x18,
    /// What is switched on: "global status" (11.4.4.2).
    State = 0x1c,
    /// Keeps parts of memory from every device: "protected memory enable" (11.4.8.1).
    Protection = 0x64,
}

/// Looks at every guard, switches off those that stand before a USB controller, and tells what
/// became of each.
pub fn switch_off_for_usb(
    guards: &Guards,
    usb: &mut Usb,
    screen: &mut TextScreen,
    waiting: &Waiting,
) {
    let known = guards.as_slice();
    if known.is_empty() {
        return;
    }
    usb.decisions().begin_guards();
    usb.show(screen);
    for (index, guard) in known.iter().enumerate() {
        let task = memory_guard::task(
            guard,
            guards,
            usb.places_of_usb_3_controllers(),
            pci::is_graphics,
        );
        let Some(base) = device_window::open_for_guard(index, guard.address) else {
            continue;
        };
        let registers = Registers { base };
        let before = registers.state();
        let result = match task {
            Task::LeaveToGraphics => GuardResult::GraphicsOnly,
            Task::LeaveAlone => GuardResult::NotForUsb,
            Task::SwitchOff if !is_on(before) => GuardResult::Off,
            Task::SwitchOff => {
                registers.switch_off(waiting);
                match registers.state() {
                    after if is_on(after) => GuardResult::StillOn(after),
                    _ => GuardResult::SwitchedOff,
                }
            }
        };
        usb.decisions().add_guard(GuardFacts {
            address: guard.address,
            before,
            result,
        });
    }
    usb.decisions()
        .add_guards_left_out(guards.found - known.len());
    usb.show(screen);
}

/// Whether a guard keeps anything from the devices behind it.
fn is_on(state: GuardState) -> bool {
    state.status & GUARD != 0 || state.protects_memory
}

/// The switch for the guard itself, in its orders and in its state ("TE" and "TES").
const GUARD: u32 = 1 << 31;

/// The registers of one guard.
struct Registers {
    /// Where they begin.
    base: u64,
}

impl Registers {
    /// Reads a register.
    fn read(&self, register: Register) -> u32 {
        // SAFETY: `device_window` made this page lead to the guard, and all of `Register` exist.
        unsafe { ((self.base + register as u64) as *const u32).read_volatile() }
    }

    /// Writes a register.
    fn write(&self, register: Register, value: u32) {
        // SAFETY: as above. Only `switch_off` writes, as the standard says.
        unsafe { ((self.base + register as u64) as *mut u32).write_volatile(value) };
    }

    /// Whether this guard can keep a part of memory from every device. One that cannot has no such
    /// register ("PLMR" and "PHMR").
    fn can_protect_memory(&self) -> bool {
        const LOW_OR_HIGH_PART: u32 = 0b11 << 5;
        self.read(Register::Abilities) & LOW_OR_HIGH_PART != 0
    }

    /// Its state now.
    fn state(&self) -> GuardState {
        /// Whether memory is really kept from the devices at this moment ("PRS").
        const PROTECTS_NOW: u32 = 1 << 0;
        GuardState {
            status: self.read(Register::State),
            protects_memory: self.can_protect_memory()
                && self.read(Register::Protection) & PROTECTS_NOW != 0,
        }
    }

    /// Switches the guard off: first the protected memory, then the guard itself, each waited for.
    fn switch_off(&self, waiting: &Waiting) {
        /// The switch for protected memory ("EPM").
        const PROTECT: u32 = 1 << 31;
        /// Four bits of the state are no switches but say that something was done once: a new
        /// table was taken, or old writes were sent on ("SRTP", "SFL", "WBF", "SIRTP"). Written as
        /// 1 they would do it again.
        const DONE_ONCE: u32 = 1 << 30 | 1 << 29 | 1 << 27 | 1 << 24;

        if self.state().protects_memory {
            let settings = self.read(Register::Protection);
            self.write(Register::Protection, settings & !PROTECT);
            waiting.until(PATIENCE, || !self.state().protects_memory);
        }
        let switched_on = self.read(Register::State) & !DONE_ONCE;
        if switched_on & GUARD != 0 {
            self.write(Register::Orders, switched_on & !GUARD);
            waiting.until(PATIENCE, || self.read(Register::State) & GUARD == 0);
        }
    }
}
