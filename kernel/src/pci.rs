//! The driver for the PCI bus, which connects the devices inside the PC. It only asks what is
//! there; it changes nothing.
//!
//! Every device has a place, made of a bus, a slot and a function, and describes itself in a small
//! table. Two ports lead to all these tables: one takes the place, the other gives what is there.
//!
//! The slot is officially called "device", and the table the device's "configuration space".

use shared::device_kinds::DeviceKind;
use x86_64::instructions::port::Port;

/// A device found on the bus.
#[derive(Clone, Copy)]
pub struct Device {
    /// The bus it is on. A PC has more than one when a bridge leads to others.
    pub bus: u8,
    /// Its slot on that bus, 0 to 31.
    pub slot: u8,
    /// Its function, 0 to 7: one card can hold several devices.
    pub function: u8,
    /// The number of its maker ("vendor ID"), given out by the PCI standards group.
    pub maker: u16,
    /// The maker's own number for this device ("device ID").
    pub device: u16,
    /// What it is for.
    pub kind: DeviceKind,
}

/// Looks at every possible place, in order, and gives each device found. That also finds the ones
/// behind a bridge, without having to know about bridges.
pub fn devices() -> impl Iterator<Item = Device> {
    (0..=u8::MAX).flat_map(|bus| {
        (0..32).flat_map(move |slot| {
            let functions = if has_several_functions(bus, slot) {
                8
            } else {
                1
            };
            (0..functions).filter_map(move |function| device_at(bus, slot, function))
        })
    })
}

/// Whether the card in a slot may hold more than one device. It must be asked, because a card with
/// only one may answer for all eight functions.
fn has_several_functions(bus: u8, slot: u8) -> bool {
    /// The place in the table of a byte about the table itself ("header type"), here with its three
    /// neighbours.
    const TABLE_KIND: u8 = 0x0c;
    /// The bit for "several functions" ("multi-function device"), in the third of those four bytes.
    const SEVERAL: u32 = 1 << 23;

    device_at(bus, slot, 0).is_some() && read(bus, slot, 0, TABLE_KIND) & SEVERAL != 0
}

/// Asks what is at a place.
fn device_at(bus: u8, slot: u8, function: u8) -> Option<Device> {
    /// The place in the table of the maker's and the device's numbers.
    const NUMBERS: u8 = 0x00;
    /// The place in the table of the class and the subclass, in the upper two bytes.
    const KIND: u8 = 0x08;
    /// What comes back as the maker when nothing is there.
    const NOBODY: u16 = 0xffff;

    let numbers = read(bus, slot, function, NUMBERS);
    let maker = numbers as u16;
    if maker == NOBODY {
        return None;
    }
    let [class, subclass, ..] = read(bus, slot, function, KIND).to_be_bytes();
    let kind = DeviceKind { class, subclass };
    Some(Device {
        bus,
        slot,
        function,
        maker,
        device: (numbers >> 16) as u16,
        kind,
    })
}

/// Reads four bytes from the table of the device at a place. `offset` must be a multiple of 4.
fn read(bus: u8, slot: u8, function: u8, offset: u8) -> u32 {
    /// The port that takes the place: `CONFIG_ADDRESS`.
    const PLACE_PORT: u16 = 0xcf8;
    /// The port that then gives the four bytes: `CONFIG_DATA`.
    const VALUE_PORT: u16 = 0xcfc;
    /// Marks the place as one on the PCI bus.
    const ON_THE_BUS: u32 = 1 << 31;

    let place = ON_THE_BUS
        | u32::from(bus) << 16
        | u32::from(slot) << 11
        | u32::from(function) << 8
        | u32::from(offset);
    // SAFETY: reading this part of a device's table changes nothing in the device.
    unsafe {
        Port::new(PLACE_PORT).write(place);
        Port::new(VALUE_PORT).read()
    }
}
