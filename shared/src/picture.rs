//! The picture memory: the part of memory the screen shows, one 32-bit number per pixel. This is
//! the only file that writes to it.

use crate::letters::Letter;
use crate::look::Colour;

/// The order in which the screen wants a pixel's colours in memory.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ColourOrder {
    /// Red in the first byte, then green, then blue.
    RedFirst,
    /// Blue in the first byte, then green, then red. The usual order on PCs.
    BlueFirst,
}

/// Where the picture memory is and how it is laid out.
///
/// It can be copied freely: a crash draws through its own copy, without asking whoever was drawing
/// before. The picture is only ever written, never read back, since reading it is very slow.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Picture {
    /// Address of the pixel in the top left corner.
    address: u64,
    /// Pixels from left to right.
    width: u32,
    /// Pixels from top to bottom.
    height: u32,
    /// Pixels in memory from the start of one row to the next; some screens leave a gap.
    pixels_per_row: u32,
    /// The order of the colours inside a pixel.
    colour_order: ColourOrder,
}

impl Picture {
    /// Describes a picture memory.
    ///
    /// # Safety
    ///
    /// `pixels_per_row * height` pixels of 4 bytes each, starting at `address`, must stay writable
    /// for as long as any copy of the result is used, and nothing else may keep a Rust reference
    /// into them. `pixels_per_row` must not be smaller than `width`.
    pub const unsafe fn new(
        address: u64,
        width: u32,
        height: u32,
        pixels_per_row: u32,
        colour_order: ColourOrder,
    ) -> Picture {
        Picture {
            address,
            width,
            height,
            pixels_per_row,
            colour_order,
        }
    }

    /// Pixels from left to right.
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Pixels from top to bottom.
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Fills a rectangle with one colour. Whatever falls outside the picture is left out.
    pub fn fill_rectangle(
        &self,
        _left: u32,
        _top: u32,
        _width: u32,
        _height: u32,
        _colour: Colour,
    ) {
        todo!("part B")
    }

    /// Draws one letter with its top left corner at the given pixel, its own colour in front and
    /// `ground` behind. Whatever falls outside the picture is left out.
    pub fn draw_letter(
        &self,
        _left: u32,
        _top: u32,
        _letter: Letter,
        _colour: Colour,
        _ground: Colour,
    ) {
        todo!("part B")
    }
}
