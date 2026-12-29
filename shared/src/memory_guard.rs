//! The PC's memory guards: which there are, and which of them stand between a USB controller and
//! minos's memory.
//!
//! A memory guard ("IOMMU"; Intel's is called "VT-d") checks every access to memory that comes from
//! a device, against tables of its own. The firmware may leave one switched on, with tables that
//! know nothing of minos. A USB controller behind it can then read none of minos's lists, and stays
//! silent.
//!
//! The PC's firmware lists the guards in one of its "ACPI tables", called DMAR. The bootloader finds
//! that table, and this file makes sense of it. Nothing in it is trusted: a table that is cut short
//! or makes no sense only means that fewer guards are found. The sections in brackets are those of
//! the VT-d standard, version 4.0.

use crate::usb::{GuardState, PciPlace};

/// The most guards minos looks at.
pub const MOST_GUARDS: usize = 8;
/// The most devices minos remembers for one guard.
pub const MOST_NAMED_DEVICES: usize = 8;

/// A memory guard, as the PC's table describes it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Guard {
    /// The real address of its registers.
    pub address: u64,
    /// Whether it guards every device that no other guard names.
    pub is_for_all_others: bool,
    /// The devices it names.
    pub devices: [PciPlace; MOST_NAMED_DEVICES],
    /// How many of `devices` are filled in.
    pub device_count: usize,
}

impl Guard {
    /// The devices it names.
    pub fn devices(&self) -> &[PciPlace] {
        &self.devices[..self.device_count]
    }
}

/// All guards the PC's table lists.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Guards {
    /// The first of them.
    list: [Guard; MOST_GUARDS],
    /// How many the table lists, those that did not fit into `list` included.
    pub found: usize,
}

impl Guards {
    /// The guards minos knows about.
    pub fn as_slice(&self) -> &[Guard] {
        &self.list[..self.found.min(MOST_GUARDS)]
    }
}

/// What a guard means to minos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Task {
    /// It stands before a USB controller minos uses, so it has to be off.
    SwitchOff,
    /// It guards nothing but graphics. It is left alone: switching it off can hang the PC.
    LeaveToGraphics,
    /// It guards something else, and is left alone.
    LeaveAlone,
}

/// Decides about one of the guards.
///
/// A guard matters if it names a USB controller minos uses, or if it is the one for all others and
/// no guard names that controller (8.3).
pub fn task(
    guard: &Guard,
    guards: &Guards,
    usb_controllers: impl IntoIterator<Item = PciPlace>,
    is_graphics: impl Fn(PciPlace) -> bool,
) -> Task {
    let names = |guard: &Guard, place| guard.devices().contains(&place);
    let is_named = |place| guards.as_slice().iter().any(|guard| names(guard, place));
    let matters = |place| names(guard, place) || (guard.is_for_all_others && !is_named(place));
    if usb_controllers.into_iter().any(matters) {
        Task::SwitchOff
    } else if !guard.is_for_all_others
        && guard.device_count > 0
        && guard.devices().iter().all(|&place| is_graphics(place))
    {
        Task::LeaveToGraphics
    } else {
        Task::LeaveAlone
    }
}

/// Reads the PC's table of guards ("DMAR", 8.1). `table` is the whole of it, from its name on.
pub fn read_table(table: &[u8]) -> Guards {
    /// Bytes before the first entry: the head every ACPI table has, and a few settings.
    const HEAD_SIZE: usize = 48;
    /// The kind of entry that describes a guard ("DRHD").
    const GUARD: u16 = 0;

    let mut guards = Guards::default();
    let mut rest = table.get(HEAD_SIZE..).unwrap_or_default();
    // Each entry begins with its kind and its length, the head included.
    while let Some((&[kind_low, kind_high, length_low, length_high], _)) = rest.split_first_chunk()
    {
        let length = usize::from(u16::from_le_bytes([length_low, length_high]));
        // One that says it is shorter than its own head would never lead any further.
        let Some((entry, after)) = rest.split_at_checked(length).filter(|_| length >= 4) else {
            break;
        };
        if u16::from_le_bytes([kind_low, kind_high]) == GUARD
            && let Some(guard) = read_guard(entry)
        {
            if let Some(room) = guards.list.get_mut(guards.found) {
                *room = guard;
            }
            guards.found += 1;
        }
        rest = after;
    }
    guards
}

