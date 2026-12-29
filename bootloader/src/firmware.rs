//! The firmware's services, as the bootloader uses them. Every answer is checked here, and every
//! refusal becomes one of the reasons a person can be told.
//!
//! UEFI has two groups of them. The "boot services" exist only until the bootloader ends them; the
//! "runtime services", such as the restart call, stay for as long as the PC is on.

use core::ffi::c_void;
use core::ptr::{null, null_mut};

use shared::cannot_start::CannotStart;
use uefi_raw::table::boot::{AllocateType, BootServices, MemoryDescriptor, MemoryType, PAGE_SIZE};
use uefi_raw::table::configuration::ConfigurationTable;
use uefi_raw::table::system::SystemTable;
use uefi_raw::{Guid, Handle, Status};

/// The way to the firmware's services.
pub struct Firmware {
    /// What the firmware calls this program.
    program: Handle,
    /// The firmware's own list of what it offers.
    system_table: *mut SystemTable,
}

impl Firmware {
    /// Remembers the way to the firmware.
    ///
    /// # Safety
    ///
    /// Both values must be the ones the firmware gave this program when it started it, and the
    /// result must not be used once [`Firmware::end`] has succeeded.
    pub unsafe fn new(program: Handle, system_table: *mut SystemTable) -> Firmware {
        Firmware {
            program,
            system_table,
        }
    }

    /// The services that exist only until the kernel takes over ("boot services").
    fn boot_services(&self) -> &BootServices {
        // SAFETY: `new` was given the firmware's real table, and the firmware keeps both tables in
        // place until its control ends.
        unsafe { &*(*self.system_table).boot_services }
    }

    /// Finds the interface of a kind that a certain thing offers, such as the files of a disk.
    ///
    /// UEFI calls an interface a "protocol", the thing that offers it a "handle", and tells the
    /// kinds apart by a long number each, a "GUID".
    pub fn interface<T>(&self, thing: Handle, kind: &Guid) -> Option<*mut T> {
        let mut interface: *mut c_void = null_mut();
        // SAFETY: both pointers are to values that live through the call.
        let status = unsafe { (self.boot_services().handle_protocol)(thing, kind, &mut interface) };
        (status.is_success() && !interface.is_null()).then_some(interface.cast())
    }

    /// Finds the interface of a kind that this program itself offers.
    pub fn own_interface<T>(&self, kind: &Guid) -> Option<*mut T> {
        self.interface(self.program, kind)
    }

    /// Everything that offers an interface of a kind.
    pub fn all_with_interface(&self, kind: &Guid) -> &[Handle] {
        /// The firmware's number for "search by kind of interface".
        const BY_INTERFACE: i32 = 2;

        let mut count = 0;
        let mut list: *mut Handle = null_mut();
        // SAFETY: all pointers are to values that live through the call.
        let status = unsafe {
            (self.boot_services().locate_handle_buffer)(
                BY_INTERFACE,
                kind,
                null(),
                &mut count,
                &mut list,
            )
        };
        if !status.is_success() || list.is_null() {
            return &[];
        }
        // SAFETY: on success the firmware has made a list of that many things and leaves it to us.
        unsafe { core::slice::from_raw_parts(list, count) }
    }

    /// Takes memory for good, and gives its address. Nothing says what is in it.
    pub fn take_pages(&self, count: usize) -> Result<u64, CannotStart> {
        let mut address = 0;
        // SAFETY: `address` lives through the call.
        let status = unsafe {
            (self.boot_services().allocate_pages)(
                AllocateType::ANY_PAGES,
                MemoryType::LOADER_DATA,
                count,
                &mut address,
            )
        };
        match status {
            Status::SUCCESS => Ok(address),
            Status::OUT_OF_RESOURCES => Err(CannotStart::TooLittleMemory),
            _ => Err(CannotStart::FirmwareRefused),
        }
    }

    /// Takes room for the firmware's memory list ("memory map"), with some to spare: taking memory
    /// makes the list longer.
    pub fn take_room_for_memory_map(&self) -> Result<MemoryMap, CannotStart> {
        /// Entries to spare.
        const SPARE_ENTRIES: usize = 64;

        let mut map = MemoryMap {
            address: 0,
            room: 0,
            size: 0,
            entry_size: 0,
            key: 0,
        };
        // Without any room this fails, but tells how much is needed.
        if self.fill_memory_map(&mut map) != Status::BUFFER_TOO_SMALL {
            return Err(CannotStart::FirmwareRefused);
        }
        let pages = (map.size + SPARE_ENTRIES * map.entry_size).div_ceil(PAGE_SIZE);
        map.address = self.take_pages(pages)?;
        map.room = pages * PAGE_SIZE;
        Ok(map)
    }

    /// Reads the firmware's memory list as it is now.
    pub fn read_memory_map(&self, map: &mut MemoryMap) -> Result<(), CannotStart> {
        if self.fill_memory_map(map).is_success() {
            Ok(())
        } else {
            Err(CannotStart::FirmwareRefused)
        }
    }

