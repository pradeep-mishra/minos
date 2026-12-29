//! The `shutdown` command: switches the PC off.

use super::{Command, ExtraWords, Group};
use shared::text_screen::Ink;

use crate::system::System;

/// The command's entry in the list.
pub const COMMAND: Command = Command {
    name: "shutdown",
    purpose: "Switch this PC off",
    group: Group::Power,
    extra_words: ExtraWords::Refused,
    run,
};

/// Says what is about to happen and what to do if it does not, then stops USB and asks the firmware.
fn run(system: &mut System, _words: &str) {
    for line in [
        "Switching this PC off.",
        "If nothing happens, hold the power button until it switches off.",
    ] {
        system.screen.print(Ink::Text, line);
        system.screen.end_line();
    }
    system.switch_off()
}
