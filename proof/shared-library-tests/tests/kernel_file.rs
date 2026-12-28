//! The check of the kernel file: a whole one is understood, one cut anywhere is called cut short,
//! and one with wrong contents is called damaged. A mistake here would show only a blank screen.

use shared::kernel_file::{KernelFileProblem, Segment, check};

/// Where the kernel's first part belongs.
const LOWEST: u64 = 0xffff_ffff_8000_0000;
/// The kind of a part that is put in memory.
const LOAD: u32 = 1;

/// One entry of the table that says what goes where in memory.
#[derive(Clone, Copy)]
struct Part {
    /// What kind of entry it is.
    kind: u32,
    /// Sum of 1 for runnable, 2 for writable and 4 for readable.
    flags: u32,
    /// Its place in the file.
    offset: u64,
    /// Its address in memory.
    address: u64,
    /// Its length in the file.
    file_size: u64,
    /// Its length in memory.
    memory_size: u64,
}

/// The parts of a small kernel, laid out as the linker does it.
const PARTS: [Part; 4] = [
    Part {
        kind: LOAD,
        flags: 4,
        offset: 0x1000,
        address: LOWEST,
        file_size: 0x20,
        memory_size: 0x20,
    },
    Part {
        kind: LOAD,
        flags: 5,
        offset: 0x2000,
        address: LOWEST + 0x1000,
        file_size: 0x1004,
        memory_size: 0x1004,
    },
    Part {
        kind: LOAD,
        flags: 6,
        offset: 0x4000,
        address: LOWEST + 0x3000,
        file_size: 0x10,
        memory_size: 0x5000,
    },
    // The linker's note about the stack: not a part of the kernel.
    Part {
        kind: 0x6474_e551,
        flags: 6,
        offset: 0,
        address: 0,
        file_size: 0,
        memory_size: 0,
    },
];

/// Builds an ELF file by the book: header, table of parts, contents, then the table of sections,
/// whose end is the end of the file.
fn elf_file(parts: &[Part], entry: u64) -> Vec<u8> {
    let sections_at: u64 = 0x4040;
    let mut file = Vec::new();
    file.extend(b"\x7fELF\x02\x01\x01\0\0\0\0\0\0\0\0\0");
    file.extend(2_u16.to_le_bytes()); // a program that runs at a fixed address
    file.extend(62_u16.to_le_bytes()); // for a 64-bit Intel/AMD processor
    file.extend(1_u32.to_le_bytes());
    file.extend(entry.to_le_bytes());
    file.extend(64_u64.to_le_bytes()); // where the table of parts starts
    file.extend(sections_at.to_le_bytes());
    file.extend(0_u32.to_le_bytes());
    for number in [64, 56, parts.len() as u16, 64, 3, 2] {
        file.extend(number.to_le_bytes());
    }
    for part in parts {
        file.extend(part.kind.to_le_bytes());
        file.extend(part.flags.to_le_bytes());
        for number in [
            part.offset,
            part.address,
            part.address,
            part.file_size,
            part.memory_size,
            0x1000,
        ] {
            file.extend(number.to_le_bytes());
        }
    }
    file.resize(sections_at as usize + 3 * 64, 0xcc);
    file
}

/// The entry address of the small kernel, inside its second part.
const ENTRY: u64 = LOWEST + 0x1010;

#[test]
fn a_whole_file_gives_its_parts_and_its_entry() {
    let file = elf_file(&PARTS, ENTRY);
    let kernel = check(&file).expect("the file is whole");
    assert_eq!(kernel.entry_address(), 0xffff_ffff_8000_1010);
    let segments: Vec<Segment> = kernel.segments().collect();
    assert_eq!(segments.len(), 3);
    assert_eq!(
        segments.iter().map(|part| part.address).collect::<Vec<_>>(),
        [
            0xffff_ffff_8000_0000,
            0xffff_ffff_8000_1000,
            0xffff_ffff_8000_3000
        ]
    );
    assert_eq!(
        segments
            .iter()
            .map(|part| (part.writable, part.runnable))
            .collect::<Vec<_>>(),
        [(false, false), (false, true), (true, false)]
    );
    assert_eq!(segments[1].contents.len(), 0x1004);
    assert_eq!(segments[2].contents, [0xcc; 0x10]);
    assert_eq!(segments[2].memory_size, 0x5000);
}

#[test]
fn a_file_cut_anywhere_is_cut_short() {
    let file = elf_file(&PARTS, ENTRY);
    for length in 0..file.len() {
        assert_eq!(
            check(&file[..length]).err(),
            Some(KernelFileProblem::CutShort),
            "cut after {length} of {} bytes",
            file.len()
        );
    }
}

/// Checks that a kernel with one changed part is called damaged.
fn assert_damaged(what: &str, index: usize, change: impl Fn(&mut Part)) {
    let mut parts = PARTS;
    change(&mut parts[index]);
    let file = elf_file(&parts, ENTRY);
    assert_eq!(
        check(&file).err(),
        Some(KernelFileProblem::Damaged),
        "{what}"
    );
}

#[test]
fn a_file_with_wrong_contents_is_damaged() {
    let file = elf_file(&PARTS, ENTRY);
    // The first bytes, the size of its numbers, their order, its type and its processor.
    for place in [0, 1, 2, 3, 4, 5, 16, 18] {
        let mut changed = file.clone();
        changed[place] ^= 0xff;
        let problem = check(&changed).err();
        assert_eq!(problem, Some(KernelFileProblem::Damaged), "byte {place}");
    }
    let zeros = vec![0; file.len()];
    assert_eq!(check(&zeros).err(), Some(KernelFileProblem::Damaged));

    assert_damaged("starts inside a page", 1, |part| part.address += 0x10);
    assert_damaged("below the kernel's space", 0, |part| part.address = 0);
    assert_damaged("past the kernel's space", 2, |part| {
        part.memory_size = 65 << 20
    });
    assert_damaged("sizes that add up to too much", 2, |part| {
        part.memory_size = u64::MAX
    });
    assert_damaged("less memory than contents", 1, |part| part.memory_size = 1);
    assert_damaged("shares a page", 2, |part| part.address = LOWEST + 0x2000);
    assert_damaged("can be written and run", 1, |part| part.flags = 7);
    assert_damaged("nothing to run", 1, |part| part.flags = 4);

    for entry in [0, LOWEST + 8, LOWEST + 0x2004] {
        let problem = check(&elf_file(&PARTS, entry)).err();
        assert_eq!(problem, Some(KernelFileProblem::Damaged), "entry {entry:x}");
    }
    let no_parts = elf_file(&PARTS[3..], ENTRY);
    assert_eq!(check(&no_parts).err(), Some(KernelFileProblem::Damaged));
}
