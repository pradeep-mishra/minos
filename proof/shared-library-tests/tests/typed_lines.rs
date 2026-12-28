//! The line being typed and the history of lines: their limits, and the numbers that stay.

use shared::history::{History, HistoryWalk};
use shared::line_editing::TypedLine;

/// A line with these characters typed.
fn line(characters: &str) -> TypedLine {
    let mut line = TypedLine::new();
    characters.chars().for_each(|character| line.add(character));
    line
}

#[test]
fn a_line_takes_200_characters_and_ignores_more() {
    let mut line = line(&"m".repeat(199));
    assert!(!line.is_full());
    line.add('n');
    assert!(line.is_full());
    line.add('x');
    assert_eq!(line.as_str(), format!("{}n", "m".repeat(199)));
    line.remove_last();
    assert!(!line.is_full());
    assert_eq!(line.as_str(), "m".repeat(199));
}

#[test]
fn removing_from_an_empty_line_does_nothing() {
    let mut line = line("a");
    line.remove_last();
    line.remove_last();
    assert_eq!(line.as_str(), "");
    line.add('b');
    assert_eq!(line.as_str(), "b");
}

#[test]
fn history_keeps_the_latest_100_and_their_numbers() {
    let mut history = History::new();
    assert_eq!(history.next_number(), 1);
    assert_eq!(history.lines().count(), 0);
    for number in 1..=100 {
        history.add(&line(&format!("echo {number}")));
    }
    assert_eq!(history.lines().next(), Some((1, "echo 1")));
    for number in 101..=250 {
        assert_eq!(history.next_number(), number);
        history.add(&line(&format!("echo {number}")));
    }
    let lines: Vec<(u64, &str)> = history.lines().collect();
    assert_eq!(lines.len(), 100);
    assert_eq!(lines[0], (151, "echo 151"));
    assert_eq!(lines[99], (250, "echo 250"));
    assert!(lines.is_sorted());
}

/// A history of these lines.
fn history_of(lines: &[&str]) -> History {
    let mut history = History::new();
    lines.iter().for_each(|words| history.add(&line(words)));
    history
}

/// Takes steps through a history, `-` to an older line and `+` to a newer one, and gives what each
/// brought.
fn walk(history: &History, steps: &str) -> Vec<Option<String>> {
    let mut walk = HistoryWalk::new(history);
    let brought = steps.chars().map(|step| match step {
        '-' => walk.older(),
        _ => walk.newer(),
    });
    brought
        .map(|line| line.map(|line| line.as_str().to_owned()))
        .collect()
}

#[test]
fn walking_an_empty_history_brings_nothing() {
    assert_eq!(walk(&History::new(), "-+-"), [None, None, None]);
}

#[test]
fn walking_stops_at_the_oldest_and_after_the_newest() {
    let history = history_of(&["one", "two", "two"]);
    let one = Some("one".to_owned());
    let two = Some("two".to_owned());
    let empty = Some(String::new());
    assert_eq!(
        walk(&history, "+---"),
        [None, two.clone(), two.clone(), one.clone()]
    );
    assert_eq!(
        walk(&history, "-----+++++"),
        [
            two.clone(),
            two.clone(),
            one,
            None,
            None,
            two.clone(),
            two,
            empty,
            None,
            None
        ]
    );
}

#[test]
fn walking_reaches_exactly_the_100_lines_kept() {
    let mut history = History::new();
    for number in 1..=250 {
        history.add(&line(&format!("echo {number}")));
    }
    let brought = walk(&history, &"-".repeat(101));
    assert_eq!(brought[0].as_deref(), Some("echo 250"));
    assert_eq!(brought[99].as_deref(), Some("echo 151"));
    assert_eq!(brought[100], None);
}

#[test]
fn changing_and_running_a_line_brought_back_leaves_the_original() {
    let mut history = history_of(&["echo one", "hello", "echo two"]);
    let mut walk = HistoryWalk::new(&history);
    walk.older();
    walk.older();
    let mut changed = walk.older().expect("there are three lines");
    changed.remove_last();
    changed.add('!');
    history.add(&changed);
    let lines: Vec<&str> = history.lines().map(|(_, words)| words).collect();
    assert_eq!(lines, ["echo one", "hello", "echo two", "echo on!"]);
}
