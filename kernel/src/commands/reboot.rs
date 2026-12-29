//! The `reboot` command: restarts the PC.

use super::{Command, ExtraWords, Group};
use shared::text_screen::Ink;

use crate::system::System;

/// The command's entry in the list.
pub const COMMAND: Command = Command {
    name: "reboot",
    purpose: "Restart this PC",
    group: Group::Power,
    extra_words: ExtraWords::Refused,
    run,
};

/// Says what is about to happen and what to do if it does not, then stops USB and asks the firmware.
fn run(system: &mut System, _words: &str) {
    for line in [
        "Restarting this PC.",
        "If nothing happens, hold the power button until it switches off.",
        "Then switch it on again.",
    ] {
        system.screen.print(Ink::Text, line);
        system.screen.end_line();
    }
    system.restart()
}
