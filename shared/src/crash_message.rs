//! What the screen says when minos itself fails (a "kernel panic"). The kernel finds the cause; the
//! words and the drawing are here, so that they can also be checked on the Mac.

use core::fmt::{self, Display, Formatter};

use crate::light_screen::LightScreen;
use crate::picture::Picture;
use crate::usb::Step;

/// What went wrong inside minos.
#[derive(Clone, Copy)]
pub enum CrashCause<'a> {
    /// minos's own code found that something was wrong and gave up.
    OwnCode {
        /// Rust's own words for it, or the ones minos gave.
        reason: &'a dyn Display,
        /// The source file.
        file: &'a str,
        /// The line in that file.
        line: u32,
    },
    /// The processor stopped minos from using memory it must not touch.
    BadMemory {
        /// The address it tried to use.
        address: u64,
    },
    /// The stack is full.
    OutOfStack,
    /// Any other fault the processor reports.
    ProcessorFault {
        /// The processor's number for the fault, such as 0 for a division by zero.
        number: u8,
        /// The address of the instruction that failed.
        address: u64,
    },
}

/// Takes the screen over without asking anybody, and shows that minos has crashed, why, and what to
/// do. Takes no memory and waits for nothing.
///
/// `usb_step` is what the USB test copy was trying on USB at that moment. It gets a row of its own.
pub fn show(picture: Picture, cause: CrashCause, usb_step: Option<Step>) {
    let mut screen = LightScreen::take_over(picture);
    screen.title("minos has crashed.");
    screen.blank_row();
    match cause {
        CrashCause::OwnCode { reason, file, line } => {
            screen.labelled_line(WHAT, format_args!("minos's own code failed: {reason}"));
            screen.labelled_line(WHERE, format_args!("{file}, line {line}"));
        }
        CrashCause::BadMemory { address } => {
            screen.labelled_line(
                WHAT,
                "Bad memory access: minos used memory it must not touch.",
            );
            screen.labelled_line(WHERE, format_args!("Address {address:#x}"));
        }
        CrashCause::OutOfStack => screen.labelled_line(WHAT, "minos ran out of stack."),
        CrashCause::ProcessorFault { number, address } => {
            let fault = FaultInWords(number);
            screen.labelled_line(WHAT, format_args!("The processor stopped minos: {fault}."));
            screen.labelled_line(WHERE, format_args!("Address {address:#x}"));
        }
    }
    if let Some(step) = usb_step {
        screen.labelled_line(USB, step);
    }
    screen.blank_row();
    screen.line("Switch this PC off and on again.");
    screen.line("If it does not switch off, hold the power button until it does.");
}

/// The label before what went wrong.
const WHAT: &str = "What";
/// The label before the place where it went wrong.
const WHERE: &str = "Where";
/// The label before the USB step that was being tried.
const USB: &str = "USB";

/// A processor fault, by the processor's number for it. Printed, it becomes words.
struct FaultInWords(u8);

impl Display for FaultInWords {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self.0 {
            0 => formatter.write_str("a division by zero"),
            6 => formatter.write_str("an instruction it does not know"),
            13 => formatter.write_str("a broken protection rule"),
            number => write!(formatter, "fault number {number}"),
        }
    }
}
