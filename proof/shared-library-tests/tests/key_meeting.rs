//! The place where the keys of a PS/2 keyboard and of USB keyboards meet: only whole keys pass.

use shared::key_decoding::{Key, KeyDecoder};
use shared::key_meeting::{KeyCodes, KeyMeeting};

/// The codes of `a`, and of the up arrow behind the code that announces it.
const A: u8 = 0x1e;
/// See above.
const EXTENDED: u8 = 0xe0;
/// See above.
const UP: u8 = 0x48;

#[test]
fn a_key_of_one_code_passes_at_once() {
    let mut meeting = KeyMeeting::new();
    let codes = meeting.add_ps2_code(A);
    assert_eq!(codes, Some(KeyCodes::plain(A)));
    assert_eq!(codes.unwrap().as_slice(), [A]);
}

#[test]
fn a_key_of_two_codes_waits_for_the_second() {
    let mut meeting = KeyMeeting::new();
    assert_eq!(meeting.add_ps2_code(EXTENDED), None);
    let codes = meeting.add_ps2_code(UP);
    assert_eq!(codes, Some(KeyCodes::extended(UP)));
    assert_eq!(codes.unwrap().as_slice(), [EXTENDED, UP]);
    // And the next key starts afresh.
    assert_eq!(meeting.add_ps2_code(A), Some(KeyCodes::plain(A)));
}

#[test]
fn pause_passes_as_one_key_each_way() {
    let mut meeting = KeyMeeting::new();
    let passed: Vec<_> = [0xe1, 0x1d, 0x45, 0xe1, 0x9d, 0xc5]
        .into_iter()
        .filter_map(|code| meeting.add_ps2_code(code))
        .map(|codes| codes.as_slice().to_vec())
        .collect();
    assert_eq!(passed, [[0xe1, 0x1d, 0x45], [0xe1, 0x9d, 0xc5]]);
}

#[test]
fn a_usb_key_between_two_ps2_codes_spoils_neither() {
    let mut meeting = KeyMeeting::new();
    let mut decoder = KeyDecoder::new();
    let mut keys = Vec::new();
    let mut understand = |codes: KeyCodes| {
        keys.extend(
            codes
                .as_slice()
                .iter()
                .filter_map(|&code| decoder.decode(code)),
        );
    };
    // The arrow's first code has come, its second is late, and meanwhile a USB keyboard's `a`.
    for codes in [
        meeting.add_ps2_code(EXTENDED),
        Some(KeyCodes::plain(A)),
        meeting.add_ps2_code(UP),
    ] {
        codes.into_iter().for_each(&mut understand);
    }
    assert_eq!(keys, [Key::Character('a'), Key::Up]);
}
