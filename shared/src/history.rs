//! The commands typed since startup, each with its number. Keeps the latest 100.

use crate::line_editing::TypedLine;

/// How many lines are kept.
const MOST_LINES: usize = 100;

/// The history of typed commands.
#[derive(Debug)]
pub struct History {
    /// The lines kept. Line number 1 goes to the first place, number 101 there again, and so on, so
    /// that a new line always takes the place of the oldest (a "ring buffer").
    lines: [TypedLine; MOST_LINES],
    /// How many lines were ever added, which is also the number of the latest.
    latest_number: u64,
}

impl History {
    /// An empty history; the first command added gets number 1.
    pub const fn new() -> History {
        History {
            lines: [TypedLine::new(); MOST_LINES],
            latest_number: 0,
        }
    }

    /// The number the next line will get.
    pub fn next_number(&self) -> u64 {
        self.latest_number + 1
    }

    /// Adds a line. If 100 are kept already, the oldest is forgotten; the others keep their
    /// numbers.
    pub fn add(&mut self, line: &TypedLine) {
        self.latest_number += 1;
        self.lines[place(self.latest_number)] = *line;
    }

    /// The lines kept, each with its number, oldest first.
    pub fn lines(&self) -> impl Iterator<Item = (u64, &str)> {
        let oldest_number = self.next_number().saturating_sub(MOST_LINES as u64).max(1);
        (oldest_number..self.next_number())
            .map(|number| (number, self.lines[place(number)].as_str()))
    }
}

/// Where the line with this number is kept.
fn place(number: u64) -> usize {
    ((number - 1) % MOST_LINES as u64) as usize
}

impl Default for History {
    fn default() -> History {
        History::new()
    }
}
