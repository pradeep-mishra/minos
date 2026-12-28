"""Pictures of the emulated screen: taking apart the simple PPM format the emulator writes, and
writing PNG files, which any program can show."""

import struct
import zlib
from dataclasses import dataclass


@dataclass(frozen=True)
class Picture:
    """A picture, three bytes per pixel: red, green, blue."""

    width: int
    height: int
    pixels: bytes

    @staticmethod
    def from_ppm(contents):
        """Reads a PPM file: a few words of heading, then the pixels."""
        mark, width, height, brightest, pixels = contents.split(maxsplit=4)
        # Only one byte of space ends the heading; `split` may have eaten dark pixels after it.
        width, height = int(width), int(height)
        pixels = contents[len(contents) - width * height * 3 :]
        assert mark == b"P6" and brightest == b"255"
        return Picture(width, height, pixels)

    def pixel(self, column, row):
        """The colour of one pixel, as three bytes."""
        start = (row * self.width + column) * 3
        return self.pixels[start : start + 3]

    def row_part(self, row, left, right):
        """The pixels of one row from column `left` up to, not including, `right`."""
        start = row * self.width * 3
        return self.pixels[start + left * 3 : start + right * 3]

    def to_png(self):
        """The same picture as the contents of a PNG file."""

        def part(name, contents):
            """One part of the file: its length, its name, what is in it, and a checksum."""
            checksum = zlib.crc32(name + contents)
            return struct.pack(">I", len(contents)) + name + contents + struct.pack(">I", checksum)

        heading = struct.pack(">IIBBBBB", self.width, self.height, 8, 2, 0, 0, 0)
        # Each row starts with a 0, which says that its pixels follow as they are.
        rows = b"".join(
            b"\0" + self.row_part(row, 0, self.width) for row in range(self.height)
        )
        return (
            b"\x89PNG\r\n\x1a\n"
            + part(b"IHDR", heading)
            + part(b"IDAT", zlib.compress(rows, 1))
            + part(b"IEND", b"")
        )
