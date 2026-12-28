//! The line being typed and the history of lines: their limits, and the numbers that stay.

use shared::history::History;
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
