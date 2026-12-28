//! Turns the codes a keyboard sends into the characters and keys they mean, on a US keyboard.
//!
//! A key sends one code when it goes down and another when it comes up; some send several. So the
//! decoder has to remember what came before: whether Shift is held, whether Caps Lock is on.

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

/// Remembers what is held down, and turns codes into keys.
#[derive(Debug, Default)]
pub struct KeyDecoder {
    /// Whether Caps Lock is on.
    #[expect(dead_code, reason = "part B uses it")]
    caps_lock_on: bool,
}

impl KeyDecoder {
    /// A decoder with nothing held down and Caps Lock off.
    pub fn new() -> KeyDecoder {
        KeyDecoder::default()
    }

    /// Takes the next code from the keyboard, in the classic PC numbering ("scan code set 1", which
    /// the keyboard driver always delivers). Gives a key when one goes down or repeats, and nothing
    /// for a key that comes up, that means nothing to minos, or whose code is not complete yet.
    pub fn decode(&mut self, _code: u8) -> Option<Key> {
        todo!("part B")
    }
}
