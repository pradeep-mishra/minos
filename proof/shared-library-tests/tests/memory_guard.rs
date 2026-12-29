//! The PC's memory guards: reading the table that lists them, and which ones minos switches off.
//! The tables are built here byte by byte, as VT-d 4.0 describes them in chapter 8.

use shared::memory_guard::{
    Guards, MOST_GUARDS, MOST_NAMED_DEVICES, Task, can_protect_memory, is_on,
    order_to_stop_guarding, read_table, state, task, without_protection,
};
use shared::usb::PciPlace;

/// Where the Legion has its USB controller.
const USB: PciPlace = place(0, 0x14, 0);
/// Where it has its graphics.
const GRAPHICS: PciPlace = place(0, 2, 0);
/// Something else.
const OTHER: PciPlace = place(0, 0x1e, 7);

/// A place on the PCI bus.
const fn place(bus: u8, slot: u8, function: u8) -> PciPlace {
    PciPlace {
        bus,
        slot,
        function,
    }
}

/// One device a guard names: a device on the bus is kind 1.
fn device(
    PciPlace {
        bus,
        slot,
        function,
    }: PciPlace,
) -> Vec<u8> {
    vec![1, 8, 0, 0, 0, bus, slot, function]
}

/// An entry of the table: its kind, its length, and what is in it.
fn entry(kind: u16, contents: &[u8]) -> Vec<u8> {
    let length = contents.len() as u16 + 4;
    [&kind.to_le_bytes(), &length.to_le_bytes(), contents].concat()
}

/// A guard's entry, which is kind 0. The group of buses is 0 unless a test says otherwise.
fn guard_of_group(group: u16, address: u64, for_all_others: bool, devices: &[Vec<u8>]) -> Vec<u8> {
    let head = [
        &[u8::from(for_all_others), 0][..],
        &group.to_le_bytes(),
        &address.to_le_bytes(),
        &devices.concat(),
    ];
    entry(0, &head.concat())
}

/// The same in the first group of buses.
fn guard(address: u64, for_all_others: bool, devices: &[PciPlace]) -> Vec<u8> {
    let devices: Vec<_> = devices.iter().copied().map(device).collect();
    guard_of_group(0, address, for_all_others, &devices)
}

/// A whole table: 48 bytes of head, then its entries.
fn table(entries: &[Vec<u8>]) -> Vec<u8> {
    [&[0xff; 48][..], &entries.concat()].concat()
}

/// The table of a PC like the Legion: one guard for graphics, one for the rest, and a stretch of
/// memory of another kind between them.
fn legion() -> Guards {
    read_table(&table(&[
        guard(0xfed9_0000, false, &[GRAPHICS]),
        entry(1, &[0; 28]),
        guard(0xfed9_1000, true, &[OTHER]),
    ]))
}

/// What minos does with each guard, given where the USB controllers are.
fn tasks(guards: &Guards, controllers: &[PciPlace]) -> Vec<Task> {
    guards
        .as_slice()
        .iter()
        .map(|guard| {
            let controllers = controllers.iter().copied();
            task(guard, guards, controllers, |place| place == GRAPHICS)
        })
        .collect()
}

#[test]
fn the_guards_and_what_they_guard_are_read() {
    let guards = legion();
    assert_eq!(guards.found, 2);
    let [graphics, rest] = guards.as_slice() else {
        panic!("not two guards");
    };
    assert_eq!((graphics.address, rest.address), (0xfed9_0000, 0xfed9_1000));
    assert!(!graphics.is_for_all_others && rest.is_for_all_others);
    assert_eq!(graphics.devices(), [GRAPHICS]);
    assert_eq!(rest.devices(), [OTHER]);
}

#[test]
fn the_guard_for_all_others_goes_off_and_the_one_for_graphics_stays() {
    let expected = [Task::LeaveToGraphics, Task::SwitchOff];
    assert_eq!(tasks(&legion(), &[USB]), expected);
}

#[test]
fn a_guard_that_names_the_controller_goes_off_and_the_one_for_all_others_stays() {
    let guards = read_table(&table(&[
        guard(0xfed9_0000, false, &[OTHER, USB]),
        guard(0xfed9_1000, true, &[]),
    ]));
    assert_eq!(tasks(&guards, &[USB]), [Task::SwitchOff, Task::LeaveAlone]);
    // A second controller nobody names is behind the other one.
    let both = [Task::SwitchOff, Task::SwitchOff];
    assert_eq!(tasks(&guards, &[USB, place(3, 0, 0)]), both);
}

#[test]
fn without_a_usb_controller_all_guards_stay() {
    let expected = [Task::LeaveToGraphics, Task::LeaveAlone];
    assert_eq!(tasks(&legion(), &[]), expected);
}

