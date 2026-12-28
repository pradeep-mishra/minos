//! The grid of letters both screens are drawn on: how large a letter is on this screen, how many
//! fit, and where each cell stands.

use crate::letters::letter;
use crate::look::{
    COLUMNS_WANTED, Colour, LETTER_SIZES, LetterSize, ROWS_WANTED, TEXT_COLUMN, WIDEST_TEXT,
};
use crate::picture::Picture;

/// A picture divided into equal cells, one letter each ("character cells").
#[derive(Clone, Copy, Debug)]
pub(crate) struct Grid {
    /// Where to draw.
    picture: Picture,
    /// The size of every letter on this screen.
    letter_size: LetterSize,
    /// The colour behind every letter.
    ground: Colour,
}

impl Grid {
    /// Divides a picture into cells of the largest letter that leaves enough of them. Draws
    /// nothing.
    pub(crate) fn new(picture: Picture, ground: Colour) -> Grid {
        let [.., smallest] = LETTER_SIZES;
        let letter_size = LETTER_SIZES
            .into_iter()
            .find(|size| {
                picture.width() / size.width >= COLUMNS_WANTED
                    && rows(&picture, *size) >= ROWS_WANTED
            })
            .unwrap_or(smallest);
        Grid {
            picture,
            letter_size,
            ground,
        }
    }

    /// How many rows of text fit.
    pub(crate) fn rows(&self) -> u32 {
        rows(&self.picture, self.letter_size)
    }

    /// The first column right of the text. The column at the screen's edge always stays empty.
    pub(crate) fn text_end(&self) -> u32 {
        let columns = self.picture.width() / self.letter_size.width;
        (TEXT_COLUMN + WIDEST_TEXT).min(columns.saturating_sub(1))
    }

    /// Fills the whole picture with the ground.
    pub(crate) fn fill_with_ground(&self) {
        self.picture.fill_rectangle(
            0,
            0,
            self.picture.width(),
            self.picture.height(),
            self.ground,
        );
    }

    /// Draws a character in a cell, over whatever stood there.
    pub(crate) fn draw_character(&self, column: u32, row: u32, character: char, colour: Colour) {
        let (left, top) = self.corner(column, row);
        let letter = letter(character, self.letter_size);
        self.picture
            .draw_letter(left, top, letter, colour, self.ground);
    }

    /// Fills a cell with one colour.
    pub(crate) fn fill_cell(&self, column: u32, row: u32, colour: Colour) {
        let (left, top) = self.corner(column, row);
        let LetterSize { width, height } = self.letter_size;
        self.picture
            .fill_rectangle(left, top, width, height, colour);
    }

    /// Draws a hollow box as large as a cell.
    pub(crate) fn draw_hollow_box(&self, column: u32, row: u32, colour: Colour) {
        self.fill_cell(column, row, colour);
        let (left, top) = self.corner(column, row);
        let LetterSize { width, height } = self.letter_size;
        let line = self.letter_size.box_line();
        self.picture.fill_rectangle(
            left + line,
            top + line,
            width - 2 * line,
            height - 2 * line,
            self.ground,
        );
    }

    /// The pixel in the top left corner of a cell: its column and its row in the picture.
    fn corner(&self, column: u32, row: u32) -> (u32, u32) {
        let size = self.letter_size;
        (
            column * size.width,
            size.first_row_top() + row * size.row_height() + size.air_above(),
        )
    }
}

/// How many rows of text of this size fit a picture: the whole ones, minus one for the air above
/// the first and below the last.
fn rows(picture: &Picture, size: LetterSize) -> u32 {
    (picture.height() / size.row_height()).saturating_sub(1)
}
