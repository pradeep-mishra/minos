//! The registers of a USB controller: the places through which minos and the controller talk to each
//! other directly. Everything else goes through lists in memory, see `lists`.
//!
//! There are four groups of them. The first says what the controller can do and where the other
//! three begin: the ones that steer it ("operational"), the ones that belong to its list of news
//! ("runtime"), and one for each device, which tells the controller that there is new work
//! ("doorbells"). The numbers in brackets are sections of the standard, "xHCI 1.2".

use shared::usb::entries::PortState;

use crate::device_window::CONTROLLER_SIZE;

/// What every register reads when nobody answers there.
pub const NOBODY: u32 = u32::MAX;

/// Registers of the first group, by their place (5.3).
pub mod ability {
    /// Where the second group begins, in the lowest byte ("CAPLENGTH").
    pub const LENGTH: u64 = 0x00;
    /// How many devices and ports there can be ("HCSPARAMS1").
    pub const COUNTS: u64 = 0x04;
    /// How many working pages it wants ("HCSPARAMS2").
    pub const MEMORY: u64 = 0x08;
    /// How it wants its entries, and where its further abilities stand ("HCCPARAMS1").
    pub const KINDS: u64 = 0x10;
    /// Where the doorbells begin ("DBOFF").
    pub const DOORBELLS: u64 = 0x14;
    /// Where the runtime registers begin ("RTSOFF").
    pub const RUNTIME: u64 = 0x18;
}

/// Registers of the second group, by their place in it (5.4).
#[derive(Clone, Copy)]
#[repr(u64)]
pub enum Steering {
    /// Takes orders ("USBCMD").
    Command = 0x00,
    /// Tells the controller's state ("USBSTS").
    Status = 0x04,
    /// The sizes of memory pages it knows ("PAGESIZE").
    PageSizes = 0x08,
    /// Where the list of orders is, and whether it is being worked on ("CRCR").
    OrderList = 0x18,
    /// Where the table of devices is ("DCBAAP").
    DeviceTable = 0x30,
    /// How many devices minos will use ("CONFIG").
    DeviceCount = 0x38,
}

/// Registers of the third group, by their place in it: those of the first and only list of news
/// ("interrupter 0", 5.5.2).
#[derive(Clone, Copy)]
#[repr(u64)]
pub enum News {
    /// How many pieces the list has ("ERSTSZ").
    PieceCount = 0x28,
    /// Where the table of the pieces is ("ERSTBA").
    Pieces = 0x30,
    /// How far minos has read ("ERDP").
    ReadUpTo = 0x38,
}

/// Bits of the register that takes orders (5.4.1).
pub mod command {
    /// Run ("R/S").
    pub const RUN: u32 = 1 << 0;
    /// Reset yourself ("HCRST"). Reads 1 until the reset has ended.
    pub const RESET: u32 = 1 << 1;
    /// Interrupt the processor ("INTE"). minos looks by itself instead.
    pub const INTERRUPT: u32 = 1 << 2;
}

/// Bits of the register that tells the state (5.4.2).
pub mod status {
    /// It has stopped ("HCH").
    pub const STOPPED: u32 = 1 << 0;
    /// It failed while it used the PC's memory ("HSE").
    pub const MEMORY_FAILED: u32 = 1 << 2;
    /// It is not ready ("CNR"): until this is over, nothing but this register may be used.
    pub const NOT_READY: u32 = 1 << 11;
    /// It failed inside ("HCE").
    pub const FAILED: u32 = 1 << 12;
}

/// The way to the registers of one controller.
#[derive(Clone, Copy)]
pub struct Registers {
    /// The address of the first group.
    base: u64,
    /// The address of the second.
    steering: u64,
    /// The address of the third.
    runtime: u64,
    /// The address of the doorbells.
    doorbells: u64,
}

/// Why the way to the registers could not be found.
pub enum NoWay {
    /// Nobody answers there.
    Silent,
    /// What stands there makes no sense.
    Senseless,
}

impl Registers {
    /// Finds the four groups. `base` is where `device_window` made the controller reachable.
    pub fn find(base: u64) -> Result<Registers, NoWay> {
        /// Bytes the largest second group takes: its own and those of 255 ports.
        const STEERING_SIZE: u64 = PORTS + 256 * PORT_SIZE;
        /// Bytes of the third group minos uses.
        const RUNTIME_SIZE: u64 = 0x40;
        /// Bytes of 256 doorbells.
        const DOORBELLS_SIZE: u64 = 256 * 4;

        let first = read(base + ability::LENGTH);
        if first == NOBODY {
            return Err(NoWay::Silent);
        }
        // The lowest bits of the last two mean nothing yet.
        let steering = u64::from(first & 0xff);
        let runtime = u64::from(read(base + ability::RUNTIME) & !0x1f);
        let doorbells = u64::from(read(base + ability::DOORBELLS) & !0b11);
        let fits = steering + STEERING_SIZE <= CONTROLLER_SIZE
            && runtime + RUNTIME_SIZE <= CONTROLLER_SIZE
            && doorbells + DOORBELLS_SIZE <= CONTROLLER_SIZE;
        if steering == 0 || runtime == 0 || doorbells == 0 || !fits {
            return Err(NoWay::Senseless);
        }
        Ok(Registers {
            base,
            steering: base + steering,
            runtime: base + runtime,
            doorbells: base + doorbells,
        })
    }

