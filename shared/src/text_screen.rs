//! The text screen minos uses while it runs: a grid of letters on the dark ground, which scrolls.
//! On other systems it is called the "console".
//!
//! It remembers what stands in each cell, and redraws only the cells that change. That is what
//! keeps scrolling quick on a large screen.
//!
//! How an answer is printed:
//!
//! ```ignore
//! screen.print(Ink::Quiet, "Total ");
//! screen.print(Ink::Text, format_args!("{total:>5} MB"));
//! screen.end_line();
//! ```
//!
//! The USB test copy uses it in another way: nothing scrolls there, and each row has its fixed place
//! ([`TextScreen::row`]).

use core::fmt::{self, Display, Write};

use crate::grid::Grid;
use crate::look::{self, Colour, MARGIN_NUMBER_WIDTH, PROMPT_SIGN_COLUMN, TEXT_COLUMN};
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

impl Ink {
    /// The colour it is drawn in.
    fn colour(self) -> Colour {
        match self {
            Ink::Text => look::TEXT,
            Ink::Typed => look::TYPED,
            Ink::Quiet => look::QUIET,
            Ink::Mark => look::MARK,
        }
    }
}

/// How the cursor after a typed line looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cursor {
    /// A filled block: more can be typed.
    Full,
    /// A hollow box: the line has reached its limit, so further keys are ignored.
    Hollow,
}

/// One place for a letter on the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell(Content);

/// What a cell shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Content {
    /// Nothing but the ground.
    Empty,
    /// A letter in its colour.
    Letter(char, Ink),
    /// The cursor.
    Cursor(Cursor),
}

impl Cell {
    /// A cell with nothing in it.
    pub const EMPTY: Cell = Cell(Content::Empty);

    /// A cell with a character in it.
    fn with(character: char, ink: Ink) -> Cell {
        if character == ' ' {
            Cell::EMPTY
        } else {
            Cell(Content::Letter(character, ink))
        }
    }
}

/// The text screen. There is one, owned by whoever runs the main loop.
pub struct TextScreen {
    /// Where each cell stands on the picture.
    grid: Grid,
    /// What stands in each cell, row by row. Only cells up to the end of the text are kept, since
    /// nothing is ever printed right of it.
    cells: &'static mut [Cell],
    /// The row of the writing place, where the next letter goes.
    row: u32,
    /// The column of the writing place.
    column: u32,
    /// Whether the word at the end of a full row is known to be whole, since a space came after it.
    last_word_is_whole: bool,
    /// The row where the line being typed starts.
    typed_line_row: u32,
}

impl TextScreen {
    /// How many cells the caller must provide to [`TextScreen::new`] for this picture.
    pub fn cells_needed(picture: &Picture) -> usize {
        let grid = Grid::new(*picture, look::GROUND);
        grid.rows() as usize * grid.text_end() as usize
    }

    /// Takes over the picture, chooses the letter size, fills everything with the dark ground and
    /// puts the writing place at the start of the first row.
    ///
    /// `cells` must hold at least [`TextScreen::cells_needed`] cells; what is in them does not
    /// matter.
    pub fn new(picture: Picture, cells: &'static mut [Cell]) -> TextScreen {
        let grid = Grid::new(picture, look::GROUND);
        cells.fill(Cell::EMPTY);
        grid.fill_with_ground();
        TextScreen {
            grid,
            cells,
            row: 0,
            column: TEXT_COLUMN,
            last_word_is_whole: false,
            typed_line_row: 0,
        }
    }

    /// Prints at the writing place, starting at the text column and wrapping between words. Text
    /// from several calls on one line wraps as if it were one sentence.
    pub fn print(&mut self, ink: Ink, words: impl Display) {
        self.print_each(words, |screen, character| {
            screen.add_to_sentence(character, ink);
        });
    }

    /// Prints like [`TextScreen::print`], but wraps at the last cell of the row, wherever that
    /// falls in a word. For text shown exactly as it was typed.
    pub fn print_as_typed(&mut self, ink: Ink, words: impl Display) {
        self.print_each(words, |screen, character| {
            if screen.column == screen.grid.text_end() {
                screen.end_line();
            }
            screen.add(character, ink);
        });
    }

    /// Prints a number right-aligned in the margin of the current row, where the prompt has its
    /// own.
    pub fn print_number_in_margin(&mut self, number: u64) {
        let row = self.row;
        let mut column = 0;
        write_each(
            format_args!("{number:>MARGIN_NUMBER_WIDTH$}"),
            |character| {
                self.set(column, row, Cell::with(character, Ink::Mark));
                column += 1;
            },
        );
    }

