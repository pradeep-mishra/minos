//! The one thing the kernel still asks of the PC's firmware: to restart the PC or switch it off.

/// The way to the firmware's restart call.
pub struct Firmware {
    /// Address of the firmware's `ResetSystem` call.
    #[expect(dead_code, reason = "the next step of part A uses it")]
    reset_system_address: u64,
}

impl Firmware {
    /// Remembers where the firmware's call is.
    pub fn new(reset_system_address: u64) -> Firmware {
        Firmware {
            reset_system_address,
        }
    }

    /// Restarts the PC. If the firmware ignores it, minos stops here; so whoever calls this has
    /// first told the person what to do then.
    pub fn restart(&self) -> ! {
        todo!("part A")
    }

    /// Switches the PC off. The same holds as for [`Firmware::restart`].
    pub fn switch_off(&self) -> ! {
        todo!("part A")
    }
}
