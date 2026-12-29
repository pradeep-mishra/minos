//! Writes the USB image: the exact bytes that go on a stick, from its first to its last.
//!
//! A disk is a row of numbered 512-byte sectors. This is what goes in them:
//!
//! ```text
//! sector 0         the partition table (MBR): "one partition, from sector 2048 on"
//! sector 2048      the start of that partition, a FAT32 file system:
//!   + 0              its description (boot sector, with the BPB): how big everything is
//!   + 1              a hint about free space (FSInfo)
//!   + 6              a second copy of the two above
//!   + 32             the file allocation table (FAT), then a second copy of it
//!   after those      the data: folders and files, cut into clusters
//! ```
//!
//! A cluster is the unit in which FAT32 gives out room; here it is one sector. The table has one
//! number for each cluster: the number of the next cluster of the same file, or "this is the last"
//! ("end of chain").
//!
//! BPB is short for "BIOS parameter block". A partition that UEFI firmware starts programs from is
//! called an "EFI system partition" (ESP).

/// Bytes in a sector.
const SECTOR_SIZE: usize = 512;
/// Sectors in the whole image: 41 MB. FAT32 needs at least 65,525 clusters, which is about 34 MB
/// with its tables; this is a round size safely above that.
const IMAGE_SECTORS: usize = 41 * 1024 * 1024 / SECTOR_SIZE;
/// Where the partition starts: after 1 MB, as is usual, which suits every kind of stick.
const PARTITION_START: usize = 2048;
/// Sectors in the partition: all the rest.
const PARTITION_SECTORS: usize = IMAGE_SECTORS - PARTITION_START;
/// Sectors at the start of the partition, before the first table.
const RESERVED_SECTORS: usize = 32;
/// Copies of the file allocation table.
const TABLE_COPIES: usize = 2;
/// Bytes in one entry of the table.
const TABLE_ENTRY_SIZE: usize = 4;
/// Sectors in one copy of the table: enough for an entry for every sector of the partition.
const TABLE_SECTORS: usize = (PARTITION_SECTORS * TABLE_ENTRY_SIZE).div_ceil(SECTOR_SIZE);
/// The first cluster's number. FAT32 counts from 2; entries 0 and 1 of the table are special.
const FIRST_CLUSTER: usize = 2;
/// Clusters there is room for.
const CLUSTERS: usize = PARTITION_SECTORS - RESERVED_SECTORS - TABLE_COPIES * TABLE_SECTORS;
/// The table entry of a file's last cluster.
const LAST_IN_FILE: u32 = 0x0fff_ffff;

/// Bytes in a folder's entry for one file ("directory entry").
const FOLDER_ENTRY_SIZE: usize = 32;
/// Marks a folder entry as a folder.
const IS_FOLDER: u8 = 0x10;
/// Marks a folder entry as an ordinary file.
const IS_FILE: u8 = 0x20;
/// Marks the entry in the first folder that holds the name of the whole file system.
const IS_VOLUME_NAME: u8 = 0x08;
/// 1 January 1980, the earliest date FAT can hold. Always the same one, so that the time of the
/// build does not get into the file system. Two images built from the same source still differ in a
/// few bytes: the linker writes the time into the bootloader.
const FILE_DATE: u16 = 1 << 5 | 1;

/// A fixed number that tells this file system from others ("volume ID").
const VOLUME_NUMBER: u32 = 0x6d69_6e6f;
/// The name of the file system ("volume label"), filled up with spaces.
const VOLUME_NAME: &[u8; 11] = b"MINOS      ";
/// The last two bytes of every sector a PC might start from ("boot signature").
const START_SECTOR_MARK: [u8; 2] = [0x55, 0xaa];

/// FAT32 may only be called that from this many clusters on; with fewer, firmware would read the
/// tables wrongly.
const _: () = assert!(CLUSTERS >= 65_525);

/// Makes the whole image.
///
/// The bootloader gets the one path at which every UEFI firmware looks for a program to start on a
/// USB stick: `\EFI\BOOT\BOOTX64.EFI`. The kernel stands in the first folder ("root directory").
pub fn image_with(bootloader: &[u8], kernel: &[u8]) -> Result<Vec<u8>, String> {
    let mut image = Image::new();
    let bootloader = image.add_file(bootloader, "bootloader")?;
    let kernel = image.add_file(kernel, "kernel")?;

    // Each folder is written before the one it is in, but needs to know both, so the clusters are
    // given out first.
    let first_folder = image.take_clusters(1)?;
    let efi_folder = image.take_clusters(1)?;
    let boot_folder = image.take_clusters(1)?;
    image.write_folder(
        boot_folder,
        &[
            Entry::folder(b".          ", boot_folder),
            Entry::folder(b"..         ", efi_folder),
            Entry {
                name: b"BOOTX64 EFI",
                kind: IS_FILE,
                place: bootloader,
            },
        ],
    );
    image.write_folder(
        efi_folder,
        &[
            Entry::folder(b".          ", efi_folder),
            // FAT32 writes the first folder as cluster 0 here, wherever it really is.
            Entry::folder(b"..         ", 0),
            Entry::folder(b"BOOT       ", boot_folder),
        ],
    );
    image.write_folder(
        first_folder,
        &[
            Entry {
                name: VOLUME_NAME,
                kind: IS_VOLUME_NAME,
                place: Place::NOTHING,
            },
            Entry::folder(b"EFI        ", efi_folder),
            Entry {
                name: b"KERNEL  ELF",
                kind: IS_FILE,
                place: kernel,
            },
        ],
    );

    image.write_partition_table();
    image.write_file_system_description(first_folder);
    image.copy_table();
    Ok(image.bytes)
}

