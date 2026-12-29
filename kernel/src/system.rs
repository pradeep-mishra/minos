//! Everything the kernel owns, in one place. The prompt holds it and lends it to each command, so
//! every part has exactly one user at a time and nothing needs a lock.

use shared::history::History;
use shared::text_screen::TextScreen;

use crate::clock::Clock;
use crate::firmware::Firmware;
use crate::keys::Keys;
use crate::memory::Memory;
use crate::usb::Usb;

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
    /// The PC's firmware, for what [`System::restart`] and [`System::switch_off`] ask of it.
    pub firmware: Firmware,
    /// The USB controllers, and the keyboards on them.
    pub usb: Usb,
    /// Where the keys of all keyboards meet.
    pub keys: Keys,
}

impl System {
    /// Restarts the PC. Whoever calls this has first told the person what to do if nothing happens.
    pub fn restart(&mut self) -> ! {
        self.usb.stop_all();
        self.firmware.restart()
    }

    /// Switches the PC off. The same holds as for [`System::restart`].
    pub fn switch_off(&mut self) -> ! {
        self.usb.stop_all();
        self.firmware.switch_off()
    }
}
