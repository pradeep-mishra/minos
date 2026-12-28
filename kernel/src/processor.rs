//! The processor's own description of itself. A processor answers numbered questions about itself
//! through one instruction, `cpuid`, always with four numbers of 4 bytes. Names come as the
//! characters inside those bytes. The manuals call a question a "leaf".

use core::arch::x86_64::__cpuid;
use core::fmt::{self, Display, Formatter};

/// The most characters a name can have.
const LONGEST_NAME: usize = 48;

/// A name the processor gives, in plain characters. Empty when it gives none.
pub struct Name {
    /// The characters, filled up with zeros.
    characters: [u8; LONGEST_NAME],
}

impl Name {
    /// Makes a name from the bytes the processor gives.
    fn from_bytes(bytes: &[u8]) -> Name {
        let mut characters = [0; LONGEST_NAME];
        characters[..bytes.len()].copy_from_slice(bytes);
        Name { characters }
    }

    /// The name without the zeros after it, and without the spaces some makers put around it.
    fn text(&self) -> &[u8] {
        let end = self.characters.iter().position(|&character| character == 0);
        self.characters[..end.unwrap_or(LONGEST_NAME)].trim_ascii()
    }

    /// Whether the processor gives no name.
    pub fn is_empty(&self) -> bool {
        self.text().is_empty()
    }
}

impl Display for Name {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        for &character in self.text() {
            write!(formatter, "{}", char::from(character))?;
        }
        Ok(())
    }
}

/// The processor's maker ("vendor string"): `Intel`, `AMD`, or as the processor spells it.
pub fn maker() -> Name {
    let answer = __cpuid(0);
    // The processor gives the three parts of the name in this odd order.
    let parts = [answer.ebx, answer.edx, answer.ecx].map(u32::to_le_bytes);
    match parts.as_flattened() {
        b"GenuineIntel" => Name::from_bytes(b"Intel"),
        b"AuthenticAMD" => Name::from_bytes(b"AMD"),
        other => Name::from_bytes(other),
    }
}

/// The processor's model name ("brand string").
pub fn model() -> Name {
    /// The first of the later questions; it answers with the number of the last one.
    const LAST_QUESTION: u32 = 0x8000_0000;
    /// The three questions that each give 16 characters of the name.
    const NAME_QUESTIONS: [u32; 3] = [0x8000_0002, 0x8000_0003, 0x8000_0004];

    if __cpuid(LAST_QUESTION).eax < NAME_QUESTIONS[2] {
        return Name::from_bytes(b"");
    }
    let parts = NAME_QUESTIONS.map(|question| {
        let answer = __cpuid(question);
        [answer.eax, answer.ebx, answer.ecx, answer.edx].map(u32::to_le_bytes)
    });
    Name::from_bytes(parts.as_flattened().as_flattened())
}
