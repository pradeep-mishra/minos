//! The light screen: shown when minos is not running, because it could not start or has crashed.
//!
//! It asks nobody and needs no memory, only the picture, so it works when all else has failed. It
//! shows one message and never scrolls.

use core::fmt::Display;

use crate::picture::Picture;

/// A screen with the light ground, being filled from top to bottom.
pub struct LightScreen {
    /// Where to draw.
    #[expect(dead_code, reason = "part B draws with it")]
    picture: Picture,
}

impl LightScreen {
    /// Takes the screen over, whoever was drawing on it, and fills it with the light ground.
    pub fn take_over(picture: Picture) -> LightScreen {
        LightScreen { picture }
    }

    /// Prints a line in the strong colour.
    pub fn title(&mut self, _words: impl Display) {
        todo!("part B")
    }

    /// Prints a line of text, wrapping between words.
    pub fn line(&mut self, _words: impl Display) {
        todo!("part B")
    }

    /// Prints a label in the strong colour and a value beside it, which wraps under itself. The
    /// value is cut after 10 rows.
    pub fn labelled_line(&mut self, _label: &str, _value: impl Display) {
        todo!("part B")
    }

    /// Leaves a row empty.
    pub fn blank_row(&mut self) {
        todo!("part B")
    }
}
