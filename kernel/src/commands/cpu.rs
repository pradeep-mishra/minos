//! The `cpu` command: shows who made the processor and which one it is.

use super::{Command, ExtraWords, Group};
use shared::text_screen::Ink;

use crate::processor;
use crate::system::System;

/// The command's entry in the list.
pub const COMMAND: Command = Command {
    name: "cpu",
    purpose: "Show the processor's maker and model",
    group: Group::ThisPc,
    extra_words: ExtraWords::Refused,
    run,
};

/// Prints the maker and the model.
fn run(system: &mut System, _words: &str) {
    for (label, name) in [
        ("Maker  ", processor::maker()),
        ("Model  ", processor::model()),
    ] {
        system.screen.print(Ink::Quiet, label);
        if name.is_empty() {
            system.screen.print(Ink::Text, "not given by this PC");
        } else {
            system.screen.print(Ink::Text, name);
        }
        system.screen.end_line();
    }
}
