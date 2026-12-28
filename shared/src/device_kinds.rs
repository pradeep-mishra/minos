//! What a device on the PCI bus is, in plain words. Every device gives two numbers for its kind: a
//! class, such as 0x02 for network, and a subclass within it.

use core::fmt::{self, Display, Formatter};

/// The kind of a device, as the device itself gives it. Printed, it becomes words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeviceKind {
    /// The broad kind.
    pub class: u8,
    /// The narrower kind within the class.
    pub subclass: u8,
}

impl Display for DeviceKind {
    /// Writes the kind in plain words, such as `USB controller`, or `Unknown kind (class ff)`.
    fn fmt(&self, _formatter: &mut Formatter<'_>) -> fmt::Result {
        todo!("part B")
    }
}
