//! The processor's own description of itself.

use core::fmt::{self, Display, Formatter};

/// A name the processor gives, in plain characters. Empty when it gives none.
pub struct Name {
    /// The characters, filled up with zeros. A model name has at most 48.
    characters: [u8; 48],
}

impl Name {
    /// Whether the processor gives no name.
    pub fn is_empty(&self) -> bool {
        self.characters[0] == 0
    }
}

impl Display for Name {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        for &character in self
            .characters
            .iter()
            .take_while(|&&character| character != 0)
        {
            write!(formatter, "{}", char::from(character))?;
        }
        Ok(())
    }
}

/// The processor's maker: `Intel`, `AMD`, or as the processor spells it.
pub fn maker() -> Name {
    todo!("part A")
}

/// The processor's model name, without the spaces some makers put around it.
pub fn model() -> Name {
    todo!("part A")
}
