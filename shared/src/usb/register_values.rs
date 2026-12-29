//! What stands in the registers of a USB controller: how minos reads it, and what it writes there.
//!
//! The kernel holds the addresses and does the reading and writing. What the numbers mean is worked
//! out here, where it can be checked on the Mac against the standard ("xHCI 1.2"; the numbers in
//! brackets are its sections). The registers of the ports are in `entries`.

use super::ControllerState;
use super::entries::TURN;

/// What every register reads when nobody answers there.
pub const NOBODY: u32 = u32::MAX;

// What the controller can do (5.3).

/// Where the second group of registers begins, by the very first register ("CAPLENGTH").
pub fn steering_start(first: u32) -> u64 {
    u64::from(first & 0xff)
}

/// Where the third group begins ("RTSOFF"). The lowest five bits mean nothing yet.
pub fn runtime_start(register: u32) -> u64 {
    u64::from(register & !0x1f)
}

/// Where the doorbells begin ("DBOFF"). The lowest two bits mean nothing yet.
pub fn doorbells_start(register: u32) -> u64 {
    u64::from(register & !0b11)
}

/// How many ports there are, by the register about counts ("MaxPorts" in "HCSPARAMS1").
pub fn port_count(counts: u32) -> u8 {
    (counts >> 24) as u8
}

/// How many devices minos will use: as many as it has places for, or as the controller has numbers
/// for ("MaxSlots" in "HCSPARAMS1").
pub fn device_count(counts: u32, places: usize) -> u32 {
    (counts & 0xff).min(places as u32)
}

/// Whether the controller understands addresses above 4 GB, by the register about its ways ("AC64"
/// in "HCCPARAMS1").
pub fn knows_all_memory(ways: u32) -> bool {
    ways & 1 << 0 != 0
}

/// Whether it works with pages of 4 KB ("PAGESIZE", 5.4.3), as all real ones do.
pub fn has_ordinary_pages(page_sizes: u32) -> bool {
    page_sizes & 1 << 0 != 0
}

// Orders to the controller itself ("USBCMD", 5.4.1). All other bits stay as they were.

/// Run ("R/S").
const RUN: u32 = 1 << 0;
/// Reset yourself ("HCRST"). Reads 1 until the reset has ended.
const RESET: u32 = 1 << 1;
/// Interrupt the processor ("INTE"). minos looks by itself instead.
const INTERRUPT: u32 = 1 << 2;

/// What to write to start it.
pub fn to_run(before: u32) -> u32 {
    before | RUN
}

/// What to write to stop it. The firmware may have let it interrupt the processor; that ends too.
pub fn to_stop(before: u32) -> u32 {
    before & !(RUN | INTERRUPT)
}

/// What to write to reset it.
pub fn to_reset(before: u32) -> u32 {
    before | RESET
}

// Its state ("USBSTS", 5.4.2).

/// Whether it is not ready ("CNR"). Until that is over, and before minos has reset it, nothing but
/// its state may be read (4.2).
pub fn is_not_ready(status: u32) -> bool {
    status & 1 << 11 != 0
}

/// Its state, by the registers for its state and its orders, and the one that says whose it is, if
/// it has that. What the PCI bus says about it is left empty.
pub fn state(status: u32, command: u32, ownership: Option<u32>) -> ControllerState {
    /// It has stopped ("HCH").
    const STOPPED: u32 = 1 << 0;
    /// It failed while it used the PC's memory ("HSE").
    const MEMORY_FAILED: u32 = 1 << 2;
    /// It failed inside ("HCE").
    const FAILED: u32 = 1 << 12;
    /// The firmware has it ("HC BIOS Owned Semaphore", 7.1.1).
    const FIRMWARE_OWNS: u32 = 1 << 16;

    if status == NOBODY {
        return ControllerState {
            is_silent: true,
            command: NOBODY,
            status: NOBODY,
            ..ControllerState::default()
        };
    }
    let is_resetting = command & RESET != 0;
    ControllerState {
        is_silent: false,
        firmware_holds_it: ownership.is_some_and(|register| register & FIRMWARE_OWNS != 0),
        is_resetting,
        is_ready: !is_resetting && !is_not_ready(status),
        is_stopped: status & STOPPED != 0,
        is_broken: status & (MEMORY_FAILED | FAILED) != 0,
        command,
        status,
        ..ControllerState::default()
    }
}