    /// Ends the row: the writing place moves to the text column of the next one. On the last row
    /// everything moves up by one. Called with nothing printed, it leaves an empty row.
    pub fn end_line(&mut self) {
        self.column = TEXT_COLUMN;
        self.last_word_is_whole = false;
        if self.row + 1 < self.grid.rows() {
            self.row += 1;
        } else {
            self.scroll();
        }
    }

    /// Empties the screen and puts the writing place back at the start of the first row.
    pub fn clear(&mut self) {
        for row in 0..self.grid.rows() {
            for column in 0..self.grid.text_end() {
                self.set(column, row, Cell::EMPTY);
            }
        }
        self.row = 0;
        self.column = TEXT_COLUMN;
        self.last_word_is_whole = false;
    }

    /// How many rows the screen has.
    pub fn row_count(&self) -> u32 {
        self.grid.rows()
    }

    /// How many letters a row of text can take.
    pub fn text_width(&self) -> u32 {
        self.grid.text_end().saturating_sub(TEXT_COLUMN)
    }

    /// Begins to write a row at a fixed place, counted from 0 at the top. Whatever stood there and
    /// is not written again is gone once the row is dropped. A row below the last is written
    /// nowhere. With `is_marked`, a `>` stands in its margin.
    pub fn row(&mut self, row: u32, is_marked: bool) -> FixedRow<'_> {
        let mut fixed = FixedRow {
            screen: self,
            row,
            column: 0,
        };
        fixed.empty_up_to(PROMPT_SIGN_COLUMN);
        if is_marked {
            fixed.add('>', Ink::Mark);
        }
        fixed.empty_up_to(TEXT_COLUMN);
        fixed
    }

    /// Whether nothing stands above the writing place, as at startup and after
    /// [`TextScreen::clear`].
    pub fn is_empty(&self) -> bool {
        self.row == 0 && self.column == TEXT_COLUMN
    }

    /// Shows a prompt with its number on the current row, and the cursor after it.
    pub fn start_typed_line(&mut self, number: u64) {
        self.print_number_in_margin(number);
        self.set(PROMPT_SIGN_COLUMN, self.row, Cell::with('>', Ink::Mark));
        self.typed_line_row = self.row;
        self.show_typed_line("", Cursor::Full);
    }

    /// Shows the whole line typed so far, with the cursor after it, in place of what the prompt
    /// showed before. The line may take several rows.
    pub fn show_typed_line(&mut self, line: &str, cursor: Cursor) {
        let last_row_before = self.row;
        self.row = self.typed_line_row;
        self.column = TEXT_COLUMN;
        self.print_as_typed(Ink::Typed, line);
        if self.column == self.grid.text_end() {
            self.end_line();
        }
        self.set(self.column, self.row, Cell(Content::Cursor(cursor)));

        // What the line had before and has no longer, such as the rest of a longer one.
        for column in self.column + 1..self.grid.text_end() {
            self.set(column, self.row, Cell::EMPTY);
        }
        for row in self.row + 1..=last_row_before {
            for column in TEXT_COLUMN..self.grid.text_end() {
                self.set(column, row, Cell::EMPTY);
            }
        }
    }

    /// Takes the cursor away and leaves the typed line as it is. The writing place moves to the
    /// row right under the line.
    pub fn end_typed_line(&mut self) {
        self.set(self.column, self.row, Cell::EMPTY);
        // After a line that fills its row, the cursor already stood on a row of its own.
        let already_under_the_line = self.column == TEXT_COLUMN && self.row > self.typed_line_row;
        if !already_under_the_line {
            self.end_line();
        }
    }

    /// Puts one character of a sentence at the writing place. When the row is full, the word it
    /// belongs to moves to the next row as a whole, unless the word fills the row by itself. Spaces
    /// between two rows are left out.
    fn add_to_sentence(&mut self, character: char, ink: Ink) {
        if self.column == self.grid.text_end() {
            if character == ' ' {
                self.last_word_is_whole = true;
                return;
            }
            if self.last_word_is_whole {
                self.end_line();
            } else {
                self.move_last_word_to_next_row();
            }
        }
        self.add(character, ink);
    }

    /// Ends a full row, and takes the word at its end along to the next one.
    fn move_last_word_to_next_row(&mut self) {
        let end = self.grid.text_end();
        let last_space = (TEXT_COLUMN..end)
            .rev()
            .find(|&column| self.cell(column, self.row) == Cell::EMPTY);
        self.end_line();
        let Some(last_space) = last_space else {
            return;
        };
        // Ending the line either moved down a row or moved the row up; both ways the word now
        // stands on the row above.
        for column in last_space + 1..end {
            let cell = self.cell(column, self.row - 1);
            self.set(column, self.row - 1, Cell::EMPTY);
            self.set(self.column, self.row, cell);
            self.column += 1;
        }
    }

    /// Puts one character at the writing place, which moves on by one.
    fn add(&mut self, character: char, ink: Ink) {
        self.set(self.column, self.row, Cell::with(character, ink));
        self.column += 1;
    }

    /// Moves every row up by one and empties the last.
    fn scroll(&mut self) {
        let last_row = self.grid.rows() - 1;
        for column in 0..self.grid.text_end() {
            for row in 0..last_row {
                self.set(column, row, self.cell(column, row + 1));
            }
            self.set(column, last_row, Cell::EMPTY);
        }
        self.typed_line_row = self.typed_line_row.saturating_sub(1);
    }

    /// Gives each character of some text to `put`, together with this screen.
    fn print_each(&mut self, words: impl Display, mut put: impl FnMut(&mut TextScreen, char)) {
        write_each(words, |character| put(self, character));
    }

    /// Where a cell stands in the list of cells.
    fn index(&self, column: u32, row: u32) -> usize {
        (row * self.grid.text_end() + column) as usize
    }

    /// What stands in a cell.
    fn cell(&self, column: u32, row: u32) -> Cell {
        self.cells[self.index(column, row)]
    }

    /// Changes a cell, and draws it if it is not the same already.
    fn set(&mut self, column: u32, row: u32, cell: Cell) {
        let index = self.index(column, row);
        if self.cells[index] == cell {
            return;
        }
        self.cells[index] = cell;
        match cell.0 {
            Content::Empty => self.grid.fill_cell(column, row, look::GROUND),
            Content::Letter(character, ink) => {
                self.grid
                    .draw_character(column, row, character, ink.colour());
            }
            Content::Cursor(Cursor::Full) => self.grid.fill_cell(column, row, look::TYPED),
            Content::Cursor(Cursor::Hollow) => {
                self.grid.draw_hollow_box(column, row, look::TYPED);
            }
        }
    }
}

