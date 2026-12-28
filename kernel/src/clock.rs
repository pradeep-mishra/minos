//! The driver for the PC's clock chip, the only source of time: it goes on counting when the PC is
//! off.

use shared::calendar::{DateTime, ElapsedTime};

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
fn read() -> DateTime {
    todo!("part A")
}
