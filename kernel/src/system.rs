//! Everything the kernel owns, in one place. The prompt holds it and lends it to each command, so
//! every part has exactly one user at a time and nothing needs a lock.

use shared::history::History;
use shared::text_screen::TextScreen;

use crate::clock::Clock;
use crate::firmware::Firmware;
use crate::memory::Memory;

/// The parts of the running system a command may use.
pub struct System {
    /// Where answers are printed.
    pub screen: TextScreen,
    /// The commands typed since startup.
    pub history: History,
    /// The PC's memory, and how much of it is taken.
    pub memory: Memory,
    /// The PC's clock chip.
    pub clock: Clock,
    /// The way to restart the PC or switch it off.
    pub firmware: Firmware,
}
