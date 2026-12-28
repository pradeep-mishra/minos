//! The `uptime` command: shows how long minos has been running.

use super::{Command, ExtraWords, Group};
use shared::text_screen::Ink;

use crate::system::System;

/// The command's entry in the list.
pub const COMMAND: Command = Command {
    name: "uptime",
    purpose: "Show how long minos has been running",
    group: Group::ThisPc,
    extra_words: ExtraWords::Refused,
    run,
};

/// Prints the time since startup, in words.
fn run(system: &mut System, _words: &str) {
    system
        .screen
        .print(Ink::Text, system.clock.time_since_start());
    system.screen.end_line();
}
