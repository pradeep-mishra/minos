//! Draws one of the bootloader's messages into a picture file on the Mac. It is for the messages
//! the emulated PC cannot bring about:
//!
//! ```text
//! cargo run -p shared-library-tests --bin draw-message too-little-memory picture.ppm
//! ```

use std::env;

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
    let screen = TestScreen::new(1280, 800);
    problem.show(screen.picture());
    screen.save_picture(file);
}
