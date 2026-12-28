//! Helpers for the shared library's tests. The tests themselves are the files in `tests/`; Cargo
//! finds each one by itself, so a new file needs no list to be edited.
//!
//! The main helper is [`TestScreen`]: a piece of the Mac's memory that stands in for a PC's screen,
//! and reads back the letters drawn in it. It knows the letters from the font maker's own files,
//! never from minos's copy, so a damaged letter in minos cannot pass unseen.

use std::collections::HashMap;
use std::fs;

use shared::look::{self, Colour, LetterSize};
use shared::picture::{ColourOrder, Picture};
use shared::text_screen::{Cell, TextScreen};

/// What the reader gives for a cell filled with the cursor.
pub const FULL_CURSOR: char = '\u{2588}';
/// What the reader gives for a cell with the cursor's hollow box.
pub const HOLLOW_CURSOR: char = '\u{25af}';

/// A screen in the Mac's memory.
pub struct TestScreen {
    /// The first pixel.
    pixels: *mut u32,
    /// Pixels from left to right.
    width: u32,
    /// Pixels from top to bottom.
    height: u32,
    /// Pixels in memory from one row to the next.
    pixels_per_row: u32,
    /// The order of the colours in a pixel.
    colour_order: ColourOrder,
}

/// What stands on a screen, row by row from the top, without the empty cells at the end of a row.
#[derive(Debug, PartialEq, Eq)]
pub struct Reading {
    /// The characters.
    pub words: Vec<String>,
    /// For each character, a letter for its colour: `t`ext, `T`yped, `q`uiet, `m`ark, crash te`x`t,
    /// crash `s`trong, or a space for an empty cell.
    pub colours: Vec<String>,
}

/// What a gap at the end of a pixel row is filled with, to notice drawing outside the picture.
const UNTOUCHED: u32 = 0x5a5a_5a5a;

impl TestScreen {
    /// A screen as the emulator has it: no gap between pixel rows, blue first.
    pub fn new(width: u32, height: u32) -> TestScreen {
        TestScreen::with_layout(width, height, width, ColourOrder::BlueFirst)
    }

    /// A screen with a chosen layout in memory. The memory is never given back, because the picture
    /// may be used until the test ends.
    pub fn with_layout(
        width: u32,
        height: u32,
        pixels_per_row: u32,
        colour_order: ColourOrder,
    ) -> TestScreen {
        let pixels = vec![UNTOUCHED; (pixels_per_row * height) as usize];
        TestScreen {
            pixels: Vec::leak(pixels).as_mut_ptr(),
            width,
            height,
            pixels_per_row,
            colour_order,
        }
    }

    /// The picture minos draws into.
    pub fn picture(&self) -> Picture {
        // SAFETY: the pixels are never given back, and they are only reached through this address.
        unsafe {
            Picture::new(
                self.pixels.expose_provenance() as u64,
                self.width,
                self.height,
                self.pixels_per_row,
                self.colour_order,
            )
        }
    }

    /// A text screen that draws here.
    pub fn text_screen(&self) -> TextScreen {
        let picture = self.picture();
        let cells = vec![Cell::EMPTY; TextScreen::cells_needed(&picture)];
        TextScreen::new(picture, Vec::leak(cells))
    }

    /// The raw number of a pixel, also of one in the gap right of the picture.
    fn raw_pixel(&self, column: u32, row: u32) -> u32 {
        assert!(column < self.pixels_per_row && row < self.height);
        // SAFETY: the place was just checked to be inside the memory made in `with_layout`.
        unsafe {
            self.pixels
                .add((row * self.pixels_per_row + column) as usize)
                .read_volatile()
        }
    }

    /// The colour of a pixel.
    pub fn pixel(&self, column: u32, row: u32) -> Colour {
        let [first, green, third, _] = self.raw_pixel(column, row).to_le_bytes();
        let (red, blue) = match self.colour_order {
            ColourOrder::RedFirst => (first, third),
            ColourOrder::BlueFirst => (third, first),
        };
        Colour { red, green, blue }
    }

    /// Saves what the screen shows as a picture file in the PPM format: a short heading, then red,
    /// green and blue of every pixel. For messages the emulated PC cannot bring about.
    pub fn save_picture(&self, file: &str) {
        let mut contents = format!("P6 {} {} 255\n", self.width, self.height).into_bytes();
        for row in 0..self.height {
            for column in 0..self.width {
                let colour = self.pixel(column, row);
                contents.extend([colour.red, colour.green, colour.blue]);
            }
        }
        fs::write(file, contents).expect("the picture can be written");
    }

