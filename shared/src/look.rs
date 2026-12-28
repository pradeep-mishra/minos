//! How minos looks: every colour, size and fixed place on the screen. No other file holds a raw
//! colour or size.

/// A colour, as the strength of its red, green and blue light from 0 to 255.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colour {
    /// Strength of the red light.
    pub red: u8,
    /// Strength of the green light.
    pub green: u8,
    /// Strength of the blue light.
    pub blue: u8,
}

impl Colour {
    /// Makes a colour from the usual web notation, such as `0x3a1311`.
    const fn from_hex(hex: u32) -> Colour {
        let [_, red, green, blue] = hex.to_be_bytes();
        Colour { red, green, blue }
    }
}

/// The dark red behind everything while minos runs.
pub const GROUND: Colour = Colour::from_hex(0x3a1311);
/// Answers.
pub const TEXT: Colour = Colour::from_hex(0xe6d9c8);
/// Typed lines, the cursor, command names inside messages, and the name minos.
pub const TYPED: Colour = Colour::from_hex(0xffffff);
/// Numbers and `>` in the margin.
pub const MARK: Colour = Colour::from_hex(0xe8ad4f);
/// Labels, column heads and counts.
pub const QUIET: Colour = Colour::from_hex(0xc9a99a);
/// The light ground when minos has crashed or cannot start.
pub const CRASH_GROUND: Colour = Colour::from_hex(0xe6e3da);
/// Text on the light ground.
pub const CRASH_TEXT: Colour = Colour::from_hex(0x2a1210);
/// The title and the labels on the light ground.
pub const CRASH_STRONG: Colour = Colour::from_hex(0x8c1c13);

/// The size of one letter, in pixels. The font is drawn at its own four sizes, never stretched.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LetterSize {
    /// Pixels from left to right.
    pub width: u32,
    /// Pixels from top to bottom.
    pub height: u32,
}

impl LetterSize {
    /// Height of a row of text: the letter and one eighth of its height as air.
    pub const fn row_height(self) -> u32 {
        self.height + self.height / 8
    }

    /// Air between the top of a row and the letters in it.
    pub const fn air_above(self) -> u32 {
        self.height / 16
    }

    /// Where the first row starts: half a row below the top of the screen.
    pub const fn first_row_top(self) -> u32 {
        self.row_height() / 2
    }

    /// How thick the line of the hollow cursor is.
    pub const fn box_line(self) -> u32 {
        self.width / 4
    }
}

/// The font's sizes, largest first: the largest that leaves enough columns and rows is used.
pub const LETTER_SIZES: [LetterSize; 4] = [
    LetterSize {
        width: 32,
        height: 64,
    },
    LetterSize {
        width: 16,
        height: 32,
    },
    LetterSize {
        width: 12,
        height: 24,
    },
    LetterSize {
        width: 8,
        height: 16,
    },
];

/// Columns a letter size must leave to be chosen. If none does, the smallest size is used.
pub const COLUMNS_WANTED: u32 = 96;
/// Rows a letter size must leave to be chosen.
pub const ROWS_WANTED: u32 = 25;
/// The column, counted from 0, where typed lines and answers start. Left of it is the margin.
pub const TEXT_COLUMN: u32 = 8;
/// No line of text is wider than this many letters, on any screen.
pub const WIDEST_TEXT: u32 = 80;
/// Letters a number in the margin takes, right-aligned from the screen's left edge.
pub const MARGIN_NUMBER_WIDTH: usize = 5;
/// The column of the prompt's `>`.
pub const PROMPT_SIGN_COLUMN: u32 = 6;
/// Letters a label on the light ground takes, the space after it included.
pub const LABEL_WIDTH: u32 = 7;
/// Rows a text on the light ground may take before it is cut, so that what to do always shows.
pub const LONGEST_VALUE_ROWS: u32 = 10;
