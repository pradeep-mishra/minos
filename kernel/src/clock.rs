//! The driver for the PC's clock chip, the only source of time: it goes on counting when the PC is
//! off. It is known as the "real-time clock" (RTC) or, after the chip it shares with some old
//! settings, as "the CMOS clock".

use shared::calendar::{ClockReading, DateTime, ElapsedTime};
use x86_64::instructions::port::Port;

/// The clock chip, and the moment minos started.
pub struct Clock {
    /// What the clock showed at startup.
    started: DateTime,
}

impl Clock {
    /// Reads the clock for the first time and remembers that as the moment minos started.
    pub fn start() -> Clock {
        Clock { started: read() }
    }

    /// The date and time now.
    pub fn now(&self) -> DateTime {
        read()
    }

    /// How long minos has been running.
    pub fn time_since_start(&self) -> ElapsedTime {
        self.now().time_since(self.started)
    }
}

/// Reads the clock chip.
///
/// Once a second the chip changes its registers, one after the other. A reading taken in the
/// middle of that would mix two times, such as 10:59:59 and 11:00:00 into 10:00:00. So the chip is
/// read until two readings in a row, with no change going on, are the same.
fn read() -> DateTime {
    /// How often to try before taking the reading as it is. A change takes 2 thousandths of a
    /// second at most, far less than this many readings.
    const PATIENCE: usize = 10_000;

    let mut last = read_registers();
    for _ in 0..PATIENCE {
        let reading = read_registers();
        if reading.is_some() && reading == last {
            break;
        }
        last = reading;
    }
    last.unwrap_or_else(read_registers_as_they_are).into()
}

/// Reads all registers. Gives nothing while the chip is changing them.
fn read_registers() -> Option<ClockReading> {
    /// The register that tells whether a change is going on: "status register A".
    const STATE_REGISTER: u8 = 10;
    /// Its bit for that: "update in progress".
    const CHANGING: u8 = 1 << 7;

    (read_register(STATE_REGISTER) & CHANGING == 0).then(read_registers_as_they_are)
}

/// Reads all registers without asking.
fn read_registers_as_they_are() -> ClockReading {
    ClockReading {
        second: read_register(0),
        minute: read_register(2),
        hour: read_register(4),
        day: read_register(7),
        month: read_register(8),
        year: read_register(9),
        format: read_register(11),
    }
}

/// Reads one of the chip's registers.
fn read_register(number: u8) -> u8 {
    /// The port that takes the number of a register.
    const CHOICE_PORT: u16 = 0x70;
    /// The port that then gives its value.
    const VALUE_PORT: u16 = 0x71;

    // SAFETY: reading any of these registers changes nothing in the chip.
    unsafe {
        Port::new(CHOICE_PORT).write(number);
        Port::new(VALUE_PORT).read()
    }
}
