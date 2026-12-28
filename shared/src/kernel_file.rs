//! Checks that the kernel file is whole before anything in it is used, and says what it holds.
//!
//! The kernel is a standard ELF file. ELF says where its last table ends, which is how a file that
//! was cut short is noticed, wherever the cut is.

/// Why a kernel file cannot be used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KernelFileProblem {
    /// It ends before the length ELF gives, or is too short to give one.
    CutShort,
    /// It is long enough, but not a kernel file minos can use.
    Damaged,
}

/// A kernel file that has passed every check.
#[derive(Clone, Copy, Debug)]
pub struct KernelFile<'a> {
    /// The whole file.
    #[expect(dead_code, reason = "part B reads the segments from it")]
    contents: &'a [u8],
}

/// A part of the kernel that belongs in memory as one piece.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Segment<'a> {
    /// The address the kernel expects it at: a multiple of the page size, inside the space
    /// [`crate::handover`] keeps for the kernel. No two segments share a page.
    pub address: u64,
    /// The bytes to put there.
    pub contents: &'a [u8],
    /// How much memory it takes, never less than `contents`. The rest is filled with zeros.
    pub memory_size: u64,
    /// Whether the kernel may write to it.
    pub writable: bool,
    /// Whether it is code the processor may run.
    pub runnable: bool,
}

/// Checks a kernel file to its last byte. When it says yes, every segment and the entry address
/// keep the promises written at [`Segment`] and [`KernelFile::entry_address`].
pub fn check(_contents: &[u8]) -> Result<KernelFile<'_>, KernelFileProblem> {
    todo!("part B")
}

impl<'a> KernelFile<'a> {
    /// The address of the kernel's first instruction, always inside a runnable segment.
    pub fn entry_address(&self) -> u64 {
        todo!("part B")
    }

    /// The parts to put in memory, lowest address first.
    pub fn segments(&self) -> impl Iterator<Item = Segment<'a>> {
        core::iter::from_fn(|| todo!("part B"))
    }
}
