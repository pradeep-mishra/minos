//! The picture memory ("framebuffer"): the part of memory the screen shows, one 32-bit number per
//! pixel. This is the only file that writes to it.

use crate::letters::Letter;
use crate::look::Colour;

/// The order in which the screen wants a pixel's colours in memory ("pixel format").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ColourOrder {
    /// Red in the first byte, then green, then blue: "RGB".
    RedFirst,
    /// Blue in the first byte, then green, then red: "BGR". The usual order on PCs.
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
    /// Pixels in memory from the start of one row to the next ("stride" or "pitch"); some screens
    /// leave a gap.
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
    pub fn fill_rectangle(&self, left: u32, top: u32, width: u32, height: u32, colour: Colour) {
        let pixel = self.pixel(colour);
        let right = left.saturating_add(width).min(self.width);
        let bottom = top.saturating_add(height).min(self.height);
        for row in top..bottom {
            for column in left..right {
                self.set(column, row, pixel);
            }
        }
    }

    /// Draws one letter with its top left corner at the given pixel, its own colour in front and
    /// `ground` behind. Whatever falls outside the picture is left out.
    pub fn draw_letter(&self, left: u32, top: u32, letter: Letter, colour: Colour, ground: Colour) {
        let (front, behind) = (self.pixel(colour), self.pixel(ground));
        let right = left.saturating_add(letter.size.width).min(self.width);
        for (row, &shape) in (top..self.height).zip(letter.rows) {
            let mut bits = shape;
            for column in left..right {
                let is_drawn = bits & (1 << 31) != 0;
                self.set(column, row, if is_drawn { front } else { behind });
                bits <<= 1;
            }
        }
    }

    /// A colour as the number this screen wants for one pixel.
    fn pixel(&self, Colour { red, green, blue }: Colour) -> u32 {
        // The first byte is the lowest part of the number: PCs keep numbers lowest byte first
        // ("little-endian").
        u32::from_le_bytes(match self.colour_order {
            ColourOrder::RedFirst => [red, green, blue, 0],
            ColourOrder::BlueFirst => [blue, green, red, 0],
        })
    }

    /// Sets one pixel. Every drawing goes through here.
    fn set(&self, column: u32, row: u32, pixel: u32) {
        debug_assert!(column < self.width && row < self.height);
        let index = u64::from(row) * u64::from(self.pixels_per_row) + u64::from(column);
        let address = (self.address + index * size_of::<u32>() as u64) as *mut u32;
        // SAFETY: the pixel is inside the picture, as all callers stay below its width and height,
        // and whoever made the picture promised that this memory is writable and used by nobody
        // else. Volatile tells the compiler that writing matters although nobody reads it back.
        unsafe { address.write_volatile(pixel) }
    }
}
