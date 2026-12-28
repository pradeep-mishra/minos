//! The one thing the kernel still asks of the PC's firmware: to restart the PC or switch it off.
//! The call for it is one of UEFI's "runtime services", which stay when the bootloader has ended
//! the rest.

use core::ptr::null;

use uefi_raw::Status;
use uefi_raw::table::runtime::ResetType;

/// The firmware's `ResetSystem` call: what to do, why, and an explanation we do not give.
type ResetSystem = unsafe extern "efiapi" fn(ResetType, Status, usize, *const u8);

/// The way to the firmware's restart call.
pub struct Firmware {
    /// Address of the firmware's `ResetSystem` call.
    reset_system_address: u64,
}

impl Firmware {
    /// Remembers where the firmware's call is.
    ///
    /// # Safety
    ///
    /// The address must be the one from the bootloader's handover.
    pub unsafe fn new(reset_system_address: u64) -> Firmware {
        Firmware {
            reset_system_address,
        }
    }

    /// Restarts the PC. If the firmware ignores it, minos stops here; so whoever calls this has
    /// first told the person what to do then.
    pub fn restart(&self) -> ! {
        self.reset_system(ResetType::COLD)
    }

    /// Switches the PC off. The same holds as for [`Firmware::restart`].
    pub fn switch_off(&self) -> ! {
        self.reset_system(ResetType::SHUTDOWN)
    }

    /// Makes the call.
    fn reset_system(&self, what: ResetType) -> ! {
        // The firmware may take long, and must not be disturbed by our timer.
        x86_64::instructions::interrupts::disable();
        // SAFETY: `new` was given the address of the firmware's own call. The bootloader has left
        // all memory and devices it needs reachable at their real addresses.
        unsafe {
            let call: ResetSystem = core::mem::transmute(self.reset_system_address);
            call(what, Status::SUCCESS, 0, null());
        }
        crate::stop()
    }
}