/// A row being written at a fixed place, from left to right.
pub struct FixedRow<'a> {
    /// The screen it is on.
    screen: &'a mut TextScreen,
    /// Which row it is.
    row: u32,
    /// The column the next letter goes to.
    column: u32,
}

impl FixedRow<'_> {
    /// Goes on at a column, counted from the text column. If the text before it already reaches
    /// that far, one cell is left empty in between.
    pub fn at(&mut self, column: u32) -> &mut Self {
        self.empty_up_to((TEXT_COLUMN + column).max(self.column + 1));
        self
    }

    /// Writes some text. What does not fit in the row is left out.
    pub fn put(&mut self, ink: Ink, words: impl Display) -> &mut Self {
        write_each(words, |character| self.add(character, ink));
        self
    }

    /// Writes one character.
    fn add(&mut self, character: char, ink: Ink) {
        self.set(Cell::with(character, ink));
    }

    /// Leaves cells empty up to a column.
    fn empty_up_to(&mut self, column: u32) {
        while self.column < column.min(self.screen.grid.text_end()) {
            self.set(Cell::EMPTY);
        }
    }

    /// Fills the next cell, if the row has one left. Below the last row nothing is filled, but it is
    /// counted all the same.
    fn set(&mut self, cell: Cell) {
        if self.column < self.screen.grid.text_end() {
            if self.row < self.screen.grid.rows() {
                self.screen.set(self.column, self.row, cell);
            }
            self.column += 1;
        }
    }
}

impl Drop for FixedRow<'_> {
    /// Ends the row: the rest of it is empty.
    fn drop(&mut self) {
        self.empty_up_to(u32::MAX);
    }
}

/// Gives each character of some text to `put`, one by one, without keeping the text anywhere.
pub(crate) fn write_each(words: impl Display, put: impl FnMut(char)) {
    /// What Rust's text writing asks for: something it can give pieces of text to.
    struct EachCharacter<Put>(Put);

    impl<Put: FnMut(char)> Write for EachCharacter<Put> {
        fn write_str(&mut self, piece: &str) -> fmt::Result {
            piece.chars().for_each(&mut self.0);
            Ok(())
        }
    }

    // It never fails by itself. Text that reports a failure is simply cut there.
    let _ = write!(EachCharacter(put), "{words}");
}
