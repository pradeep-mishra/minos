//! The lists in memory through which minos and a USB controller give each other work ("rings").
//!
//! In the list of orders minos writes and the controller reads, and the same goes for the list of
//! each channel of a device. In the list of news the controller writes and minos reads. Nobody ever
//! says how far he has written. Instead each entry has a turn bit ("cycle bit"): it counts once the
//! bit has the value of this round through the list, and that value changes each time around. So the
//! one who writes must fill in everything else first and the turn bit last (4.9.2).
//!
//! All this memory is shared: the controller reads and writes it whenever it likes ("direct memory
//! access", DMA). So every access here is a single, real one ("volatile"), which the compiler can
//! neither leave out nor move.

use core::sync::atomic::{Ordering, fence};

use shared::handover::PAGE_SIZE;
use shared::usb::NotPossible;
use shared::usb::entries::{ENTRY_SIZE, Entry, TURN};

use crate::memory::Memory;

/// Takes whole pages for minos and a controller to share, filled with zeros, and gives their
/// address. `knows_all_memory` says whether the controller understands addresses above 4 GB
/// ("AC64", 5.3.6).
pub fn take_pages(
    memory: &mut Memory,
    count: usize,
    knows_all_memory: bool,
) -> Result<u64, NotPossible> {
    /// The first address that takes more than 4 bytes.
    const FOUR_GIGABYTES: u64 = 1 << 32;

    let empty_page = [0u8; PAGE_SIZE as usize];
    let pages = memory
        .take(count, empty_page)
        .ok_or(NotPossible::NoMemory)?;
    // Memory is reachable at its real address, and that is the one the controller needs.
    let address = pages.as_mut_ptr() as u64;
    let end = address + count as u64 * PAGE_SIZE;
    if end > FOUR_GIGABYTES && !knows_all_memory {
        return Err(NotPossible::MemoryOutOfReach);
    }
    Ok(address)
}

/// Writes numbers side by side into shared memory.
pub fn write_numbers(address: u64, numbers: &[u32]) {
    for (index, &number) in numbers.iter().enumerate() {
        // SAFETY: every address handed around in `usb` comes from `take_pages`, and every caller
        // stays inside the pages it took. minos itself keeps nothing else there.
        unsafe { (address as *mut u32).add(index).write_volatile(number) };
    }
}

/// Reads a few numbers standing side by side in shared memory.
pub fn read_numbers<const COUNT: usize>(address: u64) -> [u32; COUNT] {
    // SAFETY: as in `write_numbers`.
    core::array::from_fn(|index| unsafe { (address as *const u32).add(index).read_volatile() })
}

/// Writes an address into shared memory.
pub fn write_address(place: u64, address: u64) {
    write_numbers(place, &[address as u32, (address >> 32) as u32]);
}

/// Fills a page of shared memory with zeros.
pub fn empty_page(address: u64) {
    for offset in (0..PAGE_SIZE).step_by(4) {
        write_numbers(address + offset, &[0]);
    }
}

/// Bytes the device or minos has put into shared memory.
///
/// # Safety
///
/// The controller must have been told of this memory and be done with it: until the result is no
/// longer used, nothing may be handed to it that lets it write there again.
pub unsafe fn bytes<'a>(address: u64, count: usize) -> &'a [u8] {
    // SAFETY: the memory comes from `take_pages`, and the caller promises that it is still.
    unsafe { core::slice::from_raw_parts(address as *const u8, count) }
}

/// How many entries a list has before the one that leads back to its start. A multiple of the
/// number of reports a keyboard has waiting, so that each place always has the same report. With
/// the last one a list still fits into a page.
pub const LIST_LENGTH: usize = 240;

/// A list minos writes: of orders, or of what a device's channel is to do.
#[derive(Clone, Copy)]
pub struct WorkList {
    /// Where it starts: a page of its own.
    start: u64,
    /// The place of the next entry.
    next: usize,
    /// The turn bit of this round.
    turn: u32,
}

