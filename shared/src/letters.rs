//! The shapes of the letters: the Spleen font, built into the program at its own four sizes.

mod spleen_12x24;
mod spleen_16x32;
mod spleen_32x64;
mod spleen_8x16;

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
pub fn letter(character: char, size: LetterSize) -> Letter {
    let shown = if (' '..='~').contains(&character) {
        character
    } else {
        '?'
    };
    let index = shown as usize - ' ' as usize;
    let rows: &[u32] = match size.height {
        64 => &spleen_32x64::LETTERS[index],
        32 => &spleen_16x32::LETTERS[index],
        24 => &spleen_12x24::LETTERS[index],
        _ => &spleen_8x16::LETTERS[index],
    };
    Letter { size, rows }
}
