//! The `crash` command: breaks minos on purpose, to show what a crash ("kernel panic") looks like.
//!
//! Only the crash-test copy of minos has it. What a crash puts on the screen is decided elsewhere:
//! in `failure_hook` when minos's own code gives up, and in `faults` when the processor steps in.

use core::hint::black_box;

use super::{Command, ExtraWords, Group};
use shared::text_screen::Ink;

use crate::system::System;

/// The command's entry in the list.
pub const COMMAND: Command = Command {
    name: "crash",
    purpose: "Break minos on purpose",
    group: Group::CrashTest,
    extra_words: ExtraWords::Taken,
    run,
};

/// Breaks minos in the chosen way. Without a choice, or with anything else, it only lists them.
fn run(system: &mut System, words: &str) {
    match words {
        "code" => fail_in_own_code(),
        "memory" => use_forbidden_memory(),
        "stack" => fill_the_stack(0),
        _ => list_choices(system),
    }
}

/// Lists the three ways to break minos.
fn list_choices(system: &mut System) {
    for (choice, purpose) in [
        ("crash code", "Make minos's own code fail"),
        ("crash memory", "Use memory minos must not touch"),
        ("crash stack", "Run out of stack"),
    ] {
        system
            .screen
            .print(Ink::Typed, format_args!("{choice:<14}"));
        system.screen.print(Ink::Text, purpose);
        system.screen.end_line();
    }
}

/// Gives up, as minos's own code does when it finds something that cannot be right.
fn fail_in_own_code() {
    panic!("crash code broke it on purpose.");
}

/// Reads from an address that leads to no memory.
fn use_forbidden_memory() {
    /// About 15 million MB up: far above the memory of any PC, and far below the kernel. So the
    /// bootloader never made this address lead anywhere.
    const FORBIDDEN_ADDRESS: u64 = 0x0dea_dbee_f000;

    // SAFETY: this is wrong on purpose, and does no harm: the processor stops the read before it
    // happens. Volatile makes the compiler keep it, although nobody uses what is read.
    unsafe { (FORBIDDEN_ADDRESS as *const u8).read_volatile() };
}

/// Calls itself without end. Each call puts a little more on the stack, until none is left.
#[expect(
    unconditional_recursion,
    reason = "running out of stack is what it is for"
)]
fn fill_the_stack(depth: u64) {
    fill_the_stack(black_box(depth) + 1);
    // With work left to do after the call, the compiler cannot turn the calls into a loop, which
    // would need no stack.
    black_box(depth);
}
