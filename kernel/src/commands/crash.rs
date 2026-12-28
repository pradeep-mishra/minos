//! The `crash` command: breaks minos on purpose, to show what a crash ("kernel panic") looks like.
//!
//! Only the crash-test copy of minos has it.

use super::{Command, ExtraWords, Group};
use shared::text_screen::Ink;

use crate::system::System;

/// The command's entry in the list.
pub const COMMAND: Command = Command {
    name: "crash",
    purpose: "Break minos on purpose",
    group: Group::CrashTest,
    extra_words: ExtraWords::Taken,
    run,
};

/// Lists the three ways to break minos.
fn run(system: &mut System, _words: &str) {
    for (choice, purpose) in [
        ("crash code", "Make minos's own code fail"),
        ("crash memory", "Use memory minos must not touch"),
        ("crash stack", "Run out of stack"),
    ] {
        system
            .screen
            .print(Ink::Typed, format_args!("{choice:<14}"));
        system.screen.print(Ink::Text, purpose);
        system.screen.end_line();
    }
}