impl WorkList {
    /// Begins a list on a page that no controller is reading. Whatever was in it is gone.
    pub fn begin(page: u64) -> WorkList {
        empty_page(page);
        WorkList {
            start: page,
            next: 0,
            turn: TURN,
        }
    }

    /// Where the list starts, which is where a controller begins to read it, with turn 1.
    pub fn start(&self) -> u64 {
        self.start
    }

    /// The place of the entry that will be added next.
    pub fn next(&self) -> usize {
        self.next
    }

    /// The address of the entry at a place.
    pub fn address(&self, place: usize) -> u64 {
        self.start + (place * ENTRY_SIZE) as u64
    }

    /// The place of the entry at an address, if there can be one.
    pub fn place(&self, address: u64) -> Option<usize> {
        let distance = usize::try_from(address.checked_sub(self.start)?).ok()?;
        let place = distance / ENTRY_SIZE;
        (distance.is_multiple_of(ENTRY_SIZE) && place < LIST_LENGTH).then_some(place)
    }

    /// Adds one entry and gives its address.
    pub fn add(&mut self, entry: Entry) -> u64 {
        let (place, turn) = self.move_on();
        self.write(place, entry, turn);
        self.address(place)
    }

    /// Adds entries that belong together, and gives the address of each. The first gets its turn
    /// bit last, so the controller sees all of them or none.
    pub fn add_together<const COUNT: usize>(&mut self, entries: [Entry; COUNT]) -> [u64; COUNT] {
        let places = entries.map(|_| self.move_on());
        for (entry, (place, turn)) in entries.into_iter().zip(places).rev() {
            self.write(place, entry, turn);
        }
        places.map(|(place, _)| self.address(place))
    }

    /// Gives the next place and its turn bit, and moves on. After the last place the entry that
    /// leads back is written, and the next round begins.
    fn move_on(&mut self) -> (usize, u32) {
        let now = (self.next, self.turn);
        self.next += 1;
        if self.next == LIST_LENGTH {
            self.write(LIST_LENGTH, Entry::link(self.start), self.turn);
            self.next = 0;
            self.turn ^= TURN;
        }
        now
    }

    /// Writes an entry, its last number with the turn bit after everything else.
    fn write(&self, place: usize, Entry([first, second, third, last]): Entry, turn: u32) {
        let address = self.address(place);
        write_numbers(address, &[first, second, third]);
        fence(Ordering::SeqCst);
        write_numbers(address + 12, &[last | turn]);
    }
}

/// How many entries the list of news has: a whole page of them.
pub const NEWS_LENGTH: usize = PAGE_SIZE as usize / ENTRY_SIZE;

/// The list the controller writes ("event ring"). It has no entry that leads back: both sides know
/// its length (4.9.4).
pub struct NewsList {
    /// Where it starts.
    start: u64,
    /// The place of the next entry to read.
    next: usize,
    /// The turn bit of this round.
    turn: u32,
}

impl NewsList {
    /// Begins a list on a page that no controller is writing to.
    pub fn begin(page: u64) -> NewsList {
        empty_page(page);
        NewsList {
            start: page,
            next: 0,
            turn: TURN,
        }
    }

    /// The next entry, if the controller has written one.
    pub fn take(&mut self) -> Option<Entry> {
        let address = self.next_address();
        let [last] = read_numbers(address + 12);
        if last & TURN != self.turn {
            return None;
        }
        // The rest is only complete once the turn bit has been seen.
        fence(Ordering::SeqCst);
        let [first, second, third] = read_numbers(address);
        self.next += 1;
        if self.next == NEWS_LENGTH {
            self.next = 0;
            self.turn ^= TURN;
        }
        Some(Entry([first, second, third, last]))
    }

    /// The address of the next entry to read.
    pub fn next_address(&self) -> u64 {
        self.start + (self.next * ENTRY_SIZE) as u64
    }
}