    /// Reads the whole screen, cell by cell, and stops the test at anything that should not be
    /// there: an unknown shape, a pixel outside every cell, a change outside the picture.
    pub fn read(&self) -> Reading {
        let size = letter_size(self.width, self.height);
        let shapes = makers_letters(size);
        let ground = self.pixel(self.width - 1, self.height - 1);
        let row_height = size.height + size.height / 8;
        let first_letter_row = row_height / 2 + size.height / 16;
        let (columns, rows) = (self.width / size.width, self.height / row_height - 1);

        for pixel_row in 0..self.height {
            for pixel in self.width..self.pixels_per_row {
                assert_eq!(self.raw_pixel(pixel, pixel_row), UNTOUCHED, "outside");
            }
            let in_letters = pixel_row >= first_letter_row
                && (pixel_row - first_letter_row) % row_height < size.height
                && (pixel_row - first_letter_row) / row_height < rows;
            let grid_end = if in_letters { columns * size.width } else { 0 };
            for pixel in grid_end..self.width {
                assert_eq!(self.pixel(pixel, pixel_row), ground, "between the cells");
            }
        }

        let mut reading = Reading {
            words: Vec::new(),
            colours: Vec::new(),
        };
        for row in 0..rows {
            let (mut words, mut colours) = (String::new(), String::new());
            for column in 0..columns {
                let (left, top) = (column * size.width, first_letter_row + row * row_height);
                let (character, colour) = self.read_cell(left, top, size, ground, &shapes);
                words.push(character);
                colours.push(colour);
            }
            reading.words.push(words.trim_end().to_owned());
            reading.colours.push(colours.trim_end().to_owned());
        }
        for rows in [&mut reading.words, &mut reading.colours] {
            while rows.last().is_some_and(String::is_empty) {
                rows.pop();
            }
        }
        reading
    }

    /// Reads one cell: its character and the letter for its colour.
    fn read_cell(
        &self,
        left: u32,
        top: u32,
        size: LetterSize,
        ground: Colour,
        shapes: &HashMap<Vec<u32>, char>,
    ) -> (char, char) {
        let mut front = None;
        let mut shape = Vec::new();
        for row in top..top + size.height {
            let mut bits = 0;
            for column in 0..size.width {
                let colour = self.pixel(left + column, row);
                if colour != ground {
                    assert_eq!(
                        *front.get_or_insert(colour),
                        colour,
                        "two colours in a cell"
                    );
                    bits |= 1 << (31 - column);
                }
            }
            shape.push(bits);
        }
        let character = *shapes
            .get(&shape)
            .unwrap_or_else(|| panic!("no letter looks like {shape:08x?}, at {left}, {top}"));
        (character, front.map_or(' ', colour_letter))
    }
}

/// The letter that stands for a colour in [`Reading::colours`].
fn colour_letter(colour: Colour) -> char {
    match colour {
        look::TEXT => 't',
        look::TYPED => 'T',
        look::QUIET => 'q',
        look::MARK => 'm',
        look::CRASH_TEXT => 'x',
        look::CRASH_STRONG => 's',
        other => panic!("{other:?} is no colour of minos's letters"),
    }
}

/// The letter size the design language asks for on a screen of this size.
fn letter_size(width: u32, height: u32) -> LetterSize {
    [(32, 64), (16, 32), (12, 24), (8, 16)]
        .into_iter()
        .map(|(width, height)| LetterSize { width, height })
        .find(|size| width / size.width >= 96 && height / (size.height + size.height / 8) > 25)
        .unwrap_or(LetterSize {
            width: 8,
            height: 16,
        })
}

/// Every shape a cell may have at this size, from the font maker's own file: the 95 letters, and
/// the two cursors as the design language describes them.
fn makers_letters(size: LetterSize) -> HashMap<Vec<u32>, char> {
    let LetterSize { width, height } = size;
    let path = format!(
        "{}/../font/spleen-{width}x{height}.bdf",
        env!("CARGO_MANIFEST_DIR")
    );
    let file = fs::read_to_string(&path).unwrap_or_else(|error| panic!("{path}: {error}"));

    let mut shapes = HashMap::new();
    for entry in file.split("STARTCHAR").skip(1) {
        let (heading, bitmap) = entry.split_once("BITMAP").expect("a letter has a bitmap");
        let code = heading
            .lines()
            .find_map(|line| line.strip_prefix("ENCODING "))
            .and_then(|code| code.trim().parse::<u32>().ok())
            .expect("a letter has a code");
        if !(32..=126).contains(&code) {
            continue;
        }
        let shape = bitmap
            .lines()
            .map(str::trim)
            .skip(1)
            .take_while(|line| *line != "ENDCHAR")
            .map(|row| {
                let bits = u32::from_str_radix(row, 16).expect("a row is a hexadecimal number");
                bits << (32 - 4 * row.len())
            })
            .collect();
        shapes.insert(shape, char::from_u32(code).expect("a plain character"));
    }
    assert_eq!(shapes.len(), 95, "every letter has a shape of its own");

    let full_row = u32::MAX << (32 - width);
    let line = width / 4;
    let sides_only = full_row & !((u32::MAX << (32 - width + 2 * line)) >> line);
    let hollow = (0..height)
        .map(|row| {
            if row < line || row >= height - line {
                full_row
            } else {
                sides_only
            }
        })
        .collect();
    shapes.insert(vec![full_row; height as usize], FULL_CURSOR);
    shapes.insert(hollow, HOLLOW_CURSOR);
    shapes
}
