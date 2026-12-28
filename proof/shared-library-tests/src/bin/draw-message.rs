//! Draws one of the bootloader's messages into a picture file on the Mac. It is for the messages
//! the emulated PC cannot bring about:
//!
//! ```text
//! cargo run -p shared-library-tests --bin draw-message too-little-memory picture.ppm
//! ```

use std::{env, fs};

use shared::cannot_start::CannotStart;
use shared_library_tests::TestScreen;

fn main() {
    let words: Vec<String> = env::args().skip(1).collect();
    let [message, file] = words.as_slice() else {
        panic!("give the name of a message and of the file to write");
    };
    let problem = match message.as_str() {
        "too-little-memory" => CannotStart::TooLittleMemory,
        "firmware-refuses" => CannotStart::FirmwareRefused,
        other => panic!("{other} is no message this program draws"),
    };
    let (width, height) = (1280, 800);
    let screen = TestScreen::new(width, height);
    problem.show(screen.picture());

    // The PPM format: a short heading, then red, green and blue of every pixel.
    let mut contents = format!("P6 {width} {height} 255\n").into_bytes();
    for row in 0..height {
        for column in 0..width {
            let colour = screen.pixel(column, row);
            contents.extend([colour.red, colour.green, colour.blue]);
        }
    }
    fs::write(file, contents).expect("the picture can be written");
}
