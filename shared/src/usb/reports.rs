//! What USB keyboards send, turned into the codes a PS/2 keyboard would send for the same keys.
//!
//! The two work the opposite way round. A PS/2 keyboard says "this key went down", then "it came
//! up". A USB keyboard sends a report: a list of all keys that are down at this moment. In the
//! simple form ("boot protocol", HID 1.11, appendix B) that is 8 bytes: one with a bit for each
//! Shift, Ctrl, Alt and Windows key, one without meaning, and room for six more keys by their
//! numbers. So minos compares each report with the one before and finds out what went down or up.
//!
//! The codes then go through the one key decoder. So Shift, Caps Lock and the number pad behave
//! alike on both kinds of keyboard.

use super::repeating::Repeating;
use super::{KeySource, MOST_CONTROLLERS, MOST_PLACES, Moment};
use crate::key_meeting::KeyCodes;

/// The bytes of a report in the simple form.
const REPORT_SIZE: usize = 8;
/// A report in the simple form.
type Report = [u8; REPORT_SIZE];
/// The report of a keyboard with nothing held down.
const NOTHING_HELD: Report = [0; REPORT_SIZE];
/// Where the numbers of the held keys start in a report.
const FIRST_KEY: usize = 2;
/// Numbers up to this one stand for no key. 1 to 3 say that the keyboard cannot tell which keys are
/// down, usually because there are too many ("rollover error").
const LAST_NO_KEY: u8 = 3;

/// How many reports can wait here to be turned into codes. The controller is looked at often, and
/// all that wait are taken each time, so this is far more than ever comes together.
const MOST_WAITING: usize = 256;

/// What waits to be dealt with.
#[derive(Clone, Copy, Debug)]
enum Waiting {
    /// A report whose codes were not passed on yet.
    Report(Report),
    /// Reading the keyboard went wrong after the reports before this one.
    Stopped,
}

/// The keys of all USB keyboards.
#[derive(Debug)]
pub(super) struct Keys {
    /// What is held down on each keyboard, as far as its codes were passed on.
    held: [[Report; MOST_PLACES]; MOST_CONTROLLERS],
    /// What was not dealt with yet, in a ring, with the keyboard each thing came from.
    waiting: [(KeySource, Waiting); MOST_WAITING],
    /// The oldest of them.
    first: usize,
    /// How many wait.
    count: usize,
    /// The key that is held down now, which types again and again.
    repeating: Repeating,
}

impl Keys {
    /// Nothing held down anywhere.
    pub(super) const fn new() -> Keys {
        Keys {
            held: [[NOTHING_HELD; MOST_PLACES]; MOST_CONTROLLERS],
            waiting: [(KeySource::Ps2, Waiting::Stopped); MOST_WAITING],
            first: 0,
            count: 0,
            repeating: Repeating::new(),
        }
    }

    /// Takes a report of a keyboard. One that is too short types nothing. Of a longer one only the
    /// simple form counts.
    pub(super) fn add_report(&mut self, from: KeySource, bytes: &[u8]) {
        if let Some(&report) = bytes.first_chunk() {
            self.add(from, Waiting::Report(report));
        }
    }

    /// Lets go of all keys of a keyboard, because no more reports will come from it.
    pub(super) fn let_go_of_all(&mut self, from: KeySource) {
        self.add(from, Waiting::Report(NOTHING_HELD));
    }

    /// Reading a keyboard went wrong and is begun anew. A report may be lost, perhaps the one that
    /// lets go of the key that is held, so that key must not go on typing. Which keys are down says
    /// the next report.
    pub(super) fn reading_stopped(&mut self, from: KeySource) {
        self.add(from, Waiting::Stopped);
    }

    /// Puts something behind the others. If there is no room, the oldest is dropped: every report
    /// says all that is down, so the next one of that keyboard puts right what was missed.
    fn add(&mut self, from: KeySource, what: Waiting) {
        if self.count == MOST_WAITING {
            self.drop_first();
        }
        self.waiting[(self.first + self.count) % MOST_WAITING] = (from, what);
        self.count += 1;
    }

    /// Takes the oldest thing away.
    fn drop_first(&mut self) {
        self.first = (self.first + 1) % MOST_WAITING;
        self.count -= 1;
    }

    /// The codes of the next key that went down or up. When no report is left, those of the key
    /// that is held down, if it is time for it to type again.
    pub(super) fn next_codes(&mut self, now: Moment) -> Option<(KeySource, KeyCodes)> {
        self.repeating.look(now);
        while self.count > 0 {
            let (from, what) = self.waiting[self.first];
            let Waiting::Report(report) = what else {
                self.repeating.keyboard_stopped(from);
                self.drop_first();
                continue;
            };
            let Some(change) = self
                .held_by(from)
                .and_then(|held| take_next_change(held, report))
            else {
                self.drop_first();
                continue;
            };
            let Some(codes) = codes_of(change.key) else {
                continue; // A key PS/2 keyboards of old did not have. It means nothing to minos.
            };
            if change.is_down {
                self.repeating
                    .key_down(from, codes, is_modifier(change.key), now);
                return Some((from, codes));
            }
            self.repeating.key_up(from, codes);
            return Some((from, released(codes)));
        }
        self.repeating.next(now)
    }

    /// What is held down on a keyboard.
    fn held_by(&mut self, from: KeySource) -> Option<&mut Report> {
        match from {
            KeySource::Ps2 => None,
            KeySource::Usb { controller, place } => self
                .held
                .get_mut(usize::from(controller).checked_sub(1)?)?
                .get_mut(usize::from(place.0)),
        }
    }
}

/// A key that went down or came up.
struct Change {
    /// The key's number.
    key: u8,
    /// Whether it went down.
    is_down: bool,
}

