//! The one screen of the USB test copy.

use super::Step;
use super::findings::Findings;
use crate::text_screen::TextScreen;

/// What the screen shows.
#[derive(Debug)]
pub(super) struct Drawn;

impl Drawn {
    /// Nothing yet.
    pub(super) const NOTHING: Drawn = Drawn;

    /// Draws what has changed.
    pub(super) fn draw(&mut self, _: &mut TextScreen, _: &mut Findings, _: Option<Step>) {}
}
