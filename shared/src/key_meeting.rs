//! Where the keys of all keyboards meet, on their way to the one key decoder.
//!
//! Some keys send several codes, one after the other. If a code of another keyboard fell in
//! between, both keys would be misread. So only whole sequences are passed on: codes from the PS/2
//! keyboard, which come one by one, wait here for the rest of theirs. A USB keyboard's codes are
//! made by minos itself and are whole from the start.

/// The most codes one key sends at once: the Pause key's three.
const LONGEST: usize = 3;
/// Announces one more code.
const EXTENDED: u8 = 0xe0;
/// Announces two more codes. Only the Pause key sends it.
const PAUSE: u8 = 0xe1;

/// All codes a key sends when it goes down or comes up, in the classic PC numbering ("scan code
/// set 1"), such as `1e` for `a` or `e0 48` for the up arrow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct KeyCodes {
    /// The codes; what is not used is 0.
    codes: [u8; LONGEST],
    /// How many there are.
    count: usize,
}

impl KeyCodes {
    /// A key that sends one code.
    pub const fn plain(code: u8) -> KeyCodes {
        KeyCodes {
            codes: [code, 0, 0],
            count: 1,
        }
    }

    /// A key the first PC keyboards did not have: its code is announced by `e0`.
    pub const fn extended(code: u8) -> KeyCodes {
        KeyCodes {
            codes: [EXTENDED, code, 0],
            count: 2,
        }
    }

    /// The codes, in the order they are sent.
    pub fn as_slice(&self) -> &[u8] {
        &self.codes[..self.count]
    }
}

/// Puts the PS/2 keyboard's codes together to whole sequences.
#[derive(Debug, Default)]
pub struct KeyMeeting {
    /// The beginning of a sequence whose rest has not come yet.
    waiting: KeyCodes,
}

impl KeyMeeting {
    /// Nothing waits.
    pub fn new() -> KeyMeeting {
        KeyMeeting::default()
    }

    /// Takes the next code from the PS/2 keyboard. Gives the whole sequence once this completes it.
    pub fn add_ps2_code(&mut self, code: u8) -> Option<KeyCodes> {
        let KeyCodes { codes, count } = &mut self.waiting;
        codes[*count] = code;
        *count += 1;
        let wanted = match codes[0] {
            EXTENDED => 2,
            PAUSE => 3,
            _ => 1,
        };
        (*count == wanted).then(|| core::mem::take(&mut self.waiting))
    }
}
