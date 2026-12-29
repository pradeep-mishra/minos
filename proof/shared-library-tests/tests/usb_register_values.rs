//! What minos reads in a USB controller's registers and writes there, number by number. The
//! expected numbers are worked out from the tables of the standard ("xHCI 1.2", whose sections stand
//! in brackets), not taken from minos. A real controller goes by many of them that the emulator
//! passes over: it has no firmware that must let go, and its orders are done at once.

use std::cell::RefCell;
use std::collections::HashMap;

use shared::usb::ControllerState;
use shared::usb::register_values::{
    self as values, NOBODY, PortKind, device_count, further_abilities, port_count, port_kind,
};

#[test]
fn the_other_registers_are_found_without_the_bits_that_mean_nothing() {
    // The lowest byte is the length, the upper half the version (5.3.1).
    assert_eq!(values::steering_start(0x0120_0080), 0x80);
    assert_eq!(values::runtime_start(0x0000_201f), 0x2000);
    assert_eq!(values::doorbells_start(0x0000_3003), 0x3000);
}

#[test]
fn counts_and_abilities() {
    // 26 ports, 8 lists of news, 64 devices (5.3.3).
    let counts = 26 << 24 | 8 << 8 | 64;
    assert_eq!(port_count(counts), 26);
    assert_eq!(device_count(counts, 64), 64);
    assert_eq!(device_count(26 << 24 | 8 << 8 | 32, 64), 32);
    assert_eq!(device_count(u32::MAX, 64), 64);
    // Addresses of 8 bytes: bit 0 (5.3.6). Pages of 4 KB: bit 0 (5.4.3).
    assert!(values::knows_all_memory(0x2000_7fc1) && !values::knows_all_memory(0x2000_7fc0));
    assert!(values::has_ordinary_pages(1) && !values::has_ordinary_pages(2));
}

#[test]
fn orders_to_the_controller_leave_all_else_as_it_was() {
    // Bits 0, 1 and 2 are run, reset and interrupt; the rest is something else (5.4.1).
    let others = 0x0000_2f78;
    assert_eq!(values::to_run(others), others | 1);
    assert_eq!(values::to_reset(others), others | 2);
    assert_eq!(values::to_stop(others | 0b101), others);
}

#[test]
fn the_state_is_read_bit_by_bit() {
    // Bits of the state: 0 stopped, 2 failed at memory, 11 not ready, 12 failed inside (5.4.2). The
    // others, such as 3 and 4 for news, do not matter here.
    let state = |status, command| values::state(status, command, None);
    let ready = ControllerState {
        is_ready: true,
        command: 1,
        status: 0x18,
        ..ControllerState::default()
    };
    assert_eq!(state(0x18, 1), ready);
    assert!(state(1, 0).is_stopped && state(1, 0).is_ready && !state(1, 0).is_broken);
    assert!(state(1 << 2, 1).is_broken && state(1 << 12, 1).is_broken);
    assert!(!state(1 << 11, 0).is_ready && values::is_not_ready(1 << 11));
    assert!(!values::is_not_ready(!(1 << 11)));
    // Until the reset bit reads 0, being "ready" does not count (5.4.1).
    let resetting = state(1, 2);
    assert!(resetting.is_resetting && !resetting.is_ready);

    let silent = values::state(NOBODY, 1, Some(NOBODY));
    let expected = ControllerState {
        is_silent: true,
        command: NOBODY,
        status: NOBODY,
        ..ControllerState::default()
    };
    assert_eq!(silent, expected);
}

#[test]
fn the_firmware_holds_the_controller_while_its_bit_is_set() {
    // Bit 16 is the firmware's, bit 24 minos's (7.1.1).
    let holds = |register| values::state(0, 1, Some(register)).firmware_holds_it;
    assert!(holds(0x0001_0001) && holds(0x0101_0001));
    assert!(!holds(0x0100_0001) && !holds(0x0000_0001));
    assert!(!values::state(0, 1, None).firmware_holds_it);
}

#[test]
fn all_that_calls_the_firmware_is_switched_off() {
    // The switches are bits 0, 4, 13, 14 and 15. Bits 29, 30 and 31 are marks, cleared by writing 1.
    // 16 and 20 can only be read. The others are kept for later: 21 to 28 must be written as 0, and
    // 1 to 3, 5 to 12 and 17 to 19 as they were (7.1.2).
    let written = values::without_firmware_calls(u32::MAX);
    assert_eq!(written & (1 << 0 | 1 << 4 | 0b111 << 13), 0);
    assert_eq!(written & 0xff << 21, 0);
    assert_eq!(written >> 29, 0b111);
    let kept = 0b111 << 1 | 0xff << 5 | 0b111 << 17;
    assert_eq!(written & kept, kept);
    assert_eq!(values::without_firmware_calls(0), 0b111 << 29);
}

