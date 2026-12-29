//! Turns the codes a keyboard sends ("scan codes") into the characters and keys they mean, on a US
//! keyboard.
//!
//! A key sends one code when it goes down ("make code") and another when it comes up ("break
//! code"); some send several. So the decoder has to remember what came before: whether Shift is
//! held, whether Caps Lock is on.

/// A key that means something to minos.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    /// A key that types a character, from space to `~`, with Shift and Caps Lock already applied.
    Character(char),
    /// The main Enter key.
    Enter,
    /// Backspace.
    Backspace,
    /// The up arrow.
    Up,
    /// The down arrow.
    Down,
}

/// Set in a code when its key comes up.
const RELEASED: u8 = 0x80;
/// Announces one more code, of a key the first PC keyboards did not have, such as the arrows.
const EXTENDED: u8 = 0xe0;
/// Announces two more codes. Only the Pause key sends it.
const PAUSE: u8 = 0xe1;

/// The keys that type characters. Neighbours on the keyboard have neighbouring codes, so each row
/// is the code of its first key, what the keys type, and what they type with Shift.
const CHARACTER_ROWS: [(u8, &[u8], &[u8]); 5] = [
    (0x02, b"1234567890-=", b"!@#$%^&*()_+"),
    (0x10, b"qwertyuiop[]", b"QWERTYUIOP{}"),
    (0x1e, b"asdfghjkl;'`", b"ASDFGHJKL:\"~"),
    (0x2b, b"\\zxcvbnm,./", b"|ZXCVBNM<>?"),
    (0x39, b" ", b" "),
];

/// Remembers what is held down, and turns codes into keys.
#[derive(Debug, Default)]
pub struct KeyDecoder {
    /// What the codes before this one announced.
    announced: Announced,
    /// The left and the right Shift, and whether each is held.
    shift_held: [bool; 2],
    /// The same for Ctrl.
    ctrl_held: [bool; 2],
    /// The same for Alt.
    alt_held: [bool; 2],
    /// Whether the Caps Lock key is held. It repeats like any key, but switches only once.
    caps_lock_held: bool,
    /// Whether Caps Lock is on.
    caps_lock_on: bool,
}

/// What the codes so far say about the next one.
#[derive(Clone, Copy, Debug, Default)]
enum Announced {
    /// Nothing: it stands for itself.
    #[default]
    Nothing,
    /// It belongs to a key the first PC keyboards did not have.
    Extended,
    /// It and this many after it belong to the Pause key and mean nothing.
    Pause(u8),
}

impl KeyDecoder {
    /// A decoder with nothing held down and Caps Lock off.
    pub fn new() -> KeyDecoder {
        KeyDecoder::default()
    }

    /// Takes the next code from the keyboard, in the classic PC numbering ("scan code set 1", which
    /// the keyboard driver always delivers). Gives a key when one goes down or repeats, and nothing
    /// for a key that comes up, that means nothing to minos, or whose code is not complete yet.
    ///
    /// While Ctrl or Alt is held it gives nothing at all. Shift and Caps Lock are still noted then,
    /// so that the next character is right once Ctrl or Alt has been let go.
    pub fn decode(&mut self, code: u8) -> Option<Key> {
        let key = self.understand(code);
        let is_combination = self.ctrl_held.contains(&true) || self.alt_held.contains(&true);
        key.filter(|_| !is_combination)
    }

    /// Whether Caps Lock is on.
    pub fn is_caps_lock_on(&self) -> bool {
        self.caps_lock_on
    }

    /// Understands the next code, whether Ctrl or Alt is held or not.
    fn understand(&mut self, code: u8) -> Option<Key> {
        match core::mem::take(&mut self.announced) {
            Announced::Pause(more) => {
                if more > 0 {
                    self.announced = Announced::Pause(more - 1);
                }
                None
            }
            _ if code == PAUSE => {
                self.announced = Announced::Pause(1);
                None
            }
            _ if code == EXTENDED => {
                self.announced = Announced::Extended;
                None
            }
            Announced::Extended => self.decode_extended(code),
            Announced::Nothing => self.decode_plain(code),
        }
    }

    /// Understands a code that stands for itself.
    fn decode_plain(&mut self, code: u8) -> Option<Key> {
        let is_down = code & RELEASED == 0;
        match code & !RELEASED {
            0x2a => self.shift_held[0] = is_down,
            0x36 => self.shift_held[1] = is_down,
            0x1d => self.ctrl_held[0] = is_down,
            0x38 => self.alt_held[0] = is_down,
            0x3a => {
                self.caps_lock_on ^= is_down && !self.caps_lock_held;
                self.caps_lock_held = is_down;
            }
            0x1c if is_down => return Some(Key::Enter),
            0x0e if is_down => return Some(Key::Backspace),
            _ if is_down => return self.character(code).map(Key::Character),
            _ => {}
        }
        None
    }

    /// Understands a code that was announced as extended. Most of these keys mean nothing to minos.
    /// The number pad's Enter is among them: without the announcement, its code is the main
    /// Enter's.
    fn decode_extended(&mut self, code: u8) -> Option<Key> {
        let is_down = code & RELEASED == 0;
        match code & !RELEASED {
            0x1d => self.ctrl_held[1] = is_down,
            0x38 => self.alt_held[1] = is_down,
            0x48 if is_down => return Some(Key::Up),
            0x50 if is_down => return Some(Key::Down),
            _ => {}
        }
        None
    }

    /// The character a key types, given what is held and whether Caps Lock is on.
    fn character(&self, code: u8) -> Option<char> {
        CHARACTER_ROWS
            .iter()
            .find_map(|(first_code, plain, shifted)| {
                let place = usize::from(code.checked_sub(*first_code)?);
                // Caps Lock works on letters only, and there it turns Shift around.
                let is_letter = plain.get(place)?.is_ascii_alphabetic();
                let is_shifted = self.shift_held.contains(&true) ^ (self.caps_lock_on && is_letter);
                let row = if is_shifted { shifted } else { plain };
                Some(char::from(row[place]))
            })
    }
}
