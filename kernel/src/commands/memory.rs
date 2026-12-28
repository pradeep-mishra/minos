//! The `memory` command: shows how much memory the PC has, and how much is taken.

use super::{Command, ExtraWords, Group};
use shared::text_screen::Ink;

use crate::system::System;

/// The command's entry in the list.
pub const COMMAND: Command = Command {
    name: "memory",
    purpose: "Show total, used and free memory",
    group: Group::ThisPc,
    extra_words: ExtraWords::Refused,
    run,
};

/// Bytes in a megabyte.
const MEGABYTE: u64 = 1024 * 1024;

/// Prints the three numbers. Used is worked out from the other two as they are shown, so that the
/// column always adds up.
fn run(system: &mut System, _words: &str) {
    let total = system.memory.total() / MEGABYTE;
    let free = system.memory.free() / MEGABYTE;
    for (label, amount) in [("Total", total), ("Used ", total - free), ("Free ", free)] {
        system.screen.print(Ink::Quiet, label);
        system
            .screen
            .print(Ink::Text, format_args!("{amount:>6} MB"));
        system.screen.end_line();
    }
}
