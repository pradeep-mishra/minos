//! The `history` command: lists the commands typed since startup.

use super::{Command, ExtraWords, Group};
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
fn run(_system: &mut System, _words: &str) {
    todo!("part B")
}
