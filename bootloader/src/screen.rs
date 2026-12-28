//! Finds the screen: the picture memory ("framebuffer") the firmware has already set up, at the
//! size it chose. UEFI describes it through its "Graphics Output Protocol" (GOP).

use shared::handover::PAGE_SIZE;
use shared::picture::{ColourOrder, Picture};
use uefi_raw::protocol::console::{GraphicsOutputProtocol, GraphicsPixelFormat};

use crate::firmware::Firmware;

/// A screen minos can draw on.
pub struct Screen {
    /// The real ("physical") address of its picture memory.
    address: u64,
    /// Pixels from left to right.
    width: u32,
    /// Pixels from top to bottom.
    height: u32,
    /// Pixels in memory from the start of one row to the next ("stride" or "pitch").
    pixels_per_row: u32,
    /// The order of the colours inside a pixel.
    colour_order: ColourOrder,
}

/// Finds the first screen whose picture memory can be written directly. Some PCs also offer screens
/// that only the firmware can draw on; those are of no use once its control has ended.
pub fn find(firmware: &Firmware) -> Option<Screen> {
    firmware
        .all_with_interface(&GraphicsOutputProtocol::GUID)
        .iter()
        .filter_map(|&thing| firmware.interface(thing, &GraphicsOutputProtocol::GUID))
        .find_map(describe)
}

/// Reads what the firmware says about a screen. Gives nothing if minos cannot draw on it.
fn describe(output: *mut GraphicsOutputProtocol) -> Option<Screen> {
    // SAFETY: the firmware gave this as a graphics interface, and keeps its description in place.
    let mode = unsafe { (*output).mode.as_ref() }?;
    // SAFETY: as above.
    let details = unsafe { mode.info.as_ref() }?;
    let colour_order = match details.pixel_format {
        GraphicsPixelFormat::PIXEL_RED_GREEN_BLUE_RESERVED_8_BIT_PER_COLOR => ColourOrder::RedFirst,
        GraphicsPixelFormat::PIXEL_BLUE_GREEN_RED_RESERVED_8_BIT_PER_COLOR => {
            ColourOrder::BlueFirst
        }
        _ => return None,
    };
    let screen = Screen {
        address: mode.frame_buffer_base,
        width: details.horizontal_resolution,
        height: details.vertical_resolution,
        pixels_per_row: details.pixels_per_scan_line,
        colour_order,
    };
    let usable = screen.address != 0
        && screen.width > 0
        && screen.height > 0
        && screen.pixels_per_row >= screen.width;
    usable.then_some(screen)
}

impl Screen {
    /// The picture as the bootloader draws on it, while the firmware's own memory layout is in use.
    pub fn picture(&self) -> Picture {
        // SAFETY: the firmware says that the picture memory is here and this large, and maps it.
        unsafe { self.picture_at(self.address) }
    }

    /// The picture, reached at another address.
    ///
    /// # Safety
    ///
    /// The whole picture memory must be reachable at `address` for as long as the result is used.
    pub unsafe fn picture_at(&self, address: u64) -> Picture {
        // SAFETY: the caller promises the address; `describe` has checked the row length.
        unsafe {
            Picture::new(
                address,
                self.width,
                self.height,
                self.pixels_per_row,
                self.colour_order,
            )
        }
    }

    /// The real address of the picture memory.
    pub fn address(&self) -> u64 {
        self.address
    }

    /// How many whole pages hold the picture, counted from the page its first pixel is in.
    pub fn page_count(&self) -> u64 {
        /// Bytes in a pixel.
        const PIXEL_SIZE: u64 = 4;

        let length = u64::from(self.pixels_per_row) * u64::from(self.height) * PIXEL_SIZE;
        (self.address % PAGE_SIZE + length).div_ceil(PAGE_SIZE)
    }
}