#[test]
fn the_list_of_orders_begins_with_turn_1() {
    // Bit 0 is the first turn, 2 gives up, 3 can only be read and says that it works (5.4.5).
    let list = 0x0000_0001_2345_6000;
    assert_eq!(values::order_list(list), list | 0b1);
    assert_eq!(values::order_list_to_give_up(list), list | 0b101);
    assert!(values::is_working_on_orders(0b1000) && !values::is_working_on_orders(!0b1000));
}

#[test]
fn reading_the_news_clears_its_mark() {
    // Bit 3 is cleared by writing 1. The three below name a piece of the list, here the first
    // (5.5.2.3.3).
    let place = 0x0000_0001_2345_6670;
    assert_eq!(values::news_read_up_to(place), place | 0b1000);
}

/// The registers from 0x8000 on, in steps of 4 bytes, as a controller like the Legion's has them:
/// ports 1 to 16 for USB 2, 17 to 26 for USB 3, and the table about ownership.
fn registers() -> HashMap<u64, u32> {
    HashMap::from([
        // Kind 2, the next 0x10 steps on, USB 2.0. Its name, the ports, the kind of number (7.2).
        (0x8000, 0x0200_1002),
        (0x8004, u32::from_le_bytes(*b"USB ")),
        (0x8008, 0x3019_1001),
        (0x800c, 0),
        // The same for USB 3.2, with 10 ports from 17 on. Here ports have numbers of kind 1.
        (0x8040, 0x0320_1002),
        (0x8044, u32::from_le_bytes(*b"USB ")),
        (0x8048, 0x4000_0a11),
        (0x804c, 1),
        // Kind 1, ownership, the last.
        (0x8080, 0x0101_0001),
    ])
}

#[test]
fn the_chain_of_further_abilities_is_followed_to_its_end() {
    let registers = registers();
    let read = |place| registers.get(&place).copied().unwrap_or(0);
    let find = |ways, kind| further_abilities(ways, 0x1_0000, kind, read).collect::<Vec<_>>();
    // The upper half says where the first is, in steps of 4 bytes (5.3.6).
    let ways = 0x2000 << 16 | 0x7fc1;
    assert_eq!(find(ways, 2), [0x8000, 0x8040]);
    assert_eq!(find(ways, 1), [0x8080]);
    assert_eq!(find(ways, 10), []);
    assert_eq!(find(0x7fc1, 0), [], "there are none");
}

#[test]
fn a_chain_that_makes_no_sense_does_no_harm() {
    // It leads out of the registers: nothing is read there.
    let places = RefCell::new(Vec::new());
    let read = |place| {
        places.borrow_mut().push(place);
        0xff02
    };
    let found: Vec<_> = further_abilities(0x3f00 << 16, 0x1_0000, 2, read).collect();
    assert_eq!(found, [0xfc00]);
    assert!(places.borrow().iter().all(|place| *place == 0xfc00));
    assert_eq!(
        further_abilities(0x3ffd << 16, 0x1_0000, 2, |_| 2).count(),
        0
    );
    // It is very long: every step leads on by 4 bytes.
    let long = further_abilities(1 << 16, 0x1_0000, 2, |_| 0x0102).count();
    assert_eq!(long, 256);
}

#[test]
fn a_ports_kind_is_in_the_table_that_names_it() {
    let registers = registers();
    let kind = |table: u64, port| port_kind(port, |number| registers[&(table + number * 4)]);
    let usb_2 = Some(PortKind {
        is_usb_3: false,
        number: 0,
    });
    let usb_3 = Some(PortKind {
        is_usb_3: true,
        number: 1,
    });
    for port in 1..=16 {
        assert_eq!((kind(0x8000, port), kind(0x8040, port)), (usb_2, None));
    }
    for port in 17..=26 {
        assert_eq!((kind(0x8000, port), kind(0x8040, port)), (None, usb_3));
    }
    for port in [0, 27, 255] {
        assert_eq!((kind(0x8000, port), kind(0x8040, port)), (None, None));
    }
    // Of the last register only five bits are the number (7.2.2.1.4).
    let odd = port_kind(1, |number| {
        [0x0200_0002, 0, 0x0101, u32::MAX][number as usize]
    });
    assert_eq!(odd.map(|kind| kind.number), Some(31));
}

#[test]
fn the_settings_on_the_pci_bus_never_clear_the_state() {
    // Bit 1 lets it answer, bit 2 lets it reach memory. The upper half is the state, where a 1
    // clears something; bit 10 keeps old interrupts off and is none of minos's business.
    assert_eq!(values::to_allow_access(0xffff_0400), 0x0000_0406);
    assert_eq!(values::to_cut_off(0xffff_0406), 0x0000_0402);
}
