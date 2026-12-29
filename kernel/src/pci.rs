//! The driver for the PCI bus, which connects the devices inside the PC. It asks what is there. The
//! only thing it ever changes are two settings of a USB controller.
//!
//! Every device has a place, made of a bus, a slot and a function, and describes itself in a small
//! table. Two ports lead to all these tables: one takes the place, the other gives what is there.
//!
//! The slot is officially called "device", and the table the device's "configuration space".

use shared::device_kinds::DeviceKind;
use shared::usb::PciPlace;
use x86_64::instructions::port::Port;

/// A device found on the bus.
#[derive(Clone, Copy)]
pub struct Device {
    /// Where it is. A PC has more than one bus when a bridge leads to others, and one card in a slot
    /// can hold several devices.
    pub place: PciPlace,
    /// The number of its maker ("vendor ID"), given out by the PCI standards group.
    pub maker: u16,
    /// The maker's own number for this device ("device ID").
    pub device: u16,
    /// What it is for.
    pub kind: DeviceKind,
    /// How it wants to be spoken to, if there are several ways for its kind ("programming
    /// interface").
    pub manner: u8,
}

/// The places in the table, always four bytes together. The names in quotes are the standard's.
mod table {
    /// The maker's and the device's numbers.
    pub const NUMBERS: u8 = 0x00;
    /// The settings in the lower half ("command"), the state in the upper ("status").
    pub const SETTINGS: u8 = 0x04;
    /// The class, the subclass and the manner, in the upper three bytes.
    pub const KIND: u8 = 0x08;
    /// A byte about the table itself ("header type"), with its three neighbours.
    pub const TABLE_KIND: u8 = 0x0c;
    /// Where the device's registers are ("base address register 0", BAR), and the upper half of
    /// that address in the four bytes after it.
    pub const REGISTERS: u8 = 0x10;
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
            (0..functions).filter_map(move |function| {
                device_at(PciPlace {
                    bus,
                    slot,
                    function,
                })
            })
        })
    })
}

/// Whether the card in a slot may hold more than one device. It must be asked, because a card with
/// only one may answer for all eight functions.
fn has_several_functions(bus: u8, slot: u8) -> bool {
    /// The bit for "several functions" ("multi-function device"), in the third of the four bytes.
    const SEVERAL: u32 = 1 << 23;

    let first = PciPlace {
        bus,
        slot,
        function: 0,
    };
    device_at(first).is_some() && read(first, table::TABLE_KIND) & SEVERAL != 0
}

/// Asks what is at a place.
fn device_at(place: PciPlace) -> Option<Device> {
    /// What comes back as the maker when nothing is there.
    const NOBODY: u16 = 0xffff;

    let numbers = read(place, table::NUMBERS);
    let maker = numbers as u16;
    if maker == NOBODY {
        return None;
    }
    let [class, subclass, manner, _] = read(place, table::KIND).to_be_bytes();
    Some(Device {
        place,
        maker,
        device: (numbers >> 16) as u16,
        kind: DeviceKind { class, subclass },
        manner,
    })
}

/// Whether the device at a place is for graphics.
pub fn is_graphics(place: PciPlace) -> bool {
    /// The class of everything that makes a picture.
    const DISPLAY: u8 = 0x03;
    device_at(place).is_some_and(|device| device.kind.class == DISPLAY)
}

/// The two settings a USB controller needs, and minos changes.
mod setting {
    /// It answers at the addresses of its registers ("memory space enable").
    pub const ANSWER: u32 = 1 << 1;
    /// It may read and write the PC's memory by itself ("bus master enable").
    pub const REACH_MEMORY: u32 = 1 << 2;
}

/// The settings of a device and its state.
pub fn settings_and_state(place: PciPlace) -> (u16, u16) {
    let both = read(place, table::SETTINGS);
    (both as u16, (both >> 16) as u16)
}

/// Lets a USB controller answer, and reach memory.
pub fn allow_access(place: PciPlace) {
    change_settings(place, |settings| {
        settings | setting::ANSWER | setting::REACH_MEMORY
    });
}

/// Takes a USB controller's access to memory away.
pub fn cut_off_from_memory(place: PciPlace) {
    change_settings(place, |settings| settings & !setting::REACH_MEMORY);
}

/// Changes the settings of a device and nothing else. The state beside them is written as zeros:
/// there a 1 would clear what it says.
fn change_settings(place: PciPlace, change: impl Fn(u32) -> u32) {
    let settings = read(place, table::SETTINGS) & 0xffff;
    write(place, table::SETTINGS, change(settings) & 0xffff);
    // Reading it back makes sure that the device has it before anything else happens.
    read(place, table::SETTINGS);
}

/// The real address of a device's registers. Gives nothing if they are not reached through memory.
pub fn registers_address(place: PciPlace) -> Option<u64> {
    /// They are reached through ports instead.
    const THROUGH_PORTS: u32 = 1 << 0;
    /// The two bits that say how long the address is, and their value for 8 bytes.
    const LENGTH: u32 = 0b11 << 1;
    const EIGHT_BYTES: u32 = 0b10 << 1;
    /// The bits that are not part of the address.
    const REMARKS: u32 = 0b1111;

    let lower = read(place, table::REGISTERS);
    if lower & THROUGH_PORTS != 0 {
        return None;
    }
    let upper = if lower & LENGTH == EIGHT_BYTES {
        read(place, table::REGISTERS + 4)
    } else {
        0
    };
    let address = u64::from(upper) << 32 | u64::from(lower & !REMARKS);
    (address != 0).then_some(address)
}

/// The port that takes a place in a table: `CONFIG_ADDRESS`.
const PLACE_PORT: u16 = 0xcf8;
/// The port that then gives or takes the four bytes: `CONFIG_DATA`.
const VALUE_PORT: u16 = 0xcfc;

/// How the first port wants to be told a device's place, and a place in its table. `offset` must be
/// a multiple of 4.
fn port_value(place: PciPlace, offset: u8) -> u32 {
    /// Marks the place as one on the PCI bus.
    const ON_THE_BUS: u32 = 1 << 31;

    ON_THE_BUS
        | u32::from(place.bus) << 16
        | u32::from(place.slot) << 11
        | u32::from(place.function) << 8
        | u32::from(offset)
}

/// Reads four bytes from the table of the device at a place.
fn read(place: PciPlace, offset: u8) -> u32 {
    // SAFETY: reading this part of a device's table changes nothing in the device.
    unsafe {
        Port::new(PLACE_PORT).write(port_value(place, offset));
        Port::new(VALUE_PORT).read()
    }
}

/// Writes four bytes there. Only `change_settings` does.
fn write(place: PciPlace, offset: u8, value: u32) {
    // SAFETY: only the two settings above are ever changed, and only for USB controllers.
    unsafe {
        Port::new(PLACE_PORT).write(port_value(place, offset));
        Port::new(VALUE_PORT).write(value);
    }
}
