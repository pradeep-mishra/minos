//! What a USB device says about itself, right and wrong: cut short, too long, looping, empty. All
//! of it is made up here byte by byte as the USB 2.0 standard, 9.6, lays it down, and goes through
//! minos's steps like the answer of a real device.

mod played_usb;

use played_usb::{Controller, Device, KEYBOARD, MOUSE, Pc, Port, Ps2, STICK, Wrong, parts};
use shared::usb::{Message, Order, Speed};

/// The result minos gives a device that describes itself like this, with the row under it.
fn result_of(description: Vec<u8>, parts: Vec<u8>) -> (String, String, Pc) {
    let mut device = Device::new(Speed::Full, (0x1234, 0x5678), 8, &[KEYBOARD]);
    device.description = description;
    device.parts = parts;
    let mut pc = Pc::new(vec![Controller::new(vec![Port::with(device)])], Ps2::Silent)
        .with_screen(1280, 800);
    pc.run_to_finish();
    let words = pc.read().words;
    let row = words
        .iter()
        .position(|row| row.get(8..).is_some_and(|row| row.starts_with("1-1 ")))
        .expect("the device is listed");
    let result = words[row][54..].to_owned();
    (result, words[row + 1].trim_start().to_owned(), pc)
}

/// The description of a good device.
fn good_description() -> Vec<u8> {
    Device::new(Speed::Full, (0x1234, 0x5678), 8, &[KEYBOARD]).description
}

/// Whether minos refuses this description of the parts.
fn is_refused(parts: Vec<u8>) -> bool {
    let (result, reason, _) = result_of(good_description(), parts);
    let senseless = "asking for its parts: an answer that makes no sense";
    if result.starts_with("Failed, port") {
        assert!(reason.starts_with(senseless), "{reason}");
        true
    } else {
        false
    }
}

/// The key channel minos opens for a device that describes itself like this.
fn opened(parts: Vec<u8>) -> Option<Order> {
    let (_, _, pc) = result_of(good_description(), parts);
    pc.controllers[0]
        .orders_like(|order| matches!(order, Order::OpenKeyChannel { .. }))
        .first()
        .map(|(_, order)| *order)
}

#[test]
fn a_description_cut_short_counts_only_with_a_whole_keyboard_in_it() {
    // The pieces are 9 bytes for the setup, then for each part 9, 9 and 7. So a first keyboard is
    // there in whole after 34 bytes, with the channel for its keys, and a second after 59.
    for (kinds, whole_keyboard) in [([KEYBOARD, MOUSE], 34), ([MOUSE, KEYBOARD], 59)] {
        let whole = parts(&kinds, 8, 10);
        assert_eq!(whole.len(), 59);
        for length in 0..=whole.len() {
            assert_eq!(
                is_refused(whole[..length].to_vec()),
                length < whole_keyboard,
                "{kinds:?} cut after {length} bytes"
            );
        }
    }
    // A mouse that came whole may have a keyboard behind it.
    let mouse = parts(&[MOUSE, MOUSE], 8, 10);
    assert!(is_refused(mouse[..34].to_vec()));
    assert!(!is_refused(mouse));

    // What is wrong for another reason than the cut stays wrong behind a keyboard too.
    let mut wrong = parts(&[KEYBOARD, MOUSE], 8, 10);
    wrong[34] = 0;
    assert!(is_refused(wrong[..50].to_vec()));
}

#[test]
fn a_description_cut_short_is_asked_for_again() {
    let device = Device::new(Speed::Full, (0x1234, 0x5678), 8, &[MOUSE, KEYBOARD]);
    let asks_for_all = |order: &Order| matches!(order, Order::Ask { request, .. } if request[3] == 2 && request[6] == 59);
    for length in [9, 34] {
        // Once: the second try makes it ready.
        for (times, result) in [(1, "Ready as a keyboard"), (3, "Failed, port 00000603")] {
            let mut pc = Pc::new(
                vec![Controller::new(vec![Port::with(device.clone())])],
                Ps2::Silent,
            )
            .with_screen(1280, 800);
            let short = device.parts[..length].to_vec();
            pc.controller()
                .goes_wrong(times, Wrong::Says(short), asks_for_all);
            pc.run_to_finish();
            let words = pc.read().words;
            assert!(
                words
                    .iter()
                    .any(|row| row.contains("1-1 ") && row.ends_with(result)),
                "{length} bytes, {times} times: {words:#?}"
            );
            // Always short: nobody may be told to plug in the keyboard that is there.
            let message = (times == 3).then_some(Message::DeviceFailed);
            assert_eq!(pc.minos.opening_message(), message);
        }
    }
}

#[test]
fn pieces_of_a_wrong_length_are_refused() {
    let good = parts(&[KEYBOARD], 8, 10);
    // Where each piece says its length: the setup, the part, the piece between, the channel.
    for place in [0, 9, 18, 27] {
        // 0 and 1 would repeat without end; the others run past the end or are too short.
        for length in [0, 1, 200, 255] {
            let mut wrong = good.clone();
            wrong[place] = length;
            assert!(is_refused(wrong), "a piece at {place} of {length} bytes");
        }
    }
    let mut short_part = good.clone();
    short_part.splice(9..18, [5, 4, 0, 0, 1]);
    assert!(is_refused(short_part));
    let mut short_channel = good.clone();
    short_channel.splice(27..34, [4, 5, 0x81, 3]);
    assert!(is_refused(short_channel));
}

