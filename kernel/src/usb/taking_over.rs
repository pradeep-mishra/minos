//! Taking a USB controller over from the PC's firmware, and bringing it to a stop.
//!
//! The firmware has used the controller to read the stick, and may still turn the keys of a USB
//! keyboard into those of a built-in one. Two of its bytes say who owns the controller: minos sets
//! its own and waits until the firmware has cleared the other (4.22.1, 7.1). When to go on, and when
//! to stop asking, is decided in `shared::usb`.

use shared::usb::ControllerState;
use shared::usb::PciPlace;

use super::registers::{FurtherAbility, NOBODY, Registers, Steering, command, status};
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
/// makes it call the firmware behind minos's back ("system management interrupts", SMI, 7.1.2).
pub fn take(registers: &Registers) {
    /// Which register of the table has the switches for that ("USBLEGCTLSTS").
    const FIRMWARE_CALLS: u64 = 1;
    /// The five switches: on news, on a failure, on a change of owner, and on two changes of its
    /// settings on the PCI bus.
    const SWITCHES: u32 = 1 << 0 | 1 << 4 | 0b111 << 13;
    /// Three marks that such a thing happened. Writing 1 clears them.
    const MARKS: u32 = 0b111 << 29;
    /// Bits that must be written as 0.
    const ZEROS: u32 = 0xff << 21;

    if let Some(table) = ownership(registers) {
        table.change_byte(OWN_BYTE, |byte| byte | OWNS);
        table.change_byte(FIRMWARE_BYTE, |byte| byte & !OWNS);
        let calls = table.read(FIRMWARE_CALLS);
        table.write(FIRMWARE_CALLS, calls & !(SWITCHES | ZEROS) | MARKS);
    }
}

/// Reads the state of a controller. `registers` are missing when nobody answers there, and
/// `was_reset` says whether minos has ever ordered a reset.
///
/// Before that, a controller that is not ready may only be asked for its state (4.2). After it, the
/// register for orders says when the reset has ended (5.4.1).
pub fn state(place: PciPlace, registers: Option<&Registers>, was_reset: bool) -> ControllerState {
    let (pci_command, pci_status) = pci::settings_and_state(place);
    let silent = ControllerState {
        is_silent: true,
        command: NOBODY,
        status: NOBODY,
        pci_command,
        pci_status,
        ..ControllerState::default()
    };
    let Some(registers) = registers else {
        return silent;
    };
    let status = registers.read(Steering::Status);
    if status == NOBODY {
        return silent;
    }
    let is_not_ready = status & status::NOT_READY != 0;
    let command = if is_not_ready && !was_reset {
        0
    } else {
        registers.read(Steering::Command)
    };
    let is_resetting = command & command::RESET != 0;
    ControllerState {
        is_silent: false,
        firmware_holds_it: ownership(registers)
            .is_some_and(|table| table.read(0).to_le_bytes()[FIRMWARE_BYTE as usize] & OWNS != 0),
        is_resetting,
        is_ready: !is_resetting && !is_not_ready,
        is_stopped: status & status::STOPPED != 0,
        is_broken: status & (status::MEMORY_FAILED | status::FAILED) != 0,
        command,
        status,
        pci_command,
        pci_status,
    }
}

/// Tells the controller to stop. It may first finish what it is doing. The firmware may have let it
/// interrupt the processor; that ends here too.
pub fn stop(registers: &Registers) {
    let before = registers.read(Steering::Command);
    let without = command::RUN | command::INTERRUPT;
    registers.write(Steering::Command, before & !without);
}

/// Begins a reset. Only allowed once the controller has stopped (5.4.1).
pub fn reset(registers: &Registers) {
    let before = registers.read(Steering::Command);
    registers.write(Steering::Command, before | command::RESET);
}

/// What the controller says about one of its ports ("Supported Protocol", 7.2).
#[derive(Clone, Copy, Default)]
pub struct PortKind {
    /// Whether it is for USB 3 devices.
    pub is_usb_3: bool,
    /// The number to give when asking for a device number ("slot type").
    pub number: u8,
}

/// Finds the kind of a port, by its number from 1. A port no table names counts as an ordinary one.
pub fn port_kind(registers: &Registers, port: u8) -> PortKind {
    /// The kind of the tables about ports.
    const PORTS: u8 = 2;

    registers
        .further_abilities(PORTS)
        .find_map(|table| {
            let [_, _, _, version] = table.read(0).to_le_bytes();
            let [first, count, ..] = table.read(2).to_le_bytes();
            let is_here = port >= first && port - first < count;
            is_here.then(|| PortKind {
                is_usb_3: version >= 3,
                number: table.read(3) as u8 & 0x1f,
            })
        })
        .unwrap_or_default()
}
