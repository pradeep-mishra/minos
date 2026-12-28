//! The driver for the PCI bus, which connects the devices inside the PC. It only asks what is
//! there; it changes nothing.

use shared::device_kinds::DeviceKind;

/// A device found on the bus.
#[derive(Clone, Copy)]
pub struct Device {
    /// The bus it is on. A PC has more than one when a bridge leads to others.
    pub bus: u8,
    /// Its slot on that bus, 0 to 31.
    pub slot: u8,
    /// Its function, 0 to 7: one card can hold several devices.
    pub function: u8,
    /// The number of its maker, given out by the PCI standards group.
    pub maker: u16,
    /// The maker's own number for this device.
    pub device: u16,
    /// What it is for.
    pub kind: DeviceKind,
}

/// Looks at every possible place, in order, and gives each device found.
pub fn devices() -> impl Iterator<Item = Device> {
    core::iter::from_fn(|| todo!("part A"))
}
