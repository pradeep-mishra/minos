//! The commands typed since startup, each with its number. Keeps the latest 100, and brings them
//! back one by one for the up and down arrows.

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
        (self.oldest_number()..self.next_number())
            .map(|number| (number, self.lines[place(number)].as_str()))
    }

    /// The number of the oldest line kept. With no line at all, the number the first will get.
    fn oldest_number(&self) -> u64 {
        self.next_number().saturating_sub(MOST_LINES as u64).max(1)
    }
}

/// A walk through the history, one line at a time, as the up and down arrows make it. Each prompt
/// begins a new one, just after the newest line.
#[derive(Debug)]
pub struct HistoryWalk<'a> {
    /// The lines walked through.
    history: &'a History,
    /// The number of the line brought back last. Just after the newest, where no line has been
    /// brought back, it is the number the line being typed will get.
    number: u64,
}

impl<'a> HistoryWalk<'a> {
    /// A walk that has not brought anything back yet.
    pub fn new(history: &'a History) -> HistoryWalk<'a> {
        HistoryWalk {
            history,
            number: history.next_number(),
        }
    }

    /// Goes one line back in time and gives that line. At the oldest it stays and gives nothing.
    pub fn older(&mut self) -> Option<TypedLine> {
        if self.number == self.history.oldest_number() {
            return None;
        }
        self.number -= 1;
        Some(self.history.lines[place(self.number)])
    }

    /// Goes one line forward and gives that line; after the newest comes an empty one. When no line
    /// has been brought back, it stays and gives nothing.
    pub fn newer(&mut self) -> Option<TypedLine> {
        let after_the_newest = self.history.next_number();
        if self.number == after_the_newest {
            return None;
        }
        self.number += 1;
        if self.number == after_the_newest {
            Some(TypedLine::new())
        } else {
            Some(self.history.lines[place(self.number)])
        }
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
