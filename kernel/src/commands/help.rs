//! The `help` command: lists every command and what it is for.

use super::{Command, ExtraWords, Group};
use crate::system::System;

/// The command's entry in the list.
pub const COMMAND: Command = Command {
    name: "help",
    purpose: "List every command",
    group: Group::Words,
    extra_words: ExtraWords::Refused,
    run,
};

/// Prints the list, group by group.
fn run(_system: &mut System, _words: &str) {
    todo!("part B")
}
