//! A key that is held down types again and again.
//!
//! A PS/2 keyboard does that by itself. A USB keyboard sends nothing new while a key stays down, so
//! minos has to count the time (HID 1.11, appendix F.4). The last key pressed repeats, as on a PS/2
//! keyboard, whichever keyboard it is on.

use super::{KeySource, Moment};
use crate::key_meeting::KeyCodes;

/// How long a key must be held before it types again.
const BEFORE_FIRST: Moment = 500;
/// How long from then on until it types once more.
const BETWEEN: Moment = 40;
/// minos looks many times within this time. After a longer pause, on a busy PC or while a command
/// ran, it cannot know whether the key was let go meanwhile, so the wait starts again.
const LONGEST_PAUSE: Moment = 100;

/// The key that repeats, if any.
#[derive(Debug)]
pub(super) struct Repeating {
    /// The keyboard it is on, its codes, and when it types next.
    key: Option<(KeySource, KeyCodes, Moment)>,
    /// When minos looked last.
    last_look: Moment,
}

impl Repeating {
    /// No key is held.
    pub(super) const fn new() -> Repeating {
        Repeating {
            key: None,
            last_look: 0,
        }
    }

    /// minos looks at the keyboards now.
    pub(super) fn look(&mut self, now: Moment) {
        if let Some((_, _, next)) = &mut self.key
            && now.saturating_sub(self.last_look) > LONGEST_PAUSE
        {
            *next = now + BEFORE_FIRST;
        }
        self.last_look = now;
    }

    /// A key went down. It takes the place of the one that repeated. Shift and its kind have nothing
    /// to repeat.
    pub(super) fn key_down(
        &mut self,
        from: KeySource,
        codes: KeyCodes,
        is_modifier: bool,
        now: Moment,
    ) {
        self.key = (!is_modifier).then_some((from, codes, now + BEFORE_FIRST));
    }

    /// A key came up.
    pub(super) fn key_up(&mut self, from: KeySource, codes: KeyCodes) {
        self.key = self
            .key
            .filter(|(its_keyboard, its_codes, _)| (*its_keyboard, *its_codes) != (from, codes));
    }

    /// It is not known any more what is held on a keyboard.
    pub(super) fn keyboard_stopped(&mut self, from: KeySource) {
        self.key = self.key.filter(|(its_keyboard, ..)| *its_keyboard != from);
    }

    /// The codes of the held key, if it is time for it to type again. Counted from now, not from
    /// when it was due: a late look must not be made up for by typing twice.
    pub(super) fn next(&mut self, now: Moment) -> Option<(KeySource, KeyCodes)> {
        let (from, codes, next) = self.key.as_mut()?;
        if now < *next {
            return None;
        }
        *next = now + BETWEEN;
        Some((*from, *codes))
    }
}
