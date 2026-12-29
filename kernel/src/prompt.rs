//! The prompt: shows the opening screen, then reads a line, runs its command, and starts again. On
//! other systems this part is called the "shell".

use shared::history::HistoryWalk;
use shared::key_decoding::Key;
use shared::line_editing::TypedLine;
use shared::text_screen::{Cursor, Ink};

use crate::commands::{self, ExtraWords};
use crate::keyboard;
use crate::system::System;

/// Runs the prompt for as long as minos runs.
pub fn run(mut system: System) -> ! {
    show_opening(&mut system);
    loop {
        system.screen.start_typed_line(system.history.next_number());
        let line = read_line(&mut system);
        let words = line.as_str().trim();
        // An empty line does nothing, so the next prompt has the same number.
        if words.is_empty() {
            continue;
        }
        system.history.add(&line);
        run_command(&mut system, words);
        if !system.screen.is_empty() {
            system.screen.end_line();
        }
    }
}

/// Says that minos runs and what to do first, and why typing may not work, if there is a reason.
fn show_opening(system: &mut System) {
    let System { screen, usb, .. } = system;
    screen.print(Ink::Typed, "minos");
    screen.end_line();
    screen.print(Ink::Text, "Type ");
    screen.print(Ink::Typed, "help");
    screen.print(Ink::Text, " and press Enter to see every command.");
    screen.end_line();
    screen.end_line();
    if let Some(message) = usb.decisions().opening_message() {
        message.print(screen);
        screen.end_line();
    }
}

/// Lets the person type at the prompt until Enter, and gives the line. The up and down arrows put
/// an earlier line in its place, which can then be changed like any other.
///
/// While it waits, everything about USB goes on: a key that is held repeats, and a keyboard that
/// was slow to start may still become ready.
fn read_line(system: &mut System) -> TypedLine {
    let System {
        screen,
        history,
        memory,
        usb,
        keys,
        ..
    } = system;
    let mut line = TypedLine::new();
    let mut walk = HistoryWalk::new(history);
    loop {
        usb.look(Some(&mut *memory), screen);
        let Some(key) = keys.next(usb) else {
            keyboard::sleep_until_next_look();
            continue;
        };
        match key {
            Key::Character(character) => line.add(character),
            Key::Backspace => line.remove_last(),
            // The arrows bring a copy: changing it leaves the history as it is. The next arrow
            // replaces it, and what was changed is lost, like any line that was not run. At
            // either end of the history the line stays as it is.
            Key::Up => line = walk.older().unwrap_or(line),
            Key::Down => line = walk.newer().unwrap_or(line),
            Key::Enter => break,
        }
        let cursor = if line.is_full() {
            Cursor::Hollow
        } else {
            Cursor::Full
        };
        screen.show_typed_line(line.as_str(), cursor);
    }
    screen.end_typed_line();
    line
}

/// Runs the command the first word names, or says why it cannot.
fn run_command(system: &mut System, words: &str) {
    let (name, extra_words) = words.split_once(' ').unwrap_or((words, ""));
    let screen = &mut system.screen;
    match commands::find(name) {
        None => {
            screen.print(
                Ink::Text,
                format_args!("There is no command called \"{name}\". "),
            );
            if name.contains(|character: char| character.is_ascii_uppercase()) {
                screen.print(Ink::Text, "Commands are lower case. ");
            }
            screen.print(Ink::Text, "Type ");
            screen.print(Ink::Typed, "help");
            screen.print(Ink::Text, " to see every command.");
            screen.end_line();
        }
        Some(command) if command.extra_words == ExtraWords::Refused && !extra_words.is_empty() => {
            screen.print(Ink::Typed, name);
            screen.print(Ink::Text, " takes no extra words. Type ");
            screen.print(Ink::Typed, name);
            screen.print(Ink::Text, " on its own.");
            screen.end_line();
        }
        Some(command) => (command.run)(system, extra_words.trim_start()),
    }
}