#[test]
fn only_a_guard_for_graphics_alone_is_left_to_graphics() {
    let guards = read_table(&table(&[
        guard(0xfed9_0000, false, &[GRAPHICS, OTHER]),
        guard(0xfed9_1000, false, &[]),
        guard(0xfed9_2000, true, &[GRAPHICS]),
    ]));
    assert_eq!(tasks(&guards, &[]), [Task::LeaveAlone; 3]);
}

#[test]
fn a_table_cut_anywhere_gives_only_whole_guards() {
    let whole = table(&[
        guard(0xfed9_0000, false, &[GRAPHICS]),
        guard(0xfed9_1000, true, &[OTHER]),
    ]);
    let first_ends = 48 + 24;
    for length in 0..whole.len() {
        let expected = usize::from(length >= first_ends);
        assert_eq!(
            read_table(&whole[..length]).found,
            expected,
            "{length} bytes"
        );
    }
    assert_eq!(read_table(&whole).found, 2);
}

#[test]
fn an_entry_without_a_length_ends_the_table() {
    for too_short in 0..4 {
        let mut bad = guard(0xfed9_0000, true, &[]);
        bad[2] = too_short;
        let guards = read_table(&table(&[guard(0xfed9_1000, true, &[]), bad]));
        assert_eq!(guards.found, 1);
    }
}

#[test]
fn a_named_device_without_a_length_ends_the_list_of_devices() {
    let without_length = vec![1, 0, 0, 0, 0, 0, 0x14, 0];
    let devices = [device(OTHER), without_length, device(USB)];
    let guards = read_table(&table(&[guard_of_group(0, 0xfed9_0000, false, &devices)]));
    assert_eq!(guards.as_slice()[0].devices(), [OTHER]);
}

#[test]
fn bridges_and_devices_behind_them_are_not_taken_for_devices() {
    let bridge = vec![2, 8, 0, 0, 0, 0, 0x14, 0];
    let behind_a_bridge = vec![1, 10, 0, 0, 0, 0, 0x14, 0, 0, 0];
    let devices = [bridge, behind_a_bridge, device(OTHER)];
    let guards = read_table(&table(&[guard_of_group(0, 0xfed9_0000, false, &devices)]));
    assert_eq!(guards.as_slice()[0].devices(), [OTHER]);
}

#[test]
fn a_guard_of_another_group_of_buses_stands_before_nothing_minos_uses() {
    let guards = read_table(&table(&[guard_of_group(
        1,
        0xfed9_0000,
        true,
        &[device(USB)],
    )]));
    assert_eq!(tasks(&guards, &[USB]), [Task::LeaveAlone]);
}

#[test]
fn more_guards_and_devices_than_minos_has_room_for_are_counted_and_left() {
    let devices = [OTHER; MOST_NAMED_DEVICES + 1];
    let guards = read_table(&table(&vec![
        guard(0xfed9_0000, false, &devices);
        MOST_GUARDS + 2
    ]));
    assert_eq!(guards.found, MOST_GUARDS + 2);
    assert_eq!(guards.as_slice().len(), MOST_GUARDS);
    assert_eq!(guards.as_slice()[0].devices().len(), MOST_NAMED_DEVICES);
}

// The registers: 11.4.2, 11.4.4 and 11.4.8.1.

#[test]
fn a_guard_is_on_when_it_guards_or_protects_memory() {
    let on = |status, protection| is_on(state(status, protection));
    assert!(on(1 << 31, None), "it guards");
    assert!(on(0, Some(1)), "it only protects memory");
    assert!(!on(0, None));
    // The switch for protected memory is set, but nothing is protected yet or any more.
    assert!(!on(0, Some(1 << 31)));
    // A table was taken, and the part about interrupts is on: neither stands before memory.
    assert!(!on(1 << 30 | 1 << 25, Some(0)));
}

#[test]
fn only_a_guard_with_a_low_or_a_high_part_can_protect_memory() {
    assert!(can_protect_memory(1 << 5) && can_protect_memory(1 << 6));
    assert!(!can_protect_memory(!(0b11 << 5)));
}

#[test]
fn switching_a_guard_off_leaves_the_rest_and_repeats_nothing() {
    // The guard is on, a table was taken, and the parts about interrupts (25) and about waiting
    // orders (26) are on. Those two stay as they are.
    let status = 1 << 31 | 1 << 30 | 1 << 26 | 1 << 25 | 1 << 24;
    assert_eq!(order_to_stop_guarding(status), 1 << 26 | 1 << 25);
    let every_bit = order_to_stop_guarding(u32::MAX);
    for once_only in [30, 29, 27, 24] {
        assert_eq!(
            every_bit >> once_only & 1,
            0,
            "bit {once_only} would do it again"
        );
    }
}

#[test]
fn protected_memory_goes_off_and_reserved_bits_stay() {
    assert_eq!(without_protection(1 << 31 | 1 << 7 | 1), 1 << 7 | 1);
}