#[test]
fn a_head_that_makes_no_sense_is_refused() {
    let good = parts(&[KEYBOARD], 8, 10);
    let mut wrong_kind = good.clone();
    wrong_kind[1] = 1;
    assert!(is_refused(wrong_kind));
    for whole in [0_u16, 8] {
        let mut too_short = good.clone();
        too_short[2..4].copy_from_slice(&whole.to_le_bytes());
        assert!(is_refused(too_short), "{whole} bytes in all");
    }
    // It says more than there is. A keyboard that came whole is used all the same.
    for (kind, is_wrong) in [(KEYBOARD, false), (MOUSE, true)] {
        let mut too_long = parts(&[kind], 8, 10);
        too_long[2..4].copy_from_slice(&300_u16.to_le_bytes());
        assert_eq!(is_refused(too_long), is_wrong, "{kind:?}");
    }
}

#[test]
fn a_description_of_the_device_that_makes_no_sense_is_refused() {
    let good = good_description();
    let mut wrong_kind = good.clone();
    wrong_kind[1] = 2;
    let mut wrong_length = good.clone();
    wrong_length[0] = 7;
    for (description, step) in [
        (Vec::new(), "asking for its message size"),
        (good[..7].to_vec(), "asking for its message size"),
        (wrong_kind, "asking for its message size"),
        (wrong_length, "asking for its message size"),
        (good[..8].to_vec(), "asking what it is"),
        (good[..17].to_vec(), "asking what it is"),
    ] {
        let length = description.len();
        let (result, reason, _) = result_of(description, parts(&[KEYBOARD], 8, 10));
        assert!(result.starts_with("Failed, port"), "{result}");
        assert!(
            reason.starts_with(&format!("{step}: an answer that makes no sense")),
            "{length} bytes: {reason}"
        );
    }
}

#[test]
fn a_description_longer_than_minos_reads_counts_as_far_as_it_was_read() {
    // A camera may describe itself at great length. At most 4 KB of it is asked for.
    let mut long = parts(&[STICK], 8, 10);
    while long.len() < 5000 {
        long.extend([100; 100]);
    }
    let length = (long.len() as u16).to_le_bytes();
    long[2..4].copy_from_slice(&length);
    let (result, _, pc) = result_of(good_description(), long);
    assert!(result.starts_with("No keyboard"), "{result}");
    for (_, order) in &pc.controllers[0].orders {
        if let Order::Ask { request, .. } = order {
            assert!(u16::from_le_bytes([request[6], request[7]]) <= 4096);
        }
    }
}

#[test]
fn only_the_first_form_of_a_part_counts() {
    // A part of another kind whose second form ("alternate setting") says it is a keyboard.
    let mut forms = parts(&[MOUSE, KEYBOARD], 8, 10);
    let second_part = 9 + 25;
    forms[second_part + 2] = 0;
    forms[second_part + 3] = 1;
    let (result, _, _) = result_of(good_description(), forms);
    assert_eq!(result, "No keyboard");

    // With a true keyboard behind it, that one's channel is opened, not the one of the second form.
    let mut forms = parts(&[MOUSE, KEYBOARD, KEYBOARD], 8, 10);
    forms[second_part + 2] = 0;
    forms[second_part + 3] = 1;
    assert!(matches!(
        opened(forms),
        Some(Order::OpenKeyChannel { channel: 0x83, .. })
    ));
}

#[test]
fn the_channel_for_the_keys_is_found_among_others() {
    // Before it stands one that leads to the keyboard, and one of another sort.
    let mut several = parts(&[KEYBOARD], 8, 10);
    several.splice(
        27..27,
        [
            [7, 5, 0x02, 3, 8, 0, 10],
            [7, 5, 0x83, 2, 64, 0, 0],
            [7, 5, 0x80, 3, 8, 0, 10],
        ]
        .concat(),
    );
    let length = several.len() as u8;
    several[2] = length;
    assert!(matches!(
        opened(several),
        Some(Order::OpenKeyChannel {
            channel: 0x81,
            size: 8,
            burst: 0,
            interval: 10,
            ..
        })
    ));

    // The size holds the number of further messages in its bits 11 and 12 (9.6.6).
    let burst = parts(&[KEYBOARD], 0x1040, 1);
    assert!(matches!(
        opened(burst),
        Some(Order::OpenKeyChannel {
            size: 64,
            burst: 2,
            interval: 1,
            ..
        })
    ));

    // A keyboard whose only channel cannot carry keys is refused, not opened.
    for size in [0, 0x1840] {
        assert!(is_refused(parts(&[KEYBOARD], size, 10)), "size {size:#x}");
    }
}

#[test]
fn very_many_parts_are_read_to_the_last() {
    let mut kinds = vec![[255, 1, 1]; 30];
    kinds.push(KEYBOARD);
    let mut many = parts(&kinds, 8, 10);
    // The numbers of channels end at 15.
    let last_channel = many.len() - 7;
    many[last_channel + 2] = 0x81;
    assert!(opened(many).is_some());
}
