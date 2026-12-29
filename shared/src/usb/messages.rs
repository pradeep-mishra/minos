//! The messages about keyboards on the opening screen: why typing may not work, and what to do.

use super::Message;
use crate::text_screen::{Ink, TextScreen};

impl Message {
    /// Prints it, from the start of a row, and ends its last row.
    pub fn print(self, screen: &mut TextScreen) {
        for line in self.lines() {
            screen.print(Ink::Text, line);
            screen.end_line();
        }
    }

    /// Its lines: what happened, then what to do.
    fn lines(self) -> &'static [&'static str] {
        /// What to do about anything that failed.
        macro_rules! failed {
            ($what:literal) => {
                &[
                    $what,
                    "Switch this PC off and on again.",
                    "If this message comes back, start the USB test copy to see why.",
                ]
            };
        }
        match self {
            Message::NoKeyboard => &[
                "minos found no keyboard it can use.",
                "Plug a USB keyboard into this PC, then switch it off and on again.",
            ],
            Message::KeyboardFailed => failed!("minos could not make a USB keyboard ready."),
            Message::DeviceFailed => {
                failed!("minos could not make a USB device ready. It may be a keyboard.")
            }
            Message::ControllerFailed => {
                failed!("minos could not start a USB controller. A keyboard may hang on it.")
            }
        }
    }
}
