//! What USB keyboards send, and what comes of it: every key by its number in the USB standard's own
//! table ("HID usage tables", 10), keys that overlap, reports that are too short, too long or
//! senseless, and several keyboards at once.

mod played_usb;

use played_usb::{Controller, Device, Pc, Port, Ps2, report};

/// A PC with as many USB keyboards, in the ports from 1 on, at its prompt.
fn pc_with(keyboards: usize) -> Pc {
    let ports = vec![Port::with(Device::legion_keyboard()); keyboards];
    let mut pc = Pc::new(vec![Controller::new(ports)], Ps2::Silent);
    pc.run_to_prompt();
    pc
}

/// Sends some reports of the keyboard in port 1, and gives what was typed.
fn typed(pc: &mut Pc, reports: &[&[u8]]) -> String {
    pc.typed.clear();
    for report in reports {
        pc.controller().send(1, report);
        pc.run_for(5);
    }
    std::mem::take(&mut pc.typed)
}

/// The keys that type a character, from number 4 on, as a US keyboard has them printed on: first
/// alone, then with Shift. The two numbers in between are Enter to Tab, and number 50, which US
/// keyboards lack.
const KEYS: [(u8, &str, &str); 4] = [
    (
        0x04,
        "abcdefghijklmnopqrstuvwxyz1234567890",
        "ABCDEFGHIJKLMNOPQRSTUVWXYZ!@#$%^&*()",
    ),
    (0x2c, " -=[]\\", " _+{}|"),
    (0x33, ";'`,./", ":\"~<>?"),
    (0x28, "\n", "\n"),
];

/// The bits of the left and the right Shift key.
const SHIFTS: [u8; 2] = [0x02, 0x20];
const CAPS_LOCK: u8 = 0x39;

#[test]
fn every_character_by_its_keys_number() {
    let mut pc = pc_with(1);
    for (first, plain, with_shift) in KEYS {
        for (number, (plain, shifted)) in (first..).zip(plain.chars().zip(with_shift.chars())) {
            let alone = typed(&mut pc, &[&report(0, &[number]), &report(0, &[])]);
            assert_eq!(alone, plain.to_string(), "key {number:#x}");
            for shift in SHIFTS {
                let reports = [
                    report(shift, &[]),
                    report(shift, &[number]),
                    report(shift, &[]),
                    report(0, &[]),
                ];
                let with_it = typed(&mut pc, &reports.each_ref().map(|one| &one[..]));
                assert_eq!(with_it, shifted.to_string(), "Shift and key {number:#x}");
            }
        }
    }
}

#[test]
fn shift_in_the_same_report_as_the_letter_counts() {
    // A fast typist's Shift and letter may come in one report, going down and coming up.
    let mut pc = pc_with(1);
    let together = [report(2, &[4]), report(0, &[])];
    assert_eq!(
        typed(&mut pc, &together.each_ref().map(|one| &one[..])),
        "A"
    );
    let handed_over = [report(2, &[4]), report(0, &[4, 5]), report(0, &[])];
    assert_eq!(
        typed(&mut pc, &handed_over.each_ref().map(|one| &one[..])),
        "Ab"
    );
}

#[test]
fn caps_lock_and_the_other_special_keys() {
    let mut pc = pc_with(1);
    let press = |pc: &mut Pc, key| typed(pc, &[&report(0, &[key]), &report(0, &[])]);
    assert_eq!(press(&mut pc, CAPS_LOCK), "");
    assert_eq!(press(&mut pc, 4), "A");
    assert_eq!(press(&mut pc, 0x1e), "1", "it changes letters only");
    assert_eq!(typed(&mut pc, &[&report(2, &[4]), &report(0, &[])]), "a");
    assert_eq!(press(&mut pc, CAPS_LOCK), "");
    assert_eq!(press(&mut pc, 4), "a");

    // Esc, Tab, F1 to Pause, Insert to Page Down, right and left, the whole number pad, the key
    // beside the left Shift, menu, and all above, which no such keyboard has.
    let silent = [0x29, 0x2b, 0x64, 0x65]
        .into_iter()
        .chain(0x3a..=0x50)
        .chain(0x53..=0x63)
        .chain(0x66..=0xdf)
        .chain(0xe8..=0xff);
    for key in silent {
        assert_eq!(press(&mut pc, key), "", "key {key:#x}");
        assert_eq!(press(&mut pc, 4), "a", "after key {key:#x}");
    }
    // Ctrl, Alt and the Windows keys type nothing alone. With Ctrl or Alt a letter is no letter.
    for bit in [0x01, 0x04, 0x08, 0x10, 0x40, 0x80] {
        assert_eq!(typed(&mut pc, &[&report(bit, &[]), &report(0, &[])]), "");
        if bit & 0x88 == 0 {
            let with_letter = [report(bit, &[]), report(bit, &[4]), report(0, &[])];
            let with_letter = typed(&mut pc, &with_letter.each_ref().map(|one| &one[..]));
            assert_eq!(with_letter, "", "with {bit:#x}");
        }
        assert_eq!(press(&mut pc, 4), "a", "after {bit:#x}");
    }
}

