"""Finds a file inside a USB image, by reading the image the way any FAT32 reader does.

`build-tool/src/image.rs` explains how such an image is laid out, with the usual names of its parts.
"""

import struct
from dataclasses import dataclass

from kit.checks import Failure

SECTOR_SIZE = 512
FOLDER_ENTRY_SIZE = 32


@dataclass(frozen=True)
class FileInImage:
    """Where a file is. minos's image writer puts each file in one piece, sector after sector."""

    entry_offset: int
    """Where in the image its folder entry begins, in bytes. The entry holds the name in its first
    11 bytes and the length in its last 4."""
    first_sector: int
    """The first sector of its contents, counted from the start of the image."""
    length: int
    """Its length in bytes."""

    @property
    def sectors(self):
        """All sectors of its contents."""
        count = -(-self.length // SECTOR_SIZE)
        return range(self.first_sector, self.first_sector + count)


def find_file(image, name):
    """Finds the file with this name, written as in a folder entry: `b"KERNEL  ELF"`."""
    contents = image.read_bytes()
    partition = struct.unpack_from("<I", contents, 446 + 8)[0]
    description = partition * SECTOR_SIZE
    cluster_sectors, reserved, tables = struct.unpack_from("<BHB", contents, description + 13)
    table_sectors = struct.unpack_from("<I", contents, description + 36)[0]
    data = partition + reserved + tables * table_sectors

    entries = []
    place = contents.find(name, data * SECTOR_SIZE)
    while place != -1:
        if place % FOLDER_ENTRY_SIZE == 0:
            entries.append(place)
        place = contents.find(name, place + 1)
    if len(entries) != 1:
        raise Failure(f"The image has {len(entries)} files called {name.decode()}, not one.")
    entry = entries[0]
    upper = struct.unpack_from("<H", contents, entry + 20)[0]
    lower, length = struct.unpack_from("<HI", contents, entry + 26)
    first_sector = data + ((upper << 16 | lower) - 2) * cluster_sectors
    return FileInImage(entry, first_sector, length)
