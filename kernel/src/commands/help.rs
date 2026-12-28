//! The `help` command: lists every command and what it is for.

use super::{Command, ExtraWords, Group};
use shared::text_screen::Ink;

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
fn run(system: &mut System, _words: &str) {
    let screen = &mut system.screen;
    for group in super::LIST.chunk_by(|one, next| one.group == next.group) {
        for command in group {
            screen.print(Ink::Typed, format_args!("{:<10}", command.name));
            screen.print(Ink::Text, command.purpose);
            screen.end_line();
        }
        screen.end_line();
    }
    screen.print(
        Ink::Text,
        "The up and down arrows bring back earlier commands.",
    );
    screen.end_line();
}