/// Where a file's contents are.
#[derive(Clone, Copy)]
struct Place {
    /// Its first cluster.
    first_cluster: usize,
    /// Its length in bytes; FAT gives 0 for folders.
    length: u32,
}

impl Place {
    /// The place of something without contents.
    const NOTHING: Place = Place {
        first_cluster: 0,
        length: 0,
    };
}

/// A folder's entry for one file or folder.
struct Entry {
    /// Eight characters of name and three of extension, filled up with spaces ("8.3 name").
    name: &'static [u8; 11],
    /// What it is.
    kind: u8,
    /// Where its contents are.
    place: Place,
}

impl Entry {
    /// An entry for a folder.
    fn folder(name: &'static [u8; 11], first_cluster: usize) -> Entry {
        Entry {
            name,
            kind: IS_FOLDER,
            place: Place {
                first_cluster,
                length: 0,
            },
        }
    }

    /// The entry as it stands on the disk.
    fn to_bytes(&self) -> [u8; FOLDER_ENTRY_SIZE] {
        let mut bytes = [0; FOLDER_ENTRY_SIZE];
        let cluster = (self.place.first_cluster as u32).to_le_bytes();
        put(&mut bytes, 0, self.name);
        put(&mut bytes, 11, &[self.kind]);
        put(&mut bytes, 16, &FILE_DATE.to_le_bytes()); // made
        put(&mut bytes, 18, &FILE_DATE.to_le_bytes()); // last read
        put(&mut bytes, 20, &cluster[2..]);
        put(&mut bytes, 24, &FILE_DATE.to_le_bytes()); // last changed
        put(&mut bytes, 26, &cluster[..2]);
        put(&mut bytes, 28, &self.place.length.to_le_bytes());
        bytes
    }
}

/// The image while it is being filled.
struct Image {
    /// All its bytes.
    bytes: Vec<u8>,
    /// The next cluster nobody has yet.
    next_cluster: usize,
}

impl Image {
    /// An image with nothing in it but the table's two special entries.
    fn new() -> Image {
        let mut image = Image {
            bytes: vec![0; IMAGE_SECTORS * SECTOR_SIZE],
            next_cluster: FIRST_CLUSTER,
        };
        // Entry 0 repeats the kind of disk (0xf8, "not a floppy"), entry 1 says all is in order.
        image.write_table_entry(0, 0x0fff_fff8);
        image.write_table_entry(1, LAST_IN_FILE);
        image
    }

    /// Puts bytes at a place in the partition.
    fn write(&mut self, sector: usize, offset: usize, bytes: &[u8]) {
        put(
            &mut self.bytes,
            (PARTITION_START + sector) * SECTOR_SIZE + offset,
            bytes,
        );
    }

    /// Sets one entry of the first copy of the table.
    fn write_table_entry(&mut self, cluster: usize, value: u32) {
        self.write(
            RESERVED_SECTORS,
            cluster * TABLE_ENTRY_SIZE,
            &value.to_le_bytes(),
        );
    }

    /// Gives out clusters that follow each other, links them in the table, and tells the first.
    fn take_clusters(&mut self, count: usize) -> Result<usize, String> {
        let first = self.next_cluster;
        let last = first + count - 1;
        if last >= FIRST_CLUSTER + CLUSTERS {
            return Err("The programs do not fit in the image.".to_string());
        }
        for cluster in first..last {
            self.write_table_entry(cluster, cluster as u32 + 1);
        }
        self.write_table_entry(last, LAST_IN_FILE);
        self.next_cluster = last + 1;
        Ok(first)
    }

    /// Puts contents into the cluster given and those after it.
    fn write_clusters(&mut self, first_cluster: usize, contents: &[u8]) {
        let data_start = RESERVED_SECTORS + TABLE_COPIES * TABLE_SECTORS;
        self.write(data_start + first_cluster - FIRST_CLUSTER, 0, contents);
    }

