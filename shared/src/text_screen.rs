//! The text screen minos uses while it runs: a grid of letters on the dark ground, which scrolls.
//!
//! It remembers which letter stands in each cell, and redraws only the cells that change. That is
//! what keeps scrolling quick on a large screen.
//!
//! How an answer is printed:
//!
//! ```ignore
//! screen.print(Ink::Quiet, "Total ");
//! screen.print(Ink::Text, format_args!("{total:>5} MB"));
//! screen.end_line();
//! ```

use core::fmt::Display;

use crate::picture::Picture;

/// What a piece of text is, which decides its colour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ink {
    /// An answer.
    Text,
    /// Something typed or that can be typed: typed lines and command names.
    Typed,
    /// A label, a column head or a count.
    Quiet,
    /// A number or `>` in the margin.
    Mark,
}

/// One place for a letter on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    /// The character shown.
    character: char,
    /// What it is, which decides its colour.
    ink: Ink,
}

impl Cell {
    /// A cell with nothing in it.
    pub const EMPTY: Cell = Cell {
        character: ' ',
        ink: Ink::Text,
    };
}

/// The text screen. There is one, owned by whoever runs the main loop.
pub struct TextScreen {
    /// Where to draw.
    #[expect(dead_code, reason = "part B draws with it")]
    picture: Picture,
    /// What stands in each cell, row by row.
    #[expect(dead_code, reason = "part B draws with it")]
    cells: &'static mut [Cell],
}

impl TextScreen {
    /// How many cells the caller must provide to [`TextScreen::new`] for this picture.
    pub fn cells_needed(_picture: &Picture) -> usize {
        todo!("part B")
    }

    /// Takes over the picture, chooses the letter size, fills everything with the dark ground and
    /// puts the writing place at the start of the first row.
    ///
    /// `cells` must hold at least [`TextScreen::cells_needed`] cells; what is in them does not
    /// matter.
    pub fn new(picture: Picture, cells: &'static mut [Cell]) -> TextScreen {
        TextScreen { picture, cells }
    }

    /// Prints at the writing place, starting at the text column and wrapping between words. Text
    /// from several calls on one line wraps as if it were one sentence.
    pub fn print(&mut self, _ink: Ink, _words: impl Display) {
        todo!("part B")
    }

    /// Prints like [`TextScreen::print`], but wraps at the last cell of the row, wherever that
    /// falls in a word. For text shown exactly as it was typed.
    pub fn print_as_typed(&mut self, _ink: Ink, _words: impl Display) {
        todo!("part B")
    }

    /// Prints a number right-aligned in the margin of the current row, where the prompt has its
    /// own.
    pub fn print_number_in_margin(&mut self, _number: u64) {
        todo!("part B")
    }

    /// Ends the row: the writing place moves to the text column of the next one. On the last row
    /// everything moves up by one. Called with nothing printed, it leaves an empty row.
    pub fn end_line(&mut self) {
        todo!("part B")
    }

    /// Empties the screen and puts the writing place back at the start of the first row.
    pub fn clear(&mut self) {
        todo!("part B")
    }
}
