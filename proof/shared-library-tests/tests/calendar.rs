//! Dates and times: reading the clock chip in all its formats, and the time between two moments.

use shared::calendar::{ClockReading, DateTime};

/// A date and time from its parts.
fn moment(date: (u16, u8, u8), time: (u8, u8, u8)) -> DateTime {
    let ((year, month, day), (hour, minute, second)) = (date, time);
    DateTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
    }
}

/// What the chip holds on 27 December 2026, 41 minutes and 7 seconds past the hour given, in the
/// format given.
fn reading(hour: u8, format: u8) -> ClockReading {
    let has_plain_numbers = format & 0b100 != 0;
    let (second, minute, day, month, year) = if has_plain_numbers {
        (7, 41, 27, 12, 26)
    } else {
        (0x07, 0x41, 0x27, 0x12, 0x26)
    };
    ClockReading {
        second,
        minute,
        hour,
        day,
        month,
        year,
        format,
    }
}

#[test]
fn all_four_formats_of_the_chip_are_understood() {
    for (hour, format, expected) in [
        (0x20, 0b010, "2026-12-27 20:41:07"), // digits, 24 hours: the usual one
        (20, 0b110, "2026-12-27 20:41:07"),   // plain numbers, 24 hours
        (0x88, 0b000, "2026-12-27 20:41:07"), // digits, 12 hours, afternoon
        (0x88, 0b100, "2026-12-27 20:41:07"), // plain numbers, 12 hours, afternoon
        (0x08, 0b000, "2026-12-27 08:41:07"),
        (0x12, 0b000, "2026-12-27 00:41:07"), // twelve at night
        (0x92, 0b000, "2026-12-27 12:41:07"), // twelve at noon
        (0x8b, 0b100, "2026-12-27 23:41:07"),
    ] {
        let date = DateTime::from(reading(hour, format));
        assert_eq!(date.to_string(), expected, "hour {hour:#x}, {format:#b}");
    }
}

#[test]
fn dates_are_written_with_two_digits_each() {
    let date = moment((2027, 1, 2), (3, 4, 5));
    assert_eq!(date.to_string(), "2027-01-02 03:04:05");
}

#[test]
fn elapsed_time_crosses_midnight_months_years_and_leap_days() {
    let midday = (12, 0, 0);
    for (earlier, later, expected) in [
        (
            moment((2026, 12, 27), (20, 41, 7)),
            moment((2026, 12, 27), (20, 45, 19)),
            "0 hours, 4 minutes, 12 seconds",
        ),
        (
            moment((2026, 12, 31), (23, 59, 59)),
            moment((2027, 1, 1), (1, 1, 0)),
            "1 hour, 1 minute, 1 second",
        ),
        (
            moment((2027, 2, 28), (23, 59, 58)),
            moment((2027, 3, 1), (0, 0, 0)),
            "0 hours, 0 minutes, 2 seconds",
        ),
        (
            moment((2028, 2, 28), midday),
            moment((2028, 3, 1), midday),
            "48 hours, 0 minutes, 0 seconds",
        ),
        (
            moment((2027, 1, 1), midday),
            moment((2029, 1, 1), midday),
            "17544 hours, 0 minutes, 0 seconds",
        ),
        (
            moment((2026, 4, 30), midday),
            moment((2026, 5, 1), midday),
            "24 hours, 0 minutes, 0 seconds",
        ),
    ] {
        assert_eq!(later.time_since(earlier).to_string(), expected);
    }
}

#[test]
fn a_clock_set_back_gives_no_time_and_nonsense_does_no_harm() {
    let earlier = moment((2026, 12, 27), (20, 41, 7));
    let later = moment((2026, 12, 27), (20, 45, 19));
    assert_eq!(earlier.time_since(later).seconds, 0);
    for byte in [0x00, 0xff] {
        let nonsense = DateTime::from(ClockReading {
            second: byte,
            minute: byte,
            hour: byte,
            day: byte,
            month: byte,
            year: byte,
            format: byte,
        });
        let _ = nonsense.time_since(nonsense).to_string();
    }
}

/// What the usual clock chip holds at a moment: two decimal digits in each byte, 24 hours.
fn usual_reading(year: u8, month: u8, day: u8, time: [u8; 3]) -> ClockReading {
    let digits = |number: u8| number / 10 * 16 + number % 10;
    let [hour, minute, second] = time.map(digits);
    ClockReading {
        second,
        minute,
        hour,
        day: digits(day),
        month: digits(month),
        year: digits(year),
        format: 0b010,
    }
}

#[test]
fn hours_count_up_from_two_clock_readings() {
    // From eleven in the evening, so that every case but the first crosses the end of a year.
    let started = DateTime::from(usual_reading(26, 12, 31, [23, 0, 0]));
    for ((year, month, day), time, expected) in [
        (
            (26, 12, 31),
            [23, 59, 59],
            "0 hours, 59 minutes, 59 seconds",
        ),
        ((27, 1, 1), [0, 0, 0], "1 hour, 0 minutes, 0 seconds"),
        ((27, 1, 1), [0, 1, 1], "1 hour, 1 minute, 1 second"),
        ((27, 1, 1), [23, 0, 0], "24 hours, 0 minutes, 0 seconds"),
        ((27, 1, 2), [0, 0, 0], "25 hours, 0 minutes, 0 seconds"),
    ] {
        let now = DateTime::from(usual_reading(year, month, day, time));
        assert_eq!(now.time_since(started).to_string(), expected);
    }
}
