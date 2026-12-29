//! The text screen: which letters stand where after printing, wrapping, typing and scrolling.

use shared::picture::ColourOrder;
use shared::text_screen::{Cursor, Ink, TextScreen};
use shared_library_tests::{FULL_CURSOR, HOLLOW_CURSOR, TestScreen};

/// Screens that use the four letter sizes: width, height, and the text columns and rows each has.
const SCREENS: [(u32, u32, usize, usize); 4] = [
    (640, 480, 71, 25),
    (1280, 800, 80, 28),
    (1920, 1080, 80, 29),
    (3200, 1900, 80, 25),
];

/// Words at the text column.
fn at_text_column(words: &str) -> String {
    format!("        {words}")
}

#[test]
fn every_letter_is_the_font_makers_at_every_size() {
    let characters: String = (' '..='~').collect();
    for (width, height, text_columns, _) in SCREENS {
        let test = TestScreen::new(width, height);
        test.text_screen().print_as_typed(Ink::Text, &characters);
        let (first, second) = characters.split_at(text_columns);
        assert_eq!(
            test.read().words,
            [at_text_column(first), at_text_column(second)],
            "{width}x{height}"
        );
    }
}

#[test]
fn screens_with_a_gap_or_red_first_look_the_same() {
    for colour_order in [ColourOrder::RedFirst, ColourOrder::BlueFirst] {
        let test = TestScreen::with_layout(1366, 768, 1376, colour_order);
        let mut screen = test.text_screen();
        screen.print(Ink::Quiet, "Total ");
        screen.print(Ink::Text, format_args!("{:>5} MB", 255));
        let reading = test.read();
        assert_eq!(reading.words, ["        Total   255 MB"]);
        assert_eq!(reading.colours, ["        qqqqq   ttt tt"]);
    }
}

#[test]
fn sentences_wrap_between_words_across_calls() {
    let test = TestScreen::new(1280, 800);
    let mut screen = test.text_screen();
    screen.print(
        Ink::Text,
        "There is no command called \"HELP\". Commands are lower case. Type ",
    );
    screen.print(Ink::Typed, "help");
    screen.print(Ink::Text, " to see every command.");
    screen.end_line();
    assert_eq!(
        test.read().words,
        [
            "        There is no command called \"HELP\". Commands are lower case. Type help to see",
            "        every command.",
        ]
    );
}

#[test]
fn a_word_split_over_calls_moves_as_a_whole() {
    let test = TestScreen::new(640, 480);
    let mut screen = test.text_screen();
    screen.print(Ink::Text, "a".repeat(66));
    screen.print(Ink::Text, " ab");
    screen.print(Ink::Typed, "cdef");
    let reading = test.read();
    assert_eq!(reading.words[1], at_text_column("abcdef"));
    assert_eq!(reading.colours[1], at_text_column("ttTTTT"));
}

#[test]
fn a_row_that_is_exactly_full_swallows_the_spaces_after_it() {
    let test = TestScreen::new(640, 480);
    let full_row = "a".repeat(71);
    test.text_screen()
        .print(Ink::Text, format_args!("{full_row}  next"));
    assert_eq!(
        test.read().words,
        [at_text_column(&full_row), at_text_column("next")]
    );
}

#[test]
fn a_whole_word_that_ends_a_row_exactly_stays_there() {
    let test = TestScreen::new(640, 480);
    let mut screen = test.text_screen();
    let full_row = format!("{} end", "a".repeat(67));
    screen.print(Ink::Text, &full_row);
    screen.print(Ink::Text, " next");
    assert_eq!(
        test.read().words,
        [at_text_column(&full_row), at_text_column("next")]
    );
}

#[test]
fn a_word_longer_than_a_row_breaks_at_the_last_cell() {
    let test = TestScreen::new(1280, 800);
    let word = "m".repeat(200);
    test.text_screen().print(
        Ink::Text,
        format_args!("There is no command called \"{word}\". Type help."),
    );
    assert_eq!(
        test.read().words,
        [
            at_text_column("There is no command called"),
            at_text_column(&format!("\"{}", "m".repeat(79))),
            at_text_column(&"m".repeat(80)),
            at_text_column(&format!("{}\". Type help.", "m".repeat(41))),
        ]
    );
}

#[test]
fn text_as_typed_wraps_at_the_last_cell_and_keeps_its_spaces() {
    let test = TestScreen::new(640, 480);
    test.text_screen()
        .print_as_typed(Ink::Text, format_args!("{}  b  c", "a".repeat(70)));
    assert_eq!(
        test.read().words,
        [at_text_column(&"a".repeat(70)), at_text_column(" b  c")]
    );
}

#[test]
fn numbers_stand_right_aligned_in_the_margin() {
    let test = TestScreen::new(640, 480);
    let mut screen = test.text_screen();
    for number in [7, 111, 99_999] {
        screen.print_number_in_margin(number);
        screen.print_as_typed(Ink::Text, "date");
        screen.end_line();
    }
    let reading = test.read();
    assert_eq!(
        reading.words,
        ["    7   date", "  111   date", "99999   date"]
    );
    assert_eq!(reading.colours[1], "  mmm   tttt");
}

#[test]
fn past_the_last_row_everything_moves_up() {
    for (width, height, _, rows) in SCREENS {
        let test = TestScreen::new(width, height);
        let mut screen = test.text_screen();
        for number in 1..=40 {
            screen.print(Ink::Text, format_args!("line {number}"));
            screen.end_line();
        }
        screen.print(Ink::Text, "last");
        let words = test.read().words;
        assert_eq!(words.len(), rows, "{width}x{height}");
        assert_eq!(words[0], format!("        line {}", 42 - rows));
        assert_eq!(words[rows - 2], "        line 40");
        assert_eq!(words[rows - 1], "        last");
    }
}

