//! The `crash` command: breaks minos on purpose, to show what a crash looks like.
//!
//! Only the crash-test copy of minos has it.

use super::{Command, ExtraWords, Group};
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
fn run(_system: &mut System, _words: &str) {
    todo!("part B")
}