#[test]
fn arrows_and_backspace_reach_the_line() {
    let mut pc = pc_with(1);
    // The played PC writes these keys as signs of its own: up, down, and backspace.
    for (number, sign) in [(0x52, "^"), (0x51, "v"), (0x2a, "\u{8}")] {
        let words = typed(&mut pc, &[&report(0, &[number]), &report(0, &[])]);
        assert_eq!(words, sign, "key {number:#x}");
    }
}

#[test]
fn keys_that_overlap_come_once_each_and_in_order() {
    let mut pc = pc_with(1);
    // The first is still down when the second comes, and the room of a key in the report changes
    // when another goes up.
    let reports: [&[u8]; 6] = [&[4], &[4, 5], &[5], &[5, 6, 7], &[7, 6, 8], &[]];
    let reports = reports.map(|keys| report(0, keys));
    let words = typed(&mut pc, &reports.each_ref().map(|one| &one[..]));
    assert_eq!(words, "abcde");
    // The same report twice, as a keyboard sends that forgot "changes only".
    let twice = [report(0, &[4]), report(0, &[4]), report(0, &[])];
    assert_eq!(typed(&mut pc, &twice.each_ref().map(|one| &one[..])), "a");
    // A key named twice in one report.
    let doubled = [report(0, &[4, 4]), report(0, &[4]), report(0, &[])];
    assert_eq!(typed(&mut pc, &doubled.each_ref().map(|one| &one[..])), "a");
}

#[test]
fn too_many_keys_change_nothing_until_they_are_fewer() {
    let mut pc = pc_with(1);
    // Six keys, a seventh, then six again: the keyboard fills the report with 1 meanwhile. The
    // Shift bit still counts.
    let six = [4, 5, 6, 7, 8, 9];
    let reports = [
        report(0, &six),
        report(0, &[1; 6]),
        report(2, &[1; 6]),
        report(2, &six),
        report(2, &[4, 5, 6, 7, 8, 10]),
        report(0, &[]),
    ];
    let words = typed(&mut pc, &reports.each_ref().map(|one| &one[..]));
    assert_eq!(words, "abcdefG");
    // 2 and 3 are failures too ("POST fail", "undefined").
    for sign in [2, 3] {
        let words = typed(&mut pc, &[&report(0, &[sign]), &report(0, &[])]);
        assert_eq!(words, "");
    }
}

#[test]
fn a_report_of_any_length_from_0_to_64_bytes() {
    let mut pc = pc_with(1);
    for length in 0..=64 {
        let mut long = [0; 64];
        long[2] = 4;
        // Behind the simple form anything may stand.
        long[8..].fill(5);
        let words = typed(&mut pc, &[&long[..length], &report(0, &[])]);
        let expected = if length >= 8 { "a" } else { "" };
        assert_eq!(words, expected, "{length} bytes");
    }
    // A short one in between does not let go of a held key, nor hold it twice.
    let words = typed(
        &mut pc,
        &[&report(0, &[4]), &[0, 0], &report(0, &[4]), &report(0, &[])],
    );
    assert_eq!(words, "a");
}

#[test]
fn keyboards_do_not_mix_their_letters_but_share_shift_and_caps_lock() {
    let mut pc = pc_with(2);
    // One holds `a` while the other types `a` too.
    pc.controller().send(1, &report(0, &[4]));
    pc.controller().send(2, &report(0, &[4]));
    pc.controller().send(1, &report(0, &[]));
    pc.controller().send(2, &report(0, &[4, 5]));
    pc.run_for(5);
    assert_eq!(pc.typed, "aab");
    pc.controller().send(2, &report(0, &[]));
    pc.controller().send(1, &report(0, &[CAPS_LOCK]));
    pc.controller().send(1, &report(0, &[]));
    pc.controller().send(2, &report(0, &[6]));
    pc.controller().send(2, &report(0, &[]));
    pc.run_for(5);
    assert_eq!(pc.typed, "aabC");
    pc.controller().send(1, &report(2, &[]));
    pc.controller().send(2, &report(0, &[7]));
    pc.run_for(5);
    assert_eq!(pc.typed, "aabCd", "Shift takes Caps Lock back");
}

#[test]
fn keys_that_come_while_a_command_runs_are_all_there() {
    let mut pc = pc_with(1);
    // The controller keeps them; minos looks again only 2 seconds later.
    for key in [4, 5, 6, 7, 8, 9, 10, 11, 12, 13] {
        pc.controller().send(1, &report(0, &[key]));
        pc.controller().send(1, &report(0, &[]));
    }
    pc.now += 2000;
    pc.look();
    assert_eq!(pc.typed, "abcdefghij");
    pc.run_for(2000);
    assert_eq!(pc.typed, "abcdefghij", "none of them repeats");
}
