//! The commands a person can type. Each has its own file, and one line in [`LIST`].

mod clear;
mod cpu;
#[cfg(feature = "crash-test")]
mod crash;
mod date;
mod devices;
mod echo;
mod help;
mod history;
mod memory;
mod reboot;
mod shutdown;
mod uptime;

use crate::system::System;

/// A command: its words in `help`, and what it does.
pub struct Command {
    /// What is typed to run it.
    pub name: &'static str,
    /// Its line in `help`.
    pub purpose: &'static str,
    /// Where it stands in `help`.
    pub group: Group,
    /// Whether words may follow the name. The prompt checks this before it runs the command.
    pub extra_words: ExtraWords,
    /// Does the work and prints the answer.
    ///
    /// The text is what was typed after the name, without the spaces before and after it, and is
    /// always empty when extra words are refused. The screen's writing place is at the start of a
    /// fresh row when this is called, and must be again when it returns: end the last line, and
    /// leave the empty row before the next prompt to the prompt.
    pub run: fn(&mut System, &str),
}

/// The groups `help` shows, with an empty row between them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// Words and the screen.
    Words,
    /// Questions about this PC.
    ThisPc,
    /// Restarting and switching off.
    Power,
    /// Only in the crash-test copy.
    #[cfg(feature = "crash-test")]
    CrashTest,
}

/// Whether a command takes words after its name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ExtraWords {
    /// It does something with them.
    Taken,
    /// It has no use for them, so typing any is a mistake.
    Refused,
}

/// Every command, in the order `help` shows them.
pub const LIST: &[Command] = &[
    clear::COMMAND,
    echo::COMMAND,
    help::COMMAND,
    history::COMMAND,
    cpu::COMMAND,
    date::COMMAND,
    devices::COMMAND,
    memory::COMMAND,
    uptime::COMMAND,
    reboot::COMMAND,
    shutdown::COMMAND,
    #[cfg(feature = "crash-test")]
    crash::COMMAND,
];

/// Finds a command by its exact name.
pub fn find(name: &str) -> Option<&'static Command> {
    LIST.iter().find(|command| command.name == name)
}
