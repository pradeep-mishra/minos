//! The commands typed since startup, each with its number, and the way back to them with the
//! arrows. Keeps the latest 100.

/// The history of typed commands.
#[derive(Debug)]
pub struct History {}

impl History {
    /// An empty history; the first command added gets number 1.
    pub const fn new() -> History {
        History {}
    }
}

impl Default for History {
    fn default() -> History {
        History::new()
    }
}
