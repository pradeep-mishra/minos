//! The light screen: the message of a crash and of a start that failed, and how long ones wrap and
//! end.

use shared::cannot_start::CannotStart;
use shared::crash_message::{self, CrashCause};
use shared::light_screen::LightScreen;
use shared::look;
use shared_library_tests::{Reading, TestScreen};

/// Draws a crash message over a screen that was in use, and reads it.
fn crash(width: u32, height: u32, cause: CrashCause) -> Reading {
    let test = TestScreen::new(width, height);
    let mut screen = test.text_screen();
    for _ in 0..30 {
        screen.print_as_typed(shared::text_screen::Ink::Text, "m".repeat(200));
        screen.end_line();
    }
    crash_message::show(test.picture(), cause, None);
    assert_eq!(test.pixel(0, 0), look::CRASH_GROUND);
    test.read()
}

/// The two lines every crash message ends with.
const WHAT_TO_DO: [&str; 2] = [
    "        Switch this PC off and on again.",
    "        If it does not switch off, hold the power button until it does.",
];

#[test]
fn each_crash_says_what_and_where() {
    let own_code = CrashCause::OwnCode {
        reason: &"crash code broke it on purpose.",
        file: "kernel/src/commands/crash.rs",
        line: 42,
    };
    let reading = crash(1280, 800, own_code);
    assert_eq!(
        reading.words,
        [
            "        minos has crashed.",
            "",
            "        What   minos's own code failed: crash code broke it on purpose.",
            "        Where  kernel/src/commands/crash.rs, line 42",
            "",
            WHAT_TO_DO[0],
            WHAT_TO_DO[1],
        ]
    );
    assert_eq!(reading.colours[0], "        sssss sss ssssssss");
    assert_eq!(
        reading.colours[3],
        "        sssss  xxxxxxxxxxxxxxxxxxxxxxxxxxxxx xxxx xx"
    );

    let fault = |number| CrashCause::ProcessorFault {
        number,
        address: 0xffff_ffff_8001_4c2e,
    };
    let bad_memory = CrashCause::BadMemory {
        address: 0x0dea_dbee_f000,
    };
    for (cause, what, place) in [
        (
            bad_memory,
            "Bad memory access: minos used memory it must not touch.",
            "Address 0xdeadbeef000",
        ),
        (
            fault(0),
            "The processor stopped minos: a division by zero.",
            "Address 0xffffffff80014c2e",
        ),
        (
            fault(6),
            "The processor stopped minos: an instruction it does not know.",
            "Address 0xffffffff80014c2e",
        ),
        (
            fault(13),
            "The processor stopped minos: a broken protection rule.",
            "Address 0xffffffff80014c2e",
        ),
        (
            fault(12),
            "The processor stopped minos: fault number 12.",
            "Address 0xffffffff80014c2e",
        ),
    ] {
        let words = crash(640, 480, cause).words;
        assert_eq!(words[2], format!("        What   {what}"));
        assert_eq!(words[3], format!("        Where  {place}"));
        assert_eq!(words[5..], WHAT_TO_DO);
    }

    let words = crash(640, 480, CrashCause::OutOfStack).words;
    assert_eq!(words[2], "        What   minos ran out of stack.");
    assert_eq!(words[3], "");
    assert_eq!(words[4..], WHAT_TO_DO);
}

#[test]
fn a_very_long_reason_is_cut_after_a_whole_word_and_the_advice_still_shows() {
    let reason = "the list of memory areas has a hole where none may be, ".repeat(18);
    let cause = |reason| CrashCause::OwnCode {
        reason,
        file: "kernel/src/memory/areas_reported_by_the_firmware.rs",
        line: 1207,
    };
    let words = crash(1280, 800, cause(&reason)).words;
    // As in the chosen picture `crashed-a-very-long-reason.png`.
    assert_eq!(
        words[2],
        "        What   minos's own code failed: the list of memory areas has a hole where none"
    );
    assert_eq!(
        words[3],
        "               may be, the list of memory areas has a hole where none may be, the list"
    );
    assert_eq!(
        words[11],
        "               areas has a hole where none may be, the list of memory areas has a..."
    );
    assert_eq!(
        words[12],
        "        Where  kernel/src/memory/areas_reported_by_the_firmware.rs, line 1207"
    );
    assert_eq!(words[14..], WHAT_TO_DO);

    // A single word that never ends has no better place to be cut than the last cells.
    let endless = "m".repeat(2000);
    let words = crash(640, 480, cause(&endless)).words;
    assert_eq!(words[11], format!("               {}...", "m".repeat(61)));
    assert_eq!(words[words.len() - 2..], WHAT_TO_DO);
}

#[test]
fn a_reason_of_exactly_ten_rows_is_not_cut() {
    let test = TestScreen::new(640, 480);
    let row = "m".repeat(64);
    let value = [row.as_str(); 10].join(" ") + "   ";
    LightScreen::take_over(test.picture()).labelled_line("What", value);
    let words = test.read().words;
    assert_eq!(words.len(), 10);
    assert_eq!(words[9], format!("               {row}"));
}

#[test]
fn line_breaks_in_rusts_own_words_become_spaces() {
    let test = TestScreen::new(640, 480);
    LightScreen::take_over(test.picture()).labelled_line("What", "left: 1\n right: 2");
    assert_eq!(test.read().words, ["        What   left: 1  right: 2"]);
}

#[test]
fn each_reason_not_to_start_is_said_whole() {
    let rebuild: &[&str] = &[
        "Build the image again, then start from it.",
        "On a USB stick, write the new image to the stick first.",
    ];
    let cases = [
        (
            CannotStart::KernelMissing,
            "The kernel file is missing from the minos image.",
            rebuild,
        ),
        (
            CannotStart::KernelCutShort,
            "The kernel file in the minos image is cut short.",
            rebuild,
        ),
        (
            CannotStart::KernelDamaged,
            "The kernel file in the minos image is damaged.",
            rebuild,
        ),
        (
            CannotStart::TooLittleMemory,
            "This PC does not have enough memory for minos.",
            &["Start minos on a PC with more memory."],
        ),
        (
            CannotStart::FirmwareRefused,
            "This PC's firmware did not let minos start.",
            &["Switch this PC off and on again."],
        ),
    ];
    for (problem, reason, advice) in cases {
        for (width, height) in [(640, 480), (1280, 800)] {
            let test = TestScreen::new(width, height);
            problem.show(test.picture());
            let mut expected = vec!["minos cannot start.", "", reason, ""];
            expected.extend(advice);
            let reading = test.read();
            let words: Vec<&str> = reading.words.iter().map(|row| row.trim_start()).collect();
            assert_eq!(words, expected);
            assert_eq!(
                reading.colours[0],
                "        sssss xxxxxx xxxxxx".replace('x', "s")
            );
            assert_eq!(&reading.colours[2][..11], "        xxx");
        }
    }
}
