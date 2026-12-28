//! What a device on the PCI bus is, in plain words. Every device gives two numbers for its kind
//! (its "class code"): a class, such as 0x02 for network, and a subclass within it.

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
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        // The numbers are given out by the PCI standards group. A subclass that is not listed gets
        // the name of its class.
        let words = match (self.class, self.subclass) {
            (0x01, 0x00) => "Storage, SCSI",
            (0x01, 0x01) => "Storage, IDE",
            (0x01, 0x04) => "Storage, RAID",
            (0x01, 0x06) => "Storage, SATA",
            (0x01, 0x07) => "Storage, SAS",
            (0x01, 0x08) => "Storage, NVMe",
            (0x01, _) => "Storage",
            (0x02, 0x00) => "Network, Ethernet",
            (0x02, _) => "Network",
            (0x03, 0x00) => "Display, VGA",
            (0x03, 0x02) => "Display, 3D",
            (0x03, _) => "Display",
            (0x04, 0x00) => "Video device",
            (0x04, 0x01 | 0x03) => "Audio device",
            (0x04, _) => "Multimedia device",
            (0x05, 0x00) => "Memory, RAM",
            (0x05, 0x01) => "Memory, flash",
            (0x05, _) => "Memory",
            (0x06, 0x00) => "Host bridge",
            (0x06, 0x01) => "ISA bridge",
            (0x06, 0x04) => "PCI bridge",
            (0x06, 0x07) => "CardBus bridge",
            (0x06, _) => "Bridge",
            (0x07, 0x00) => "Serial port",
            (0x07, 0x01) => "Parallel port",
            (0x07, 0x03) => "Modem",
            (0x07, _) => "Communication controller",
            (0x08, 0x05) => "SD card controller",
            (0x08, _) => "System device",
            (0x09, 0x00) => "Keyboard controller",
            (0x09, 0x02) => "Mouse controller",
            (0x09, _) => "Input controller",
            (0x0a, _) => "Docking station",
            (0x0b, _) => "Processor",
            (0x0c, 0x00) => "FireWire controller",
            (0x0c, 0x03) => "USB controller",
            (0x0c, 0x05) => "SMBus controller",
            (0x0c, _) => "Serial bus controller",
            (0x0d, 0x11) => "Bluetooth",
            (0x0d, _) => "Wireless controller",
            (0x10, _) => "Encryption controller",
            (0x11, _) => "Signal processing controller",
            (0x12, _) => "Processing accelerator",
            (class, _) => return write!(formatter, "Unknown kind (class {class:02x})"),
        };
        formatter.write_str(words)
    }
}
