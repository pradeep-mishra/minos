//! The `echo` command: prints what was typed after it.

use super::{Command, ExtraWords, Group};
use shared::text_screen::Ink;

use crate::system::System;

/// The command's entry in the list.
pub const COMMAND: Command = Command {
    name: "echo",
    purpose: "Print the words typed after it",
    group: Group::Words,
    extra_words: ExtraWords::Taken,
    run,
};

/// Prints the words as they were typed, or an empty row when there are none.
fn run(system: &mut System, words: &str) {
    system.screen.print_as_typed(Ink::Text, words);
    system.screen.end_line();
}
