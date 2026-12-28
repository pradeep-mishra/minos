"""The letters, from the font maker's own files. Never from minos's copy of them: a letter that is
swapped or damaged in minos then matches nothing here, or the wrong character."""

import functools
import hashlib
from pathlib import Path

FONT_FOLDER = Path(__file__).resolve().parent.parent / "font"

CHECKSUMS = {
    (8, 16): "f74bbf03d508791629f3b0ba37926851a7c5cd78f4fc069e7a270447d82c48dd",
    (12, 24): "c7c604cd669ae881427e633d790592bc4fd07b16044464b64c54f254397684a2",
    (16, 32): "9a197bb44ec9f11a41f2ffbfc4f5814bf1dd3fa6e4f656db9537d2e540e9ffa0",
    (32, 64): "81b3bcade92cbf71208e7ac587a3d9c1bf57d08fb74c7226a7b9c670cf593c43",
}
"""The SHA-256 of each file of Spleen 2.3.0, by the size of its letters in pixels."""


class WrongFont(Exception):
    """A font file is not the one that was fetched from its maker."""


def check_all_files():
    """Refuses to go on when a font file has changed."""
    for size in CHECKSUMS:
        read_file(size)


def read_file(size):
    """Gives the text of the font file with letters of this size."""
    path = FONT_FOLDER / "spleen-{}x{}.bdf".format(*size)
    contents = path.read_bytes()
    checksum = hashlib.sha256(contents).hexdigest()
    if checksum != CHECKSUMS[size]:
        raise WrongFont(f"{path} is not the font maker's file: its SHA-256 is {checksum}.")
    return contents.decode()


@functools.lru_cache(maxsize=None)
def letters(size):
    """Gives the shape of each character from space to `~`: a list of rows, each a string with `#`
    for a pixel of the letter and `.` for the ground."""
    width, height = size
    shapes = {}
    for entry in read_file(size).split("STARTCHAR")[1:]:
        heading, bitmap = entry.split("BITMAP")
        code = int(heading.split("ENCODING")[1].split()[0])
        if 32 <= code <= 126:
            rows = bitmap.split("ENDCHAR")[0].split()
            assert len(rows) == height
            shapes[chr(code)] = [
                f"{int(row, 16):0{4 * len(row)}b}"[:width].replace("0", ".").replace("1", "#")
                for row in rows
            ]
    assert len(shapes) == 95
    return shapes
