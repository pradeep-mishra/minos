"""Reads a picture of minos's screen: which letter stands in which cell, and in which colour.

The colours, sizes and places are written down here a second time, not taken from minos's code, so
that a mistake there shows. The reader looks at every pixel. One that is no part of a letter in its
cell fails the check, so a picture that can be read has no stray pixel, no wrong colour and no letter
off its place.
"""

import functools
from dataclasses import dataclass
from typing import List

from kit.checks import Failure
from kit.font import letters

GROUND = bytes.fromhex("3a1311")
"""The ground while minos runs."""
CRASH_GROUND = bytes.fromhex("e6e3da")
"""The light ground when it does not."""

TEXT, TYPED, QUIET, MARK, CRASH_TEXT, CRASH_STRONG = "tTqmxs"
"""What stands for each colour in a row's colours."""

COLOURS = {
    GROUND: {
        TEXT: bytes.fromhex("e6d9c8"),
        TYPED: bytes.fromhex("ffffff"),
        MARK: bytes.fromhex("e8ad4f"),
        QUIET: bytes.fromhex("c9a99a"),
    },
    CRASH_GROUND: {
        CRASH_TEXT: bytes.fromhex("2a1210"),
        CRASH_STRONG: bytes.fromhex("8c1c13"),
    },
}
"""The colours of letters that may stand on each ground."""

LETTER_SIZES = [(32, 64), (16, 32), (12, 24), (8, 16)]
"""Largest first."""

FULL_CURSOR = "\u2588"
"""What is read for a cell with the cursor in it."""
HOLLOW_CURSOR = "\u25af"
"""What is read for a cell with the hollow cursor in it."""

TEXT_COLUMN = 8


class Unreadable(Failure):
    """A place on the screen shows something that is no letter."""


@dataclass(frozen=True)
class Row:
    """A row of text, without the empty cells at its end."""

    words: str
    colours: str
    """For each character, what stands for its colour; a space for an empty cell."""


@dataclass(frozen=True)
class Screen:
    """What stands on the screen, from the first row to the last that is not empty."""

    rows: List[Row]
    ground: bytes
    text_columns: int
    """How many cells a line of text may take."""
    row_count: int
    """How many rows the screen has, empty ones included."""

    def words(self):
        """All rows as text."""
        return "\n".join(row.words for row in self.rows)


@dataclass(frozen=True)
class Grid:
    """Where the cells are on a screen of some size."""

    letter_width: int
    letter_height: int
    row_height: int
    columns: int
    rows: int
    first_letter_top: int


def grid_for(width, height):
    """The grid the design asks for: the largest letters that leave 96 columns and 25 rows."""
    for letter_width, letter_height in LETTER_SIZES:
        row_height = letter_height + letter_height // 8
        columns, rows = width // letter_width, height // row_height - 1
        if columns >= 96 and rows >= 25:
            break
    top = row_height // 2 + letter_height // 16
    return Grid(letter_width, letter_height, row_height, columns, rows, top)


@functools.lru_cache(maxsize=None)
def cell_pixels(letter_size, ground):
    """Every way a cell may look, pixel by pixel, with its character and the colour's name."""
    width, height = letter_size
    looks = {ground * (width * height): (" ", " ")}
    for name, colour in COLOURS[ground].items():
        pixels = {"#": colour, ".": ground}
        for character, shape in letters(letter_size).items():
            if character != " ":
                look = b"".join(pixels[pixel] for row in shape for pixel in row)
                looks[look] = (character, name)
        if name == TYPED:
            line = width // 4
            full_row = "#" * width
            sides = "#" * line + "." * (width - 2 * line) + "#" * line
            hollow = [full_row] * line + [sides] * (height - 2 * line) + [full_row] * line
            for character, shape in [
                (FULL_CURSOR, [full_row] * height),
                (HOLLOW_CURSOR, hollow),
            ]:
                looks[b"".join(pixels[pixel] for row in shape for pixel in row)] = (character, name)
    return looks


