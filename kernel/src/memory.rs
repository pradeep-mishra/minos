//! The PC's memory: how much there is, and the one place that hands it out, page by page. Nothing
//! is ever given back, because minos takes memory only at startup.

use shared::handover::MemoryArea;

/// Hands out memory and keeps the account.
pub struct Memory {
    /// All of the PC's memory, as the bootloader found it.
    #[expect(dead_code, reason = "the next step of part A uses it")]
    areas: &'static [MemoryArea],
}

impl Memory {
    /// Starts the account from the bootloader's list.
    pub fn new(areas: &'static [MemoryArea]) -> Memory {
        Memory { areas }
    }

    /// Takes memory for `count` values, each set to `value`, for as long as minos runs. Gives
    /// nothing when there is not enough left in one piece.
    pub fn take<T: Copy>(&mut self, _count: usize, _value: T) -> Option<&'static mut [T]> {
        todo!("part A")
    }

    /// All of the PC's memory, in bytes.
    pub fn total(&self) -> u64 {
        todo!("part A")
    }

    /// The memory nobody has taken yet, in bytes.
    pub fn free(&self) -> u64 {
        todo!("part A")
    }
}
