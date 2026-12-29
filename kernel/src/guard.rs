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
    // Those the PC has but minos cannot look at.
    let mut left_out = guards.found - known.len();
    for (index, guard) in known.iter().enumerate() {
        let task = memory_guard::task(
            guard,
            guards,
            usb.places_of_usb_3_controllers(),
            pci::is_graphics,
        );
        let Some(base) = device_window::open_for_guard(index, guard.address) else {
            left_out += 1;
            continue;
        };
        let registers = Registers { base };
        let before = registers.state();
        let tell = |usb: &mut Usb, result| {
            usb.decisions().add_guard(GuardFacts {
                address: guard.address,
                before,
                result,
            });
        };
        let result = match task {
            Task::LeaveToGraphics => GuardResult::GraphicsOnly,
            Task::LeaveAlone => GuardResult::NotForUsb,
            Task::SwitchOff if !memory_guard::is_on(before) => GuardResult::Off,
            Task::SwitchOff => {
                // If the PC stops here, its screen says which guard it was and how it stood.
                tell(usb, GuardResult::AboutToBeSwitchedOff);
                usb.show(screen);
                registers.switch_off(waiting);
                match registers.state() {
                    after if memory_guard::is_on(after) => GuardResult::StillOn(after),
                    _ => GuardResult::SwitchedOff,
                }
            }
        };
        tell(usb, result);
    }
    usb.decisions().add_guards_left_out(left_out);
    usb.show(screen);
}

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

    /// Its state now.
    fn state(&self) -> GuardState {
        let abilities = self.read(Register::Abilities);
        // One that cannot keep memory from every device has no such register.
        let protection =
            memory_guard::can_protect_memory(abilities).then(|| self.read(Register::Protection));
        memory_guard::state(self.read(Register::State), protection)
    }

    /// Switches the guard off: first the protected memory, then the guard itself, each waited for.
    fn switch_off(&self, waiting: &Waiting) {
        if self.state().protects_memory {
            let settings = self.read(Register::Protection);
            let without = memory_guard::without_protection(settings);
            self.write(Register::Protection, without);
            waiting.until(PATIENCE, || !self.state().protects_memory);
        }
        let status = self.read(Register::State);
        if memory_guard::is_guarding(status) {
            self.write(
                Register::Orders,
                memory_guard::order_to_stop_guarding(status),
            );
            waiting.until(PATIENCE, || {
                !memory_guard::is_guarding(self.read(Register::State))
            });
        }
    }
}
