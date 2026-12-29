//! Draws one of the crash messages into a picture file on the Mac. It is for the messages that no
//! choice of the `crash` command brings about:
//!
//! ```text
//! cargo run -p shared-library-tests --bin draw-crash another-fault picture.ppm
//! ```

use std::env;

use shared::crash_message::{self, CrashCause};
use shared_library_tests::TestScreen;

fn main() {
    let words: Vec<String> = env::args().skip(1).collect();
    let [message, file] = words.as_slice() else {
        panic!("give the name of a message and of the file to write");
    };
    let long_reason = "the list of memory areas has a hole where none may be, ".repeat(18);
    let cause = match message.as_str() {
        "another-fault" => CrashCause::ProcessorFault {
            number: 6,
            address: 0xffff_ffff_8001_4c2e,
        },
        "a-very-long-reason" => CrashCause::OwnCode {
            reason: &long_reason,
            file: "kernel/src/memory/areas_reported_by_the_firmware.rs",
            line: 1207,
        },
        other => panic!("{other} is no message this program draws"),
    };
    let screen = TestScreen::new(1280, 800);
    crash_message::show(screen.picture(), cause, None);
    screen.save_picture(file);
}