/// What to write so that the controller never calls the firmware behind minos's back ("system
/// management interrupts", SMI), given what the register for that holds ("USBLEGCTLSTS", 7.1.2).
pub fn without_firmware_calls(before: u32) -> u32 {
    /// The five switches: on news, on a failure, on a change of owner, and on two changes of its
    /// settings on the PCI bus.
    const SWITCHES: u32 = 1 << 0 | 1 << 4 | 0b111 << 13;
    /// Three marks that such a thing happened. Writing 1 clears them.
    const MARKS: u32 = 0b111 << 29;
    /// Bits that must be written as 0.
    const ZEROS: u32 = 0xff << 21;
    before & !(SWITCHES | ZEROS) | MARKS
}

// Where the lists are.

/// What to write so that the controller reads its orders from a new list ("CRCR", 5.4.5). The first
/// turn bit there is 1.
pub fn order_list(start: u64) -> u64 {
    start | u64::from(TURN)
}

/// What to write there so that it gives up on the order it is working on ("CA"). The address only
/// counts if it comes to rest in that very moment.
pub fn order_list_to_give_up(start: u64) -> u64 {
    order_list(start) | 1 << 2
}

/// Whether the controller works on its list of orders, by the lower half of that register ("CRR").
pub fn is_working_on_orders(register: u32) -> bool {
    register & 1 << 3 != 0
}

/// What to write so that the controller knows how far minos has read its news ("ERDP", 5.5.2.3.3).
/// The bit beside the address says that all of it was dealt with ("EHB").
pub fn news_read_up_to(address: u64) -> u64 {
    address | 1 << 3
}

// The further abilities, a chain of small tables behind the registers (7).

/// Bytes minos reads of one table.
pub const ABILITY_SIZE: u64 = 0x10;

/// Finds the places of all tables of one kind. `ways` is the register that says where the first is
/// ("xECP" in "HCCPARAMS1"), `size` how many bytes of registers there are, and `read` reads the four
/// bytes at a place.
pub fn further_abilities(
    ways: u32,
    size: u64,
    kind: u8,
    read: impl Fn(u64) -> u32 + Clone,
) -> impl Iterator<Item = u64> {
    /// More tables than any controller has, so that a chain without end does no harm.
    const MOST: usize = 256;

    // The chain gives distances in steps of 4 bytes. The first counts from the base, each other
    // from the table before it, and 0 ends the chain.
    let step = move |place: u64, distance: u32| {
        let next = place + u64::from(distance) * 4;
        (distance != 0 && next + ABILITY_SIZE <= size).then_some(next)
    };
    let head = read.clone();
    core::iter::successors(step(0, ways >> 16), move |&place| {
        step(place, read(place) >> 8 & 0xff)
    })
    .take(MOST)
    .filter(move |&place| head(place) as u8 == kind)
}

/// What the controller says about one of its ports ("Supported Protocol", 7.2).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PortKind {
    /// Whether it is for USB 3 devices.
    pub is_usb_3: bool,
    /// The number to give when asking for a device number ("slot type").
    pub number: u8,
}

/// The kind of a port, by its number from 1, if this table is about it. `read` reads one of the
/// table's registers, by its number from 0.
pub fn port_kind(port: u8, read: impl Fn(u64) -> u32) -> Option<PortKind> {
    let [_, _, _, version] = read(0).to_le_bytes();
    let [first, count, ..] = read(2).to_le_bytes();
    let is_here = port >= first && port - first < count;
    is_here.then(|| PortKind {
        is_usb_3: version >= 3,
        number: read(3) as u8 & 0x1f,
    })
}

// Its settings on the PCI bus. The standard for these is PCI's own.

/// What to write into the settings of a controller and the state beside them, so that it answers at
/// the addresses of its registers ("memory space enable") and may use the PC's memory by itself
/// ("bus master enable"). The state is written as zeros: there a 1 would clear what it says.
pub fn to_allow_access(settings_and_state: u32) -> u32 {
    settings_and_state & 0xffff | ANSWER | REACH_MEMORY
}

/// What to write there to take its access to memory away.
pub fn to_cut_off(settings_and_state: u32) -> u32 {
    settings_and_state & 0xffff & !REACH_MEMORY
}

/// It answers.
const ANSWER: u32 = 1 << 1;
/// It uses memory by itself.
const REACH_MEMORY: u32 = 1 << 2;
