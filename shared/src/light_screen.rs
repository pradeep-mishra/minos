//! The light screen: shown when minos is not running, because it could not start or has crashed.
//!
//! It asks nobody and needs no memory, only the picture, so it works when all else has failed. It
//! shows one message and never scrolls.

use core::fmt::Display;

use crate::grid::Grid;
use crate::look::{
    CRASH_GROUND, CRASH_STRONG, CRASH_TEXT, Colour, LABEL_WIDTH, LONGEST_VALUE_ROWS, TEXT_COLUMN,
    WIDEST_TEXT,
};
use crate::picture::Picture;
use crate::text_screen::write_each;

/// What stands at the end of a text that was cut.
const CUT_MARK: [char; 3] = ['.'; 3];

/// A screen with the light ground, being filled from top to bottom.
pub struct LightScreen {
    /// Where each cell stands on the picture.
    grid: Grid,
    /// The row the next line goes to.
    row: u32,
}

impl LightScreen {
    /// Takes the screen over, whoever was drawing on it, and fills it with the light ground.
    pub fn take_over(picture: Picture) -> LightScreen {
        let grid = Grid::new(picture, CRASH_GROUND);
        grid.fill_with_ground();
        LightScreen { grid, row: 0 }
    }

    /// Prints a line in the strong colour.
    pub fn title(&mut self, words: impl Display) {
        self.paragraph(TEXT_COLUMN, CRASH_STRONG, words);
    }

    /// Prints a line of text, wrapping between words.
    pub fn line(&mut self, words: impl Display) {
        self.paragraph(TEXT_COLUMN, CRASH_TEXT, words);
    }

    /// Prints a label in the strong colour and a value beside it, which wraps under itself. The
    /// value is cut after 10 rows.
    pub fn labelled_line(&mut self, label: &str, value: impl Display) {
        self.draw(TEXT_COLUMN, CRASH_STRONG, label.chars());
        self.paragraph(TEXT_COLUMN + LABEL_WIDTH, CRASH_TEXT, value);
    }

    /// Leaves a row empty.
    pub fn blank_row(&mut self) {
        self.row += 1;
    }

    /// Prints text from the given column on, wrapping between words, and moves to the row under it.
    fn paragraph(&mut self, left: u32, colour: Colour, words: impl Display) {
        let mut paragraph = Paragraph {
            left,
            colour,
            width: self.grid.text_end().saturating_sub(left) as usize,
            letters: [' '; WIDEST_TEXT as usize],
            length: 0,
            last_word_is_whole: false,
            rows_left: LONGEST_VALUE_ROWS,
        };
        write_each(words, |character| paragraph.add(self, character));
        paragraph.end_row(self, paragraph.length);
    }

    /// Draws characters side by side on the current row.
    fn draw(&self, left: u32, colour: Colour, characters: impl Iterator<Item = char>) {
        for (column, character) in (left..).zip(characters) {
            self.grid
                .draw_character(column, self.row, character, colour);
        }
    }
}

/// Text on its way to the screen. A row is kept here until it is certain where it ends.
struct Paragraph {
    /// The column its rows start at.
    left: u32,
    /// The colour of its letters.
    colour: Colour,
    /// How many letters fit on a row.
    width: usize,
    /// The letters of the current row.
    letters: [char; WIDEST_TEXT as usize],
    /// How many letters the current row has so far.
    length: usize,
    /// Whether the word at the end of a full row is known to be whole, since a space came after it.
    last_word_is_whole: bool,
    /// How many rows may still be used, the current one included. At 0 the rest is left out.
    rows_left: u32,
}

impl Paragraph {
    /// Adds a character. When the row is full, it is drawn up to its last whole word, and the word
    /// that did not fit starts the next row.
    fn add(&mut self, screen: &mut LightScreen, character: char) {
        // Rust's own words for a failure may hold line breaks.
        let character = if character.is_whitespace() {
            ' '
        } else {
            character
        };
        if self.length == self.width {
            if character == ' ' {
                self.last_word_is_whole = true;
                return;
            }
            if self.rows_left <= 1 {
                self.cut(screen);
                return;
            }
            let word_start = match self.last_space_before(self.width) {
                Some(space) if !self.last_word_is_whole => space + 1,
                _ => self.width,
            };
            self.end_row(screen, word_start);
            self.letters.copy_within(word_start..self.width, 0);
            self.length = self.width - word_start;
            self.last_word_is_whole = false;
        }
        self.letters[self.length] = character;
        self.length += 1;
    }

    /// Ends the paragraph here: the row is drawn up to the last whole word that leaves room for the
    /// mark that something was left out. Whatever is added after this is ignored.
    fn cut(&mut self, screen: &mut LightScreen) {
        let room = self.width - CUT_MARK.len();
        let mut end = self.last_space_before(room + 1).unwrap_or(room);
        // Several spaces may stand side by side; the mark goes right behind the word.
        while end > 0 && self.letters[end - 1] == ' ' {
            end -= 1;
        }
        self.letters[end..end + CUT_MARK.len()].copy_from_slice(&CUT_MARK);
        self.end_row(screen, end + CUT_MARK.len());
        self.rows_left = 0;
    }

    /// Draws the first letters of the row, if a row is left for them, and moves to the next one.
    fn end_row(&mut self, screen: &mut LightScreen, length: usize) {
        if self.rows_left == 0 {
            return;
        }
        let letters = self.letters[..length].iter().copied();
        screen.draw(self.left, self.colour, letters);
        screen.row += 1;
        self.rows_left -= 1;
    }

    /// The last space among the row's first `end` letters.
    fn last_space_before(&self, end: usize) -> Option<usize> {
        self.letters[..end]
            .iter()
            .rposition(|&letter| letter == ' ')
    }
}
