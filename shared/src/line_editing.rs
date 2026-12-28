//! The line being typed: adding characters, taking them away, and its length limit.

/// The most characters one line can hold. Keys typed after that are ignored.
pub const LONGEST_LINE: usize = 200;

/// A line as it was typed. It only ever holds the characters from space to `~`.
#[derive(Clone, Copy, Debug)]
pub struct TypedLine {
    /// The characters, one byte each. Those from `length` on mean nothing.
    characters: [u8; LONGEST_LINE],
    /// How many characters the line has.
    length: usize,
}

impl TypedLine {
    /// An empty line.
    pub const fn new() -> TypedLine {
        TypedLine {
            characters: [0; LONGEST_LINE],
            length: 0,
        }
    }

    /// Adds a character at the end, unless the line is full or the character is none a line can
    /// hold.
    pub fn add(&mut self, character: char) {
        if !self.is_full() && (' '..='~').contains(&character) {
            self.characters[self.length] = character as u8;
            self.length += 1;
        }
    }

    /// Takes the last character away. An empty line stays empty.
    pub fn remove_last(&mut self) {
        self.length = self.length.saturating_sub(1);
    }

    /// Whether the line has reached its limit.
    pub fn is_full(&self) -> bool {
        self.length == LONGEST_LINE
    }

    /// The line as text.
    pub fn as_str(&self) -> &str {
        // Plain characters are always valid text, so the empty text never stands in for a line.
        str::from_utf8(&self.characters[..self.length]).unwrap_or_default()
    }
}

impl Default for TypedLine {
    fn default() -> TypedLine {
        TypedLine::new()
    }
}
