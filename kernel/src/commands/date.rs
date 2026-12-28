//! The `date` command: shows what the PC's clock says.

use super::{Command, ExtraWords, Group};
use shared::text_screen::Ink;

use crate::system::System;

/// The command's entry in the list.
pub const COMMAND: Command = Command {
    name: "date",
    purpose: "Show the date and time",
    group: Group::ThisPc,
    extra_words: ExtraWords::Refused,
    run,
};

/// Prints the date and time.
fn run(system: &mut System, _words: &str) {
    system.screen.print(Ink::Text, system.clock.now());
    system.screen.end_line();
}