    /// Adds a file's contents. `what` names it if something is wrong with it.
    fn add_file(&mut self, contents: &[u8], what: &str) -> Result<Place, String> {
        if contents.is_empty() {
            return Err(format!("The {what} came out empty."));
        }
        let length =
            u32::try_from(contents.len()).map_err(|_| format!("The {what} is too big."))?;
        let first_cluster = self.take_clusters(contents.len().div_ceil(SECTOR_SIZE))?;
        self.write_clusters(first_cluster, contents);
        Ok(Place {
            first_cluster,
            length,
        })
    }

    /// Writes a folder's entries. All of minos's folders fit in one cluster.
    fn write_folder(&mut self, cluster: usize, entries: &[Entry]) {
        let bytes: Vec<u8> = entries.iter().flat_map(Entry::to_bytes).collect();
        self.write_clusters(cluster, &bytes);
    }

    /// Writes the partition table, in the disk's first sector.
    fn write_partition_table(&mut self) {
        let mut entry = [0; 16];
        put(&mut entry, 1, &[0xfe, 0xff, 0xff]); // its start in an old form nobody uses now (CHS)
        put(&mut entry, 4, &[0xef]); // its kind: a partition UEFI firmware starts from
        put(&mut entry, 5, &[0xfe, 0xff, 0xff]); // its end in that old form
        put(&mut entry, 8, &(PARTITION_START as u32).to_le_bytes());
        put(&mut entry, 12, &(PARTITION_SECTORS as u32).to_le_bytes());
        put(&mut self.bytes, 440, &VOLUME_NUMBER.to_le_bytes());
        put(&mut self.bytes, 446, &entry);
        put(&mut self.bytes, SECTOR_SIZE - 2, &START_SECTOR_MARK);
    }

    /// Writes the description of the file system and the hint about free space, twice each.
    fn write_file_system_description(&mut self, first_folder: usize) {
        const HINT_SECTOR: usize = 1;
        const SECOND_COPY: usize = 6;

        let mut description = [0; SECTOR_SIZE];
        put(&mut description, 0, &[0xeb, 0x58, 0x90]); // a jump over this table, for old PCs
        put(&mut description, 3, b"MINOS   "); // who made it
        put(&mut description, 11, &(SECTOR_SIZE as u16).to_le_bytes());
        put(&mut description, 13, &[1]); // sectors in a cluster
        put(
            &mut description,
            14,
            &(RESERVED_SECTORS as u16).to_le_bytes(),
        );
        put(&mut description, 16, &[TABLE_COPIES as u8]);
        put(&mut description, 21, &[0xf8]); // not a floppy
        put(&mut description, 24, &63_u16.to_le_bytes()); // sectors in a track, as was usual
        put(&mut description, 26, &255_u16.to_le_bytes()); // heads, as was usual
        put(
            &mut description,
            28,
            &(PARTITION_START as u32).to_le_bytes(),
        );
        put(
            &mut description,
            32,
            &(PARTITION_SECTORS as u32).to_le_bytes(),
        );
        put(&mut description, 36, &(TABLE_SECTORS as u32).to_le_bytes());
        put(&mut description, 44, &(first_folder as u32).to_le_bytes());
        put(&mut description, 48, &(HINT_SECTOR as u16).to_le_bytes());
        put(&mut description, 50, &(SECOND_COPY as u16).to_le_bytes());
        put(&mut description, 64, &[0x80, 0, 0x29]); // a fixed disk; a number and a name follow
        put(&mut description, 67, &VOLUME_NUMBER.to_le_bytes());
        put(&mut description, 71, VOLUME_NAME);
        put(&mut description, 82, b"FAT32   ");
        put(&mut description, SECTOR_SIZE - 2, &START_SECTOR_MARK);

        let clusters_left = FIRST_CLUSTER + CLUSTERS - self.next_cluster;
        let mut hint = [0; SECTOR_SIZE];
        put(&mut hint, 0, b"RRaA");
        put(&mut hint, 484, b"rrAa");
        put(&mut hint, 488, &(clusters_left as u32).to_le_bytes());
        put(&mut hint, 492, &(self.next_cluster as u32).to_le_bytes());
        put(&mut hint, SECTOR_SIZE - 2, &START_SECTOR_MARK);

        for copy in [0, SECOND_COPY] {
            self.write(copy, 0, &description);
            self.write(copy + HINT_SECTOR, 0, &hint);
        }
    }

    /// Makes the second copy of the table, once the first is complete.
    fn copy_table(&mut self) {
        let start = (PARTITION_START + RESERVED_SECTORS) * SECTOR_SIZE;
        let length = TABLE_SECTORS * SECTOR_SIZE;
        self.bytes
            .copy_within(start..start + length, start + length);
    }
}

/// Puts `part` into `whole` at a place.
fn put(whole: &mut [u8], place: usize, part: &[u8]) {
    whole[place..place + part.len()].copy_from_slice(part);
}
