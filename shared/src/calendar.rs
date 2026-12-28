//! Dates and times: from what the PC's clock chip ("real-time clock", RTC) holds to a date, and
//! from two dates to the time between them.

use core::fmt::{self, Display, Formatter};

/// Set in [`ClockReading::format`] when the hours go from 0 to 23 instead of from 1 to 12.
const HOURS_TO_24: u8 = 1 << 1;
/// Set in [`ClockReading::format`] when a register holds a plain number, not two decimal digits
/// ("binary-coded decimal", BCD).
const PLAIN_NUMBERS: u8 = 1 << 2;
/// Set in [`ClockReading::hour`] in the afternoon, on a 12-hour clock.
const AFTERNOON: u8 = 1 << 7;

/// The clock chip's registers, exactly as read, not yet understood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ClockReading {
    /// Register 0.
    pub second: u8,
    /// Register 2.
    pub minute: u8,
    /// Register 4. On a 12-hour clock the highest bit means afternoon.
    pub hour: u8,
    /// Register 7: the day of the month.
    pub day: u8,
    /// Register 8.
    pub month: u8,
    /// Register 9: the last two digits of the year. The century is taken to be 2000.
    pub year: u8,
    /// Register 11 ("status register B"), which says how to read the others: bit 1 set means a
    /// 24-hour clock, bit 2 set means plain numbers instead of one decimal digit in each half of
    /// the byte.
    pub format: u8,
}

/// A date and time. Earlier ones compare as smaller.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DateTime {
    /// The full year, such as 2026.
    pub year: u16,
    /// 1 to 12.
    pub month: u8,
    /// 1 to 31.
    pub day: u8,
    /// 0 to 23.
    pub hour: u8,
    /// 0 to 59.
    pub minute: u8,
    /// 0 to 59.
    pub second: u8,
}

impl From<ClockReading> for DateTime {
    /// Understands a reading of the clock chip.
    fn from(reading: ClockReading) -> DateTime {
        let has_plain_numbers = reading.format & PLAIN_NUMBERS != 0;
        let number = |register: u8| {
            if has_plain_numbers {
                register
            } else {
                (register >> 4) * 10 + (register & 0x0f)
            }
        };
        let hour = if reading.format & HOURS_TO_24 != 0 {
            number(reading.hour)
        } else {
            // Twelve comes first on a 12-hour clock: at night it means 0, at noon 12.
            let afternoon = if reading.hour & AFTERNOON != 0 { 12 } else { 0 };
            number(reading.hour & !AFTERNOON) % 12 + afternoon
        };
        DateTime {
            year: 2000 + u16::from(number(reading.year)),
            month: number(reading.month),
            day: number(reading.day),
            hour,
            minute: number(reading.minute),
            second: number(reading.second),
        }
    }
}

impl DateTime {
    /// The time that has passed since an earlier moment, across midnight, month ends and leap days.
    /// None at all if `earlier` is in fact later, as after someone set the clock back.
    pub fn time_since(self, earlier: DateTime) -> ElapsedTime {
        ElapsedTime {
            seconds: self.in_seconds().saturating_sub(earlier.in_seconds()),
        }
    }

    /// The seconds from a fixed moment long ago to this one.
    fn in_seconds(self) -> u64 {
        let minutes = (self.in_days() * 24 + u64::from(self.hour)) * 60 + u64::from(self.minute);
        minutes * 60 + u64::from(self.second)
    }

    /// The days from a fixed day long ago to this one.
    ///
    /// Years are counted from March here. Then a leap day is the last day of its year, and the
    /// months before any other have the same lengths every year.
    fn in_days(self) -> u64 {
        let (year, month) = (u64::from(self.year), u64::from(self.month));
        let (year, months_since_march) = if month > 2 {
            (year, month - 3)
        } else {
            (year - 1, month + 9)
        };
        let leap_days = year / 4 - year / 100 + year / 400;
        // From March on, five months in a row always have 31, 30, 31, 30 and 31 days: 153 in all.
        // Dividing by 5 this way gives the days before each month exactly.
        let days_before_month = (months_since_march * 153 + 2) / 5;
        year * 365 + leap_days + days_before_month + u64::from(self.day)
    }
}

impl Display for DateTime {
    /// Writes it as `2026-12-27 20:41:07`.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let DateTime {
            year,
            month,
            day,
            hour,
            minute,
            second,
        } = self;
        write!(
            formatter,
            "{year}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}"
        )
    }
}

/// A length of time.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct ElapsedTime {
    /// All of it, in seconds.
    pub seconds: u64,
}

impl Display for ElapsedTime {
    /// Writes it in words, as `0 hours, 4 minutes, 12 seconds` or `1 hour, 1 minute, 1 second`.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        for (amount, unit, after) in [
            (self.seconds / 3600, "hour", ", "),
            (self.seconds / 60 % 60, "minute", ", "),
            (self.seconds % 60, "second", ""),
        ] {
            let plural = if amount == 1 { "" } else { "s" };
            write!(formatter, "{amount} {unit}{plural}{after}")?;
        }
        Ok(())
    }
}
