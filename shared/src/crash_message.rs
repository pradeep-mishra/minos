//! What the screen says when minos itself fails. The kernel finds the cause; the words and the
//! drawing are here, so that they can also be checked on the Mac.

use core::fmt::Display;

use crate::picture::Picture;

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
pub fn show(_picture: Picture, _cause: CrashCause) {
    todo!("part B")
}
