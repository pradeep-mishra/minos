//! The `clear` command: empties the screen, so that only a prompt is left.

use super::{Command, ExtraWords, Group};
use crate::system::System;

/// The command's entry in the list.
pub const COMMAND: Command = Command {
    name: "clear",
    purpose: "Clear the screen",
    group: Group::Words,
    extra_words: ExtraWords::Refused,
    run,
};

/// Empties the screen.
fn run(_system: &mut System, _words: &str) {
    todo!("part B")
}
