//! Key decoding: from the codes of a US keyboard, in the classic PC numbering, to characters.

use std::collections::BTreeSet;

use shared::key_decoding::{Key, KeyDecoder};

/// Codes used below, by the key they belong to. Adding [`RELEASED`] gives the code for letting go.
const A: u8 = 0x1e;
/// The `1` above the letters.
const ONE: u8 = 0x02;
/// The left Shift.
const LEFT_SHIFT: u8 = 0x2a;
/// The right Shift.
const RIGHT_SHIFT: u8 = 0x36;
/// Caps Lock.
const CAPS_LOCK: u8 = 0x3a;
/// The left Ctrl.
const CTRL: u8 = 0x1d;
/// The left Alt.
const ALT: u8 = 0x38;
/// Comes before the code of the arrows and of other keys that old keyboards did not have.
const EXTENDED: u8 = 0xe0;
/// Set in a key's code when the key comes up.
const RELEASED: u8 = 0x80;

/// Gives all codes to one new decoder, and what came out.
fn keys(codes: &[u8]) -> Vec<Key> {
    let mut decoder = KeyDecoder::new();
    codes
        .iter()
        .filter_map(|&code| decoder.decode(code))
        .collect()
}

/// The characters among some keys.
fn typed(codes: &[u8]) -> String {
    keys(codes)
        .into_iter()
        .map(|key| match key {
            Key::Character(character) => character,
            other => panic!("{other:?} types nothing"),
        })
        .collect()
}

#[test]
fn a_us_keyboard_types_all_95_characters() {
    let mut characters = BTreeSet::new();
    for code in 0..RELEASED {
        for key in keys(&[code]).into_iter().chain(keys(&[LEFT_SHIFT, code])) {
            if let Key::Character(character) = key {
                characters.insert(character);
            }
        }
    }
    assert_eq!(characters, (' '..='~').collect());
}

#[test]
fn either_shift_and_caps_lock_make_capitals() {
    assert_eq!(typed(&[A, A | RELEASED, ONE]), "a1");
    for shift in [LEFT_SHIFT, RIGHT_SHIFT] {
        let released = shift | RELEASED;
        assert_eq!(typed(&[shift, A, ONE, released, A, ONE]), "A!a1");
    }
    // Letting go of one Shift leaves the other.
    assert_eq!(
        typed(&[LEFT_SHIFT, RIGHT_SHIFT, LEFT_SHIFT | RELEASED, A]),
        "A"
    );
    let caps_lock_pressed = [CAPS_LOCK, CAPS_LOCK | RELEASED];
    let with_caps_lock = [&caps_lock_pressed[..], &[A, ONE, LEFT_SHIFT, A, ONE]].concat();
    assert_eq!(typed(&with_caps_lock), "A1a!");
    let twice = [&caps_lock_pressed[..], &caps_lock_pressed[..], &[A]].concat();
    assert_eq!(typed(&twice), "a");
}

#[test]
fn a_held_key_repeats_but_a_held_caps_lock_switches_once() {
    assert_eq!(typed(&[A, A, A, A | RELEASED]), "aaa");
    assert_eq!(typed(&[CAPS_LOCK, CAPS_LOCK, CAPS_LOCK | RELEASED, A]), "A");
}

#[test]
fn enter_backspace_and_the_arrows_are_keys_of_their_own() {
    assert_eq!(
        keys(&[0x1c, 0x0e, EXTENDED, 0x48, EXTENDED, 0x50]),
        [Key::Enter, Key::Backspace, Key::Up, Key::Down]
    );
}

#[test]
fn all_other_keys_mean_nothing_and_disturb_nothing() {
    // Esc, Tab, Alt, F1 to F12, the number pad, and the extra key of other countries' keyboards.
    let plain = (0x3b..=0x58).chain([0x01, 0x0f, 0x37]);
    for code in plain {
        assert_eq!(typed(&[code, code | RELEASED, A]), "a", "{code:#x}");
    }
    // The same codes after the mark for extended keys: Enter and `/` of the number pad, left,
    // right, Home, End, Delete, the Windows keys and all others but the two arrows.
    // No key has a code from 0x60 on: released, it would look like the mark itself.
    for code in (0..0x60).filter(|code| ![0x48, 0x50, 0x1d, 0x38].contains(code)) {
        let codes = [EXTENDED, code, EXTENDED, code | RELEASED, A];
        assert_eq!(typed(&codes), "a", "extended {code:#x}");
    }
    // Pause sends six codes at once, among them those of Ctrl and Num Lock.
    assert_eq!(typed(&[0xe1, 0x1d, 0x45, 0xe1, 0x9d, 0xc5, A]), "a");
}

#[test]
fn keys_pressed_with_ctrl_or_alt_do_nothing() {
    for held in [CTRL, ALT] {
        // Enter, Backspace, and the up and down arrows.
        let others = [0x1c, 0x0e, EXTENDED, 0x48, EXTENDED, 0x50];
        for held in [&[held][..], &[EXTENDED, held]] {
            assert_eq!(keys(&[held, &others].concat()), []);
        }
        assert_eq!(typed(&[held, A, ONE, held | RELEASED, A]), "a");
        let right_one = [EXTENDED, held, A, EXTENDED, held | RELEASED, A];
        assert_eq!(typed(&right_one), "a");
    }
}

#[test]
fn letting_go_of_one_ctrl_or_alt_leaves_the_other() {
    for held in [CTRL, ALT] {
        let (left, right) = ([held], [EXTENDED, held]);
        let (left_released, right_released) = ([held | RELEASED], [EXTENDED, held | RELEASED]);
        for (first_released, second_released) in [
            (&left_released[..], &right_released[..]),
            (&right_released[..], &left_released[..]),
        ] {
            let codes = [
                &left[..],
                &right,
                first_released,
                &[A],
                second_released,
                &[ONE],
            ];
            assert_eq!(typed(&codes.concat()), "1", "{held:#x}");
        }
    }
}

#[test]
fn shift_and_caps_lock_are_noted_while_ctrl_or_alt_is_held() {
    for held in [CTRL, ALT] {
        let released = held | RELEASED;
        for shift in [LEFT_SHIFT, RIGHT_SHIFT] {
            let shift_released = shift | RELEASED;
            assert_eq!(typed(&[held, shift, A, released, A]), "A");
            assert_eq!(typed(&[shift, held, shift_released, A, released, A]), "a");
        }
        let caps_lock = [held, CAPS_LOCK, CAPS_LOCK | RELEASED, A, released, A, ONE];
        assert_eq!(typed(&caps_lock), "A1");
    }
}