    /// Asks for the memory list and gives the firmware's plain answer.
    fn fill_memory_map(&self, map: &mut MemoryMap) -> Status {
        let mut version = 0;
        map.size = map.room;
        // SAFETY: `address` and `room` describe memory taken for this list, or no room at all, and
        // the other pointers are to values that live through the call.
        unsafe {
            (self.boot_services().get_memory_map)(
                &mut map.size,
                map.address as *mut MemoryDescriptor,
                &mut map.key,
                &mut map.entry_size,
                &mut version,
            )
        }
    }

    /// Ends the firmware's control of the PC (UEFI's `ExitBootServices` call), and leaves in `map`
    /// the memory list as it is then. After this only its restart call still works.
    pub fn end(&self, map: &mut MemoryMap) -> Result<(), CannotStart> {
        /// The firmware refuses if its memory list has changed since it was read, which its own
        /// work in between can cause. Then the list is read once more.
        const TRIES: usize = 3;

        for _ in 0..TRIES {
            self.read_memory_map(map)?;
            // SAFETY: from here on nothing uses the firmware, except that an attempt that fails is
            // followed by another one, which the firmware allows.
            let status =
                unsafe { (self.boot_services().exit_boot_services)(self.program, map.key) };
            if status.is_success() {
                return Ok(());
            }
        }
        Err(CannotStart::FirmwareRefused)
    }

    /// Waits for one thousandth of a second, or a little longer. Tells whether the firmware did.
    pub fn wait_a_millisecond(&self) -> bool {
        // SAFETY: the call only waits. It takes millionths of a second.
        unsafe { (self.boot_services().stall)(1000) }.is_success()
    }

    /// The address of a table the firmware keeps for whoever starts the PC ("configuration
    /// table"), such as the one that describes its hardware.
    pub fn table(&self, kind: &Guid) -> Option<u64> {
        // SAFETY: `new` was given the firmware's real table.
        let (list, count) = unsafe {
            let system = &*self.system_table;
            (
                system.configuration_table,
                system.number_of_configuration_table_entries,
            )
        };
        if list.is_null() {
            return None;
        }
        // SAFETY: the firmware says that there are this many entries here.
        let list: &[ConfigurationTable] = unsafe { core::slice::from_raw_parts(list, count) };
        let entry = list.iter().find(|entry| entry.vendor_guid == *kind)?;
        (!entry.vendor_table.is_null()).then_some(entry.vendor_table as u64)
    }

    /// Address of the firmware's call that restarts the PC or switches it off (`ResetSystem`).
    pub fn reset_system_address(&self) -> u64 {
        // SAFETY: `new` was given the firmware's real table, and this part of it stays in place.
        let reset_system = unsafe { (*(*self.system_table).runtime_services).reset_system };
        reset_system as usize as u64
    }

    /// Shows a message in the firmware's own text, for a PC with no screen minos can draw on.
    pub fn print_message(&self, problem: CannotStart) {
        /// The firmware's number for white letters on black.
        const WHITE_ON_BLACK: usize = 0x0f;

        // SAFETY: `new` was given the firmware's real table.
        let output = unsafe { (*self.system_table).stdout };
        if output.is_null() {
            return;
        }
        // SAFETY: the firmware's own text output, checked above, used as its rules say. If a call
        // fails there is no other way left to say so.
        unsafe {
            let _ = ((*output).set_attribute)(output, WHITE_ON_BLACK);
            let _ = ((*output).clear_screen)(output);
            let _ = ((*output).enable_cursor)(output, false.into());
        }
        let lines = [CannotStart::TITLE, "", problem.reason(), ""];
        for line in lines.iter().chain(problem.what_to_do()) {
            for character in line.bytes().chain(*b"\r\n") {
                let ending_in_zero = [u16::from(character), 0];
                // SAFETY: as above; the text lives through the call and ends in a zero.
                unsafe {
                    let _ = ((*output).output_string)(output, ending_in_zero.as_ptr());
                }
            }
        }
    }
}

/// The firmware's list of the PC's memory ("UEFI memory map").
pub struct MemoryMap {
    /// Where the list is.
    address: u64,
    /// How many bytes there is room for.
    room: usize,
    /// How many bytes are filled.
    size: usize,
    /// Bytes from one entry to the next. Newer firmware may use longer entries than we know.
    entry_size: usize,
    /// The firmware's number for this state of the list ("map key").
    key: usize,
}

impl MemoryMap {
    /// Its entries, in the order the firmware gives them.
    pub fn entries(&self) -> impl Iterator<Item = MemoryDescriptor> {
        (0..self.size / self.entry_size).map(|index| {
            let entry = self.address as usize + index * self.entry_size;
            // SAFETY: the firmware filled `size` bytes with entries this far apart.
            unsafe { (entry as *const MemoryDescriptor).read() }
        })
    }
}