    /// Reads a register of the first group, by its place.
    pub fn ability(&self, place: u64) -> u32 {
        read(self.base + place)
    }

    /// Reads a register of the second group.
    pub fn read(&self, register: Steering) -> u32 {
        read(self.steering + register as u64)
    }

    /// Writes a register of the second group.
    pub fn write(&self, register: Steering, value: u32) {
        write(self.steering + register as u64, value);
    }

    /// Writes an address into two registers of the second group, side by side.
    pub fn write_address(&self, register: Steering, value: u64) {
        write_both_halves(self.steering + register as u64, value);
    }

    /// Writes a register of the third group.
    pub fn write_news(&self, register: News, value: u32) {
        write(self.runtime + register as u64, value);
    }

    /// Writes an address into two registers of the third group.
    pub fn write_news_address(&self, register: News, value: u64) {
        write_both_halves(self.runtime + register as u64, value);
    }

    /// Tells the controller that there is new work: with `device` 0 and `channel` 0 in the list of
    /// orders, else in the list of a device's channel ("rings the doorbell", 5.6).
    pub fn ring(&self, device: u8, channel: u8) {
        write(self.doorbells + u64::from(device) * 4, channel.into());
    }

    /// The state of a port, by its number from 1.
    pub fn port(&self, port: u8) -> PortState {
        PortState(read(self.port_address(port)))
    }

    /// Writes a port's register. What to write comes from [`PortState`].
    pub fn write_port(&self, port: u8, value: u32) {
        write(self.port_address(port), value);
    }

    /// Where the register of a port is.
    fn port_address(&self, port: u8) -> u64 {
        self.steering + PORTS + u64::from(port.saturating_sub(1)) * PORT_SIZE
    }

    /// How many ports there are.
    pub fn port_count(&self) -> u8 {
        (self.ability(ability::COUNTS) >> 24) as u8
    }

    // The further abilities, a chain of small tables behind the registers (7).

    /// Finds the places of all tables of one kind.
    pub fn further_abilities(&self, kind: u8) -> impl Iterator<Item = FurtherAbility> {
        /// More tables than any controller has, so that a chain without end does no harm.
        const MOST: usize = 256;

        let all = *self;
        // The chain gives distances in steps of 4 bytes. The first counts from the base, each
        // other from the table before it, and 0 ends the chain.
        let first = u64::from(self.ability(ability::KINDS) >> 16) * 4;
        let step = move |place: u64, distance: u64| {
            let next = place + distance;
            (distance != 0 && next + FurtherAbility::SIZE <= CONTROLLER_SIZE).then_some(next)
        };
        core::iter::successors(step(0, first), move |&place| {
            let distance = all.ability(place) >> 8 & 0xff;
            step(place, u64::from(distance) * 4)
        })
        .take(MOST)
        .filter(move |&place| all.ability(place) as u8 == kind)
        .map(move |place| FurtherAbility {
            address: all.base + place,
        })
    }
}

/// Where the ports begin in the second group (5.4.8).
const PORTS: u64 = 0x400;
/// Bytes from one port to the next.
const PORT_SIZE: u64 = 0x10;

/// One of the tables behind the registers.
#[derive(Clone, Copy)]
pub struct FurtherAbility {
    /// Where it begins.
    address: u64,
}

impl FurtherAbility {
    /// Bytes minos reads of one.
    const SIZE: u64 = 0x10;

    /// Reads one of its registers, by its number from 0.
    pub fn read(&self, number: u64) -> u32 {
        read(self.address + number * 4)
    }

    /// Writes one of its registers.
    pub fn write(&self, number: u64, value: u32) {
        write(self.address + number * 4, value);
    }

    /// Changes one byte of its first register, and leaves the bytes beside it alone.
    pub fn change_byte(&self, place: u64, change: impl Fn(u8) -> u8) {
        let byte = (self.address + place) as *mut u8;
        // SAFETY: `Registers::further_abilities` found this table inside the registers. The only
        // table this is used for allows single bytes to be read and written (7.1.1).
        unsafe { byte.write_volatile(change(byte.read_volatile())) };
    }
}

/// Reads a register. `address` must be inside a stretch `device_window` has opened.
fn read(address: u64) -> u32 {
    // SAFETY: every caller stays inside the 64 KB that lead to the controller's registers. Reading
    // any of the ones minos uses changes nothing.
    unsafe { (address as *const u32).read_volatile() }
}

/// Writes a register. The same holds as for [`read`].
fn write(address: u64, value: u32) {
    // SAFETY: as above. What each write means is explained where it is made. The compiler may not
    // move a write to memory behind this one, and neither does the processor, so a controller that
    // is told of new work finds it complete.
    unsafe {
        core::sync::atomic::fence(core::sync::atomic::Ordering::SeqCst);
        (address as *mut u32).write_volatile(value);
    }
}

/// Writes an address, the lower half first, as the standard asks (5.1).
fn write_both_halves(address: u64, value: u64) {
    write(address, value as u32);
    write(address + 4, (value >> 32) as u32);
}
