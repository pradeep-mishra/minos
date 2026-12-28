//! Checks that the kernel file is whole before anything in it is used, and says what it holds.
//!
//! The kernel is a standard ELF file. It starts with a header, which says where two tables are. One
//! lists the segments: which bytes of the file belong at which address in memory. Its entries are
//! called "program headers", and those of the other "section headers". That other table, the
//! section table, is of no use here, but the linker writes it last. So where it ends is where the
//! file must end, and a file that was cut short is noticed, wherever the cut is.

use crate::handover::{KERNEL_END_ADDRESS, KERNEL_LOWEST_ADDRESS, PAGE_SIZE};
use KernelFileProblem::{CutShort, Damaged};

/// The length of the header at the start of the file.
const HEADER_LENGTH: usize = 64;
/// The length of one entry in the table of segments.
const SEGMENT_ENTRY_LENGTH: usize = 56;

/// How the header of a kernel file must start: the mark of every ELF file ("magic number"), then 2
/// for 64-bit numbers, 1 for the lowest byte first ("little-endian"), and 1 for the only version
/// there is.
const MARK: [u8; 7] = *b"\x7fELF\x02\x01\x01";
/// The header's word for a program that runs at one fixed address: `ET_EXEC`.
const FIXED_ADDRESS_PROGRAM: u16 = 2;
/// The header's word for a 64-bit Intel/AMD processor: `EM_X86_64`.
const INTEL_AMD_64_BIT: u16 = 62;

/// The kind of entry in the table of segments that belongs in memory: `PT_LOAD`. Others are notes
/// for tools.
const LOADED: u32 = 1;
/// Set in an entry's flags when the segment is code the processor may run: `PF_X`.
const RUNNABLE: u32 = 1;
/// Set in an entry's flags when the kernel may write to the segment: `PF_W`.
const WRITABLE: u32 = 2;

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
    contents: &'a [u8],
    /// Its table of segments.
    segment_table: &'a [u8],
    /// The address of the kernel's first instruction ("entry point").
    entry_address: u64,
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
    /// Whether it is code the processor may run. Never together with `writable`.
    pub runnable: bool,
}

/// Checks a kernel file to its last byte. When it says yes, every segment and the entry address
/// keep the promises written at [`Segment`] and [`KernelFile::entry_address`].
pub fn check(contents: &[u8]) -> Result<KernelFile<'_>, KernelFileProblem> {
    let header = contents.get(..HEADER_LENGTH).ok_or(CutShort)?;
    if !header.starts_with(&MARK)
        || number_16(header, 16) != FIXED_ADDRESS_PROGRAM
        || number_16(header, 18) != INTEL_AMD_64_BIT
    {
        return Err(Damaged);
    }

    // The section table ends the file, so all of it must be there.
    table(contents, number_64(header, 40), header, 58)?;
    let segment_table = table(contents, number_64(header, 32), header, 54)?;
    if usize::from(number_16(header, 54)) != SEGMENT_ENTRY_LENGTH {
        return Err(Damaged);
    }

    let kernel = KernelFile {
        contents,
        segment_table,
        entry_address: number_64(header, 24),
    };
    kernel.check_segments()?;
    Ok(kernel)
}

impl<'a> KernelFile<'a> {
    /// The address of the kernel's first instruction, always inside a runnable segment.
    pub fn entry_address(&self) -> u64 {
        self.entry_address
    }

    /// The parts to put in memory, lowest address first.
    pub fn segments(&self) -> impl Iterator<Item = Segment<'a>> {
        // Every entry was read once without a problem when the file was checked.
        self.read_segments().filter_map(Result::ok)
    }

    /// Reads the table of segments, leaving out entries that take no memory.
    fn read_segments(&self) -> impl Iterator<Item = Result<Segment<'a>, KernelFileProblem>> {
        let contents = self.contents;
        self.segment_table
            .as_chunks::<SEGMENT_ENTRY_LENGTH>()
            .0
            .iter()
            .filter(|entry| number_32(*entry, 0) == LOADED && number_64(*entry, 40) > 0)
            .map(move |entry| {
                let flags = number_32(entry, 4);
                Ok(Segment {
                    address: number_64(entry, 16),
                    contents: part(contents, number_64(entry, 8), number_64(entry, 32))?,
                    memory_size: number_64(entry, 40),
                    writable: flags & WRITABLE != 0,
                    runnable: flags & RUNNABLE != 0,
                })
            })
    }

    /// Checks that the segments fit the kernel's space in memory, in order and without touching,
    /// and that the kernel's first instruction is in one that can be run.
    fn check_segments(&self) -> Result<(), KernelFileProblem> {
        let mut first_free_address = KERNEL_LOWEST_ADDRESS;
        let mut entry_is_runnable = false;
        for segment in self.read_segments() {
            let segment = segment?;
            let length = segment.contents.len() as u64;
            let end = segment
                .address
                .checked_add(segment.memory_size)
                .ok_or(Damaged)?;
            if !segment.address.is_multiple_of(PAGE_SIZE)
                || segment.address < first_free_address
                || end > KERNEL_END_ADDRESS
                || segment.memory_size < length
                || (segment.writable && segment.runnable)
            {
                return Err(Damaged);
            }
            first_free_address = end.next_multiple_of(PAGE_SIZE);
            entry_is_runnable |= segment.runnable
                && (segment.address..segment.address + length).contains(&self.entry_address);
        }
        if entry_is_runnable {
            Ok(())
        } else {
            Err(Damaged)
        }
    }
}

/// Finds a table in the file. The header gives where it starts, and at `sizes_at` the length of one
/// entry followed by how many there are.
fn table<'a>(
    contents: &'a [u8],
    start: u64,
    header: &[u8],
    sizes_at: usize,
) -> Result<&'a [u8], KernelFileProblem> {
    let entry_length = u64::from(number_16(header, sizes_at));
    let count = u64::from(number_16(header, sizes_at + 2));
    if start < HEADER_LENGTH as u64 || entry_length * count == 0 {
        return Err(Damaged);
    }
    part(contents, start, entry_length * count)
}

/// A part of the file. It is cut short if the part is not all there.
fn part(contents: &[u8], start: u64, length: u64) -> Result<&[u8], KernelFileProblem> {
    let end = start.checked_add(length).ok_or(Damaged)?;
    let (Ok(start), Ok(end)) = (usize::try_from(start), usize::try_from(end)) else {
        return Err(Damaged);
    };
    contents.get(start..end).ok_or(CutShort)
}

/// Reads a 16-bit number, which must lie inside `bytes`.
fn number_16(bytes: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([bytes[at], bytes[at + 1]])
}

/// Reads a 32-bit number, which must lie inside `bytes`.
fn number_32(bytes: &[u8], at: usize) -> u32 {
    u32::from(number_16(bytes, at)) | u32::from(number_16(bytes, at + 2)) << 16
}

/// Reads a 64-bit number, which must lie inside `bytes`.
fn number_64(bytes: &[u8], at: usize) -> u64 {
    u64::from(number_32(bytes, at)) | u64::from(number_32(bytes, at + 4)) << 32
}
