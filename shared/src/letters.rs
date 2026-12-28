//! The shapes of the letters: the Spleen font, built into the program at its own four sizes.

use crate::look::LetterSize;

/// The shape of one letter at one size.
#[derive(Clone, Copy, Debug)]
pub struct Letter {
    /// The size it is drawn at.
    pub size: LetterSize,
    /// Its rows from top to bottom. In each, the highest bit is the leftmost pixel, and a bit that
    /// is set is drawn.
    pub rows: &'static [u32],
}

/// Finds the shape of a character from 32 (space) to 126 (`~`). Any other is shown as `?`.
///
/// `size` must be one of [`crate::look::LETTER_SIZES`].
pub fn letter(_character: char, _size: LetterSize) -> Letter {
    todo!("part B")
}
