//! The shapes of the letters ("glyphs"): the Spleen font, built into the program at its own four
//! sizes. A font kept as pixels, like this one, is a "bitmap font".

mod spleen_12x24;
mod spleen_16x32;
mod spleen_32x64;
mod spleen_8x16;

use crate::look::{LETTER_SIZES, LetterSize};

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
/// `size` must be one of [`LETTER_SIZES`].
pub fn letter(character: char, size: LetterSize) -> Letter {
    let shown = if (' '..='~').contains(&character) {
        character
    } else {
        '?'
    };
    let index = shown as usize - ' ' as usize;
    let [largest, large, medium, _] = LETTER_SIZES;
    let rows: &[u32] = if size == largest {
        &spleen_32x64::LETTERS[index]
    } else if size == large {
        &spleen_16x32::LETTERS[index]
    } else if size == medium {
        &spleen_12x24::LETTERS[index]
    } else {
        &spleen_8x16::LETTERS[index]
    };
    Letter { size, rows }
}