/// The number of the first of the eight keys that have a bit each: the left Ctrl key.
const FIRST_MODIFIER: u8 = 0xe0;

/// Whether a key only changes what others mean: Shift, Ctrl, Alt and the Windows key.
fn is_modifier(key: u8) -> bool {
    key >= FIRST_MODIFIER
}

/// Finds one key that is held in only one of the two reports, and notes it in `held`. Shift and its
/// kind come first, so that a letter pressed together with Shift is a capital. Then what came up,
/// then what went down.
fn take_next_change(held: &mut Report, report: Report) -> Option<Change> {
    let changed_bits = held[0] ^ report[0];
    if changed_bits != 0 {
        let place = changed_bits.trailing_zeros() as u8;
        let bit = 1 << place;
        held[0] ^= bit;
        return Some(Change {
            key: FIRST_MODIFIER + place,
            is_down: report[0] & bit != 0,
        });
    }

    let pressed = &report[FIRST_KEY..];
    if pressed.iter().any(|key| (1..=LAST_NO_KEY).contains(key)) {
        return None; // The keyboard does not know which keys are down: all stay as they were.
    }
    let room = &mut held[FIRST_KEY..];
    if let Some(gone) = room
        .iter_mut()
        .find(|key| **key != 0 && !pressed.contains(key))
    {
        let key = core::mem::take(gone);
        return Some(Change {
            key,
            is_down: false,
        });
    }
    let new = *pressed
        .iter()
        .find(|key| **key != 0 && !room.contains(key))?;
    // There is always room: what is no longer pressed has just been taken out.
    *room.iter_mut().find(|key| **key == 0)? = new;
    Some(Change {
        key: new,
        is_down: true,
    })
}

/// Whether a report holds a key, or anything else, that the one before did not. Then the test copy
/// shows its numbers. That works for reports in a form minos cannot read as well.
pub(super) fn gains_a_key(before: [u8; REPORT_SIZE], bytes: &[u8]) -> bool {
    bytes
        .iter()
        .zip(before)
        .enumerate()
        .any(|(place, (&byte, before_there))| {
            if place < FIRST_KEY {
                byte & !before_there != 0
            } else {
                byte != 0 && !before[FIRST_KEY..].contains(&byte)
            }
        })
}

/// The codes a key sends when it comes up: the same as when it goes down, with the highest bit of
/// the last one set.
fn released(codes: KeyCodes) -> KeyCodes {
    const RELEASED: u8 = 0x80;
    match *codes.as_slice() {
        [announced, code] if announced == EXTENDED => KeyCodes::extended(code | RELEASED),
        [code, ..] => KeyCodes::plain(code | RELEASED),
        [] => codes,
    }
}

/// Announces a key the first PC keyboards did not have.
const EXTENDED: u8 = 0xe0;

/// The codes of the keys from number 4 on, in the order of their USB numbers ("HID usage tables",
/// 10). Those above 0xff are announced by `e0`; 0 stands for a key without a code here. The Pause
/// key is one of these: it sends a row of codes that means nothing to minos.
#[rustfmt::skip]
const CODES: [u16; 98] = [
    // a to z
    0x1e, 0x30, 0x2e, 0x20, 0x12, 0x21, 0x22, 0x23, 0x17, 0x24, 0x25, 0x26, 0x32,
    0x31, 0x18, 0x19, 0x10, 0x13, 0x1f, 0x14, 0x16, 0x2f, 0x11, 0x2d, 0x15, 0x2c,
    // 1 to 9, then 0
    0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b,
    // Enter, Esc, Backspace, Tab, Space
    0x1c, 0x01, 0x0e, 0x0f, 0x39,
    // - = [ ] \, the key some other keyboards have in place of \, then ; ' ` , . /
    0x0c, 0x0d, 0x1a, 0x1b, 0x2b, 0x2b, 0x27, 0x28, 0x29, 0x33, 0x34, 0x35,
    // Caps Lock
    0x3a,
    // F1 to F12
    0x3b, 0x3c, 0x3d, 0x3e, 0x3f, 0x40, 0x41, 0x42, 0x43, 0x44, 0x57, 0x58,
    // Print Screen, Scroll Lock, Pause
    0xe037, 0x46, 0,
    // Insert, Home, Page Up, Delete, End, Page Down
    0xe052, 0xe047, 0xe049, 0xe053, 0xe04f, 0xe051,
    // Right, left, down, up
    0xe04d, 0xe04b, 0xe050, 0xe048,
    // The number pad: Num Lock, / * - +, Enter, 1 to 9, 0, the point
    0x45, 0xe035, 0x37, 0x4a, 0x4e, 0xe01c,
    0x4f, 0x50, 0x51, 0x4b, 0x4c, 0x4d, 0x47, 0x48, 0x49, 0x52, 0x53,
    // The key beside the left Shift on other keyboards, then the menu key
    0x56, 0xe05d,
];

/// The codes of the eight keys that have a bit each: Ctrl, Shift, Alt and Windows, left then right.
const MODIFIER_CODES: [u16; 8] = [0x1d, 0x2a, 0x38, 0xe05b, 0xe01d, 0x36, 0xe038, 0xe05c];

/// The codes a key sends when it goes down.
fn codes_of(key: u8) -> Option<KeyCodes> {
    /// The number of the key `a`, the first there is.
    const FIRST: u8 = 4;
    let (list, first): (&[u16], u8) = if is_modifier(key) {
        (&MODIFIER_CODES, FIRST_MODIFIER)
    } else {
        (&CODES, FIRST)
    };
    let code = *list.get(usize::from(key.checked_sub(first)?))?;
    match code.to_be_bytes() {
        [0, 0] => None,
        [0, code] => Some(KeyCodes::plain(code)),
        [_, code] => Some(KeyCodes::extended(code)),
    }
}