/// Reads the entry of one guard (8.3).
fn read_guard(entry: &[u8]) -> Option<Guard> {
    /// The bit for "every device no other guard names" ("INCLUDE_PCI_ALL").
    const FOR_ALL_OTHERS: u8 = 1 << 0;

    let (head, mut devices) = entry.split_first_chunk::<16>()?;
    let flags = head[4];
    let bus_group = u16::from_le_bytes([head[6], head[7]]);
    let mut guard = Guard {
        address: u64::from_le_bytes(*head.last_chunk()?),
        ..Guard::default()
    };
    // Very large PCs have several groups of buses ("segments"). minos only looks at the first, so
    // a guard of another one stands before nothing that minos uses.
    if bus_group != 0 {
        return Some(guard);
    }
    guard.is_for_all_others = flags & FOR_ALL_OTHERS != 0;
    while let Some(length) = devices.get(1).map(|&length| usize::from(length))
        && let Some((device, after)) = devices.split_at_checked(length).filter(|_| length >= 6)
    {
        if let Some(place) = read_device(device)
            && let Some(room) = guard.devices.get_mut(guard.device_count)
        {
            *room = place;
            guard.device_count += 1;
        }
        devices = after;
    }
    Some(guard)
}

/// Reads one device a guard names ("device scope", 8.3.1). Gives nothing for a bridge, for things
/// that are no device on the PCI bus, and for a device behind a bridge, whose place the table only
/// tells as a way through that bridge.
fn read_device(entry: &[u8]) -> Option<PciPlace> {
    /// The kind for a single device on the PCI bus ("PCI Endpoint Device").
    const DEVICE: u8 = 1;

    match *entry {
        [DEVICE, _, _, _, _, bus, slot, function] => Some(PciPlace {
            bus,
            slot,
            function,
        }),
        _ => None,
    }
}

// The guard's registers: what their bits mean, and what may be written.

/// The switch for the guard itself, in its orders and in its state ("TE" and "TES", 11.4.4).
const GUARDING: u32 = 1 << 31;

/// Whether a guard can keep a part of memory from every device, by the lower half of what it says
/// it can do ("PLMR" and "PHMR", 11.4.2). One that cannot has no register for it.
pub fn can_protect_memory(abilities: u32) -> bool {
    const LOW_OR_HIGH_PART: u32 = 0b11 << 5;
    abilities & LOW_OR_HIGH_PART != 0
}

/// A guard's state, from its register for it and the one for protected memory, if it has that.
pub fn state(status: u32, protection: Option<u32>) -> GuardState {
    /// Whether memory is really kept from the devices at this moment ("PRS", 11.4.8.1).
    const PROTECTS_NOW: u32 = 1 << 0;
    GuardState {
        status,
        protects_memory: protection.is_some_and(|value| value & PROTECTS_NOW != 0),
    }
}

/// Whether a guard keeps anything from the devices behind it.
pub fn is_on(state: GuardState) -> bool {
    is_guarding(state.status) || state.protects_memory
}

/// Whether the guard itself is on, by the register for its state.
pub fn is_guarding(status: u32) -> bool {
    status & GUARDING != 0
}

/// What to write so that no part of memory is kept from the devices any more, given what the
/// register for protected memory holds (11.4.8.1).
pub fn without_protection(protection: u32) -> u32 {
    /// The switch for it ("EPM").
    const PROTECT: u32 = 1 << 31;
    protection & !PROTECT
}

/// The order that switches the guard itself off and leaves all else as it is, given its state
/// (11.4.4.1).
pub fn order_to_stop_guarding(status: u32) -> u32 {
    /// Four bits of the state are no switches but say that something was done once: a new table was
    /// taken, or old writes were sent on ("SRTP", "SFL", "WBF", "SIRTP"). Written as 1 they would
    /// do it again.
    const DONE_ONCE: u32 = 1 << 30 | 1 << 29 | 1 << 27 | 1 << 24;
    status & !(DONE_ONCE | GUARDING)
}