def read(picture):
    """Reads a picture. Gives nothing when it is not minos that drew it, but the firmware."""
    ground = picture.pixel(0, 0)
    if ground not in COLOURS:
        return None
    grid = grid_for(picture.width, picture.height)
    check_ground_around_cells(picture, grid, ground)
    looks = cell_pixels((grid.letter_width, grid.letter_height), ground)
    rows = []
    for row in range(grid.rows):
        top = grid.first_letter_top + row * grid.row_height
        lines = [
            picture.row_part(line, 0, picture.width)
            for line in range(top, top + grid.letter_height)
        ]
        words, colours = [], []
        for column in range(grid.columns):
            start = column * grid.letter_width * 3
            end = start + grid.letter_width * 3
            look = b"".join([line[start:end] for line in lines])
            if look not in looks:
                raise Unreadable(describe_unreadable(look, grid, row, column, ground, words))
            character, colour = looks[look]
            words.append(character)
            colours.append(colour)
        rows.append(Row("".join(words).rstrip(), "".join(colours).rstrip()))
    while rows and not rows[-1].words:
        rows.pop()
    text_columns = min(80, grid.columns - TEXT_COLUMN - 1)
    return Screen(rows, ground, text_columns, grid.rows)


def check_ground_around_cells(picture, grid, ground):
    """Fails if anything is drawn between the rows, above the first, below the last, or right of
    the last column."""
    empty_row = ground * picture.width
    right_edge = grid.columns * grid.letter_width
    for line in range(picture.height):
        row, inside = divmod(line - grid.first_letter_top, grid.row_height)
        if 0 <= row < grid.rows and inside < grid.letter_height:
            is_clean = picture.row_part(line, right_edge, picture.width) == (
                ground * (picture.width - right_edge)
            )
        else:
            is_clean = picture.row_part(line, 0, picture.width) == empty_row
        if not is_clean:
            raise Unreadable(f"Something is drawn outside every cell, on pixel row {line}.")


def describe_unreadable(look, grid, row, column, ground, words):
    """Shows a cell that matches no letter, pixel by pixel."""
    width = grid.letter_width
    pixels = [look[start : start + 3] for start in range(0, len(look), 3)]
    colours = sorted({pixel.hex() for pixel in pixels if pixel != ground})
    shape = "\n".join(
        "    " + "".join("." if pixel == ground else "#" for pixel in pixels[start : start + width])
        for start in range(0, len(pixels), width)
    )
    return (
        f'No letter looks like the cell in row {row}, column {column}, after "{"".join(words)}".\n'
        f"  Its colours: {', '.join(colours)}\n{shape}"
    )


# What a check expects to see is put together from these.


def line(*parts, column=TEXT_COLUMN):
    """An expected row: parts of `(words, colour)`, or words alone in the text colour."""
    words, colours = " " * column, " " * column
    for part in parts:
        text, colour = (part, TEXT) if isinstance(part, str) else part
        words += text
        colours += "".join(" " if character == " " else colour for character in text)
    return Row(words.rstrip(), colours.rstrip())


EMPTY_ROW = Row("", "")
"""An expected row with nothing in it."""


def prompt(number, typed="", cursor=FULL_CURSOR):
    """The expected row of a prompt with what was typed at it. No cursor: the line has been run."""
    return line((f"{number:>5} >", MARK), " ", (typed + cursor, TYPED), column=0)


def differences(expected, observed):
    """Shows, row by row, where two screens differ."""
    report = []
    for number in range(max(len(expected), len(observed))):
        wanted = expected[number] if number < len(expected) else None
        seen = observed[number] if number < len(observed) else None
        if wanted != seen:
            report.append(f"  row {number}")
            for name, row in (("expected", wanted), ("observed", seen)):
                if row is None:
                    report.append(f"    {name}: no such row")
                else:
                    report.append(f"    {name}: |{row.words}|")
                    if wanted and seen and wanted.words == seen.words:
                        report.append(f"     colours: |{row.colours}|")
    return "\n".join(report)
