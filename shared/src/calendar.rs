//! Dates and times: from what the PC's clock chip holds to a date, and from two dates to the time
//! between them.

use core::fmt::{self, Display, Formatter};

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
    /// Register 11, which says how to read the others: bit 1 set means a 24-hour clock, bit 2 set
    /// means plain numbers instead of one decimal digit in each half of the byte.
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
    fn from(_reading: ClockReading) -> DateTime {
        todo!("part B")
    }
}

impl DateTime {
    /// The time that has passed since an earlier moment, across midnight, month ends and leap days.
    /// None at all if `earlier` is in fact later, as after someone set the clock back.
    pub fn time_since(self, _earlier: DateTime) -> ElapsedTime {
        todo!("part B")
    }
}

impl Display for DateTime {
    /// Writes it as `2026-12-27 20:41:07`.
    fn fmt(&self, _formatter: &mut Formatter<'_>) -> fmt::Result {
        todo!("part B")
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
    fn fmt(&self, _formatter: &mut Formatter<'_>) -> fmt::Result {
        todo!("part B")
    }
}
