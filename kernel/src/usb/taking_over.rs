//! Taking a USB controller over from the PC's firmware, and bringing it to a stop.
//!
//! The firmware has used the controller to read the stick, and may still turn the keys of a USB
//! keyboard into those of a built-in one. Two of its bytes say who owns the controller: minos sets
//! its own and waits until the firmware has cleared the other (4.22.1, 7.1). When to go on, and when
//! to stop asking, is decided in `shared::usb`.

use shared::usb::register_values::{self as values, NOBODY, PortKind};
use shared::usb::{ControllerState, PciPlace};

use super::registers::{FurtherAbility, Registers, Steering};
use crate::pci;

/// The kind of the table about ownership ("USB Legacy Support", 7.1).
const OWNERSHIP: u8 = 1;
/// The byte in it that is the firmware's ("HC BIOS Owned Semaphore"), and the one that is minos's
/// ("HC OS Owned Semaphore"). Only the lowest bit of each means anything.
const FIRMWARE_BYTE: u64 = 2;
/// See [`FIRMWARE_BYTE`].
const OWN_BYTE: u64 = 3;
/// The bit in both.
const OWNS: u8 = 1;

/// The table about ownership. A controller without one belongs to whoever starts it.
fn ownership(registers: &Registers) -> Option<FurtherAbility> {
    registers.further_abilities(OWNERSHIP).next()
}

/// Asks the firmware to let go. Whether it has is part of [`state`].
pub fn ask_firmware_to_let_go(registers: &Registers) {
    if let Some(table) = ownership(registers) {
        table.change_byte(OWN_BYTE, |byte| byte | OWNS);
    }
}

/// Makes the controller minos's, whether the firmware has let go or not, and switches off all that
/// makes it call the firmware behind minos's back.
pub fn take(registers: &Registers) {
    /// Which register of the table has the switches for that ("USBLEGCTLSTS").
    const FIRMWARE_CALLS: u64 = 1;

    if let Some(table) = ownership(registers) {
        table.change_byte(OWN_BYTE, |byte| byte | OWNS);
        table.change_byte(FIRMWARE_BYTE, |byte| byte & !OWNS);
        let calls = table.read(FIRMWARE_CALLS);
        table.write(FIRMWARE_CALLS, values::without_firmware_calls(calls));
    }
}

/// Reads the state of a controller. `registers` are missing when nobody answers there, and
/// `was_reset` says whether minos has ever ordered a reset.
///
/// Before that, a controller that is not ready may only be asked for its state (4.2). After it, the
/// register for orders says when the reset has ended (5.4.1).
pub fn state(place: PciPlace, registers: Option<&Registers>, was_reset: bool) -> ControllerState {
    let (pci_command, pci_status) = pci::settings_and_state(place);
    let status = registers.map_or(NOBODY, |registers| registers.read(Steering::Status));
    let state = match registers {
        Some(registers) if status != NOBODY => {
            let command = if values::is_not_ready(status) && !was_reset {
                0
            } else {
                registers.read(Steering::Command)
            };
            values::state(
                status,
                command,
                ownership(registers).map(|table| table.read(0)),
            )
        }
        _ => values::state(NOBODY, NOBODY, None),
    };
    ControllerState {
        pci_command,
        pci_status,
        ..state
    }
}

/// Tells the controller to stop. It may first finish what it is doing.
pub fn stop(registers: &Registers) {
    let before = registers.read(Steering::Command);
    registers.write(Steering::Command, values::to_stop(before));
}

/// Begins a reset. Only allowed once the controller has stopped (5.4.1).
pub fn reset(registers: &Registers) {
    let before = registers.read(Steering::Command);
    registers.write(Steering::Command, values::to_reset(before));
}

/// Finds the kind of a port, by its number from 1. A port no table names counts as an ordinary one.
pub fn port_kind(registers: &Registers, port: u8) -> PortKind {
    /// The kind of the tables about ports.
    const PORTS: u8 = 2;

    registers
        .further_abilities(PORTS)
        .find_map(|table| values::port_kind(port, |number| table.read(number)))
        .unwrap_or_default()
}
