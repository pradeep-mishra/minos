//! The `history` command: lists the commands typed since startup.

use super::{Command, ExtraWords, Group};
use shared::text_screen::Ink;

use crate::system::System;

/// The command's entry in the list.
pub const COMMAND: Command = Command {
    name: "history",
    purpose: "List the commands typed so far",
    group: Group::Words,
    extra_words: ExtraWords::Refused,
    run,
};

/// Prints each command with its number, oldest first.
fn run(system: &mut System, _words: &str) {
    for (number, line) in system.history.lines() {
        system.screen.print_number_in_margin(number);
        system.screen.print_as_typed(Ink::Text, line);
        system.screen.end_line();
    }
}