#[test]
fn clear_empties_everything_and_starts_at_the_top() {
    let test = TestScreen::new(640, 480);
    let mut screen = test.text_screen();
    assert!(screen.is_empty());
    for _ in 0..30 {
        screen.print_as_typed(Ink::Typed, "m".repeat(200));
        screen.end_line();
    }
    assert!(!screen.is_empty());
    screen.clear();
    assert!(screen.is_empty());
    assert!(test.read().words.is_empty());
    screen.print(Ink::Text, "top");
    assert_eq!(test.read().words, ["        top"]);
}

/// Shows a line being typed and gives what the screen then holds.
fn type_line(
    test: &TestScreen,
    screen: &mut TextScreen,
    line: &str,
    cursor: Cursor,
) -> Vec<String> {
    screen.show_typed_line(line, cursor);
    test.read().words
}

#[test]
fn a_typed_line_shows_its_number_and_a_cursor() {
    let test = TestScreen::new(1280, 800);
    let mut screen = test.text_screen();
    let empty_prompt = [format!("    7 > {FULL_CURSOR}")];
    screen.start_typed_line(7);
    assert_eq!(test.read().words, empty_prompt);
    let words = type_line(&test, &mut screen, "upti", Cursor::Full);
    assert_eq!(words, [format!("    7 > upti{FULL_CURSOR}")]);
    assert_eq!(test.read().colours, ["    m m TTTTT"]);
    let words = type_line(&test, &mut screen, "", Cursor::Full);
    assert_eq!(words, empty_prompt);
}

#[test]
fn a_line_that_fills_its_row_puts_the_cursor_on_the_next() {
    for (width, height, text_columns, _) in SCREENS {
        let test = TestScreen::new(width, height);
        let mut screen = test.text_screen();
        screen.start_typed_line(7);
        let line = "a".repeat(text_columns);
        let words = type_line(&test, &mut screen, &line, Cursor::Full);
        let second_row = at_text_column(&FULL_CURSOR.to_string());
        assert_eq!(words, [format!("    7 > {line}"), second_row]);

        let shorter = &line[1..];
        let words = type_line(&test, &mut screen, shorter, Cursor::Full);
        assert_eq!(words, [format!("    7 > {shorter}{FULL_CURSOR}")]);

        // The answer to a line that fills its row starts right under it, where the cursor stood.
        screen.show_typed_line(&line, Cursor::Full);
        screen.end_typed_line();
        screen.print(Ink::Text, "answer");
        assert_eq!(
            test.read().words,
            [format!("    7 > {line}"), at_text_column("answer")]
        );
    }
}

#[test]
fn a_full_line_has_a_hollow_cursor() {
    for (width, height, text_columns, _) in SCREENS {
        let test = TestScreen::new(width, height);
        let mut screen = test.text_screen();
        screen.start_typed_line(7);
        for (length, cursor, shape) in [
            (200, Cursor::Hollow, HOLLOW_CURSOR),
            (199, Cursor::Full, FULL_CURSOR),
        ] {
            let words = type_line(&test, &mut screen, &"m".repeat(length), cursor);
            let on_last_row = "m".repeat(length % text_columns);
            assert_eq!(words[2], at_text_column(&format!("{on_last_row}{shape}")));
        }
    }
}

#[test]
fn a_long_line_scrolls_the_screen_and_a_short_one_leaves_nothing_behind() {
    let test = TestScreen::new(640, 480);
    let mut screen = test.text_screen();
    for number in 1..=24 {
        screen.print(Ink::Text, format_args!("line {number}"));
        screen.end_line();
    }
    screen.start_typed_line(7);
    let words = type_line(&test, &mut screen, &"m".repeat(142), Cursor::Full);
    assert_eq!(words.len(), 25);
    assert_eq!(words[0], "        line 3");
    assert_eq!(words[22], format!("    7 > {}", "m".repeat(71)));
    assert_eq!(words[24], at_text_column(&FULL_CURSOR.to_string()));

    let words = type_line(&test, &mut screen, "date", Cursor::Full);
    assert_eq!(words.len(), 23);
    assert_eq!(words[22], format!("    7 > date{FULL_CURSOR}"));

    screen.end_typed_line();
    assert_eq!(test.read().words[22], "    7 > date");
}

#[test]
fn rows_at_fixed_places_keep_nothing_of_what_stood_there() {
    for (width, height, columns, rows) in SCREENS {
        let test = TestScreen::new(width, height);
        let mut screen = test.text_screen();
        assert_eq!(screen.text_width() as usize, columns);
        assert_eq!(screen.row_count() as usize, rows);
        let last = screen.row_count() - 1;
        for row in 0..=last {
            screen
                .row(row, true)
                .put(Ink::Typed, "m".repeat(columns + 5));
        }
        let full = format!("      > {}", "m".repeat(columns));
        assert_eq!(test.read().words, vec![full.clone(); rows]);

        // Two parts at their columns, one that reaches into the next, and a row below the last.
        screen
            .row(0, false)
            .put(Ink::Quiet, "Now")
            .at(13)
            .put(Ink::Text, "Finished");
        screen
            .row(1, true)
            .put(Ink::Text, "a long word")
            .at(5)
            .put(Ink::Text, "next");
        screen.row(last, false);
        screen.row(last + 1, true).put(Ink::Text, "nowhere");
        let words = test.read().words;
        assert_eq!(words[0], at_text_column("Now          Finished"));
        assert_eq!(words[1], "      > a long word next");
        assert_eq!(words[2], full);
        assert_eq!(words.len(), rows - 1, "the last row is empty again");
    }
}
