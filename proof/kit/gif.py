"""Moving pictures: writes GIF files, which play by themselves on any web page, and looks through
one to see how long it plays.

A GIF holds a list of colours and then one picture after another, each with the time it stays. Every
pixel is only a number: its colour's place on the list. A picture may cover just a part of the one
before it, so of a screen where one letter is new, only that letter is stored.
"""

import struct
from dataclasses import dataclass

from kit.checks import Failure

SHORTEST = 2
"""The fewest hundredths of a second a picture may stay. Browsers take anything shorter for a
mistake and show it for a tenth of a second."""
MOST_CODES = 4096
"""How many codes the packing may use, as the format lays down."""
PLAY_AGAIN = b"\x21\xff\x0bNETSCAPE2.0\x03\x01\0\0\0"
"""The part that has the pictures begin again after the last, without end."""


def write(moments, end, scale=1):
    """The contents of a GIF file. `moments` holds the second each picture appeared and the picture;
    `end` is the second at which the last one goes. Each pixel becomes a square of `scale` by
    `scale` pixels."""
    shown = []
    for second, picture in moments:
        start = round(second * 100)
        if shown and start - shown[-1][0] < SHORTEST:
            start = shown.pop()[0]
        shown.append((start, picture))
    ends = [start for start, _ in shown[1:]] + [round(end * 100)]

    width, height = shown[0][1].width, shown[0][1].height
    numbers = {}
    pictures = [as_numbers(picture, numbers) for _, picture in shown]
    if len(numbers) > 256:
        raise Failure(f"A GIF can hold 256 colours, and these pictures have {len(numbers)}.")
    # The list's length must be a power of two. This many bits can number all of it.
    bits = max(2, (len(numbers) - 1).bit_length())
    colours = b"".join(numbers).ljust(3 << bits, b"\0")

    parts = [
        b"GIF89a",
        struct.pack("<HHBBB", width * scale, height * scale, 0x80 | (bits - 1), 0, 0),
        colours,
        PLAY_AGAIN,
    ]
    before = None
    for (start, _), stop, pixels in zip(shown, ends, pictures):
        left, top, right, bottom = changed_part(before, pixels, width, height)
        part = b"".join(
            enlarged(pixels[row * width + left : row * width + right], scale) * scale
            for row in range(top, bottom)
        )
        place = [number * scale for number in (left, top, right - left, bottom - top)]
        parts.append(b"\x21\xf9\x04\x04" + struct.pack("<H", stop - start) + b"\0\0")
        parts.append(b"\x2c" + struct.pack("<HHHHB", *place, 0) + bytes([bits]))
        packed = pack(part, bits)
        for at in range(0, len(packed), 255):
            piece = packed[at : at + 255]
            parts.append(bytes([len(piece)]) + piece)
        parts.append(b"\0")
        before = pixels
    return b"".join(parts) + b"\x3b"


def as_numbers(picture, numbers):
    """The picture with one number for each pixel. New colours are added to `numbers`."""
    pixels = picture.pixels
    return bytes(
        # Past 256 the count goes on, so that whoever asked can say how many there are.
        numbers.setdefault(pixels[at : at + 3], len(numbers)) & 255
        for at in range(0, len(pixels), 3)
    )


def enlarged(row, scale):
    """A row with each pixel repeated."""
    return bytes(pixel for pixel in row for _ in range(scale))


def changed_part(before, pixels, width, height):
    """The smallest rectangle that holds all that is new: left, top, right and bottom."""
    if before is None:
        return 0, 0, width, height
    rows = [slice(row * width, (row + 1) * width) for row in range(height)]
    changed = [row for row in range(height) if before[rows[row]] != pixels[rows[row]]]
    if not changed:
        return 0, 0, 1, 1
    top, bottom = changed[0], changed[-1] + 1
    columns = [
        column
        for column in range(width)
        if before[top * width + column : bottom * width : width]
        != pixels[top * width + column : bottom * width : width]
    ]
    return columns[0], top, columns[-1] + 1, bottom


def pack(pixels, bits):
    """Packs pixels the way GIF asks for, called LZW: a run of pixels that was met before is written
    as one code. Writer and reader build the same table of runs as they go, so the table itself is
    never stored. Codes begin short and get a bit longer whenever their numbers run out."""
    begin_anew, stop = 1 << bits, (1 << bits) + 1
    packed = bytearray()
    waiting = waiting_bits = 0
    table, length = {}, bits + 1

    def put(code):
        """Adds one code. The codes do not end where bytes end, so some bits wait for the next."""
        nonlocal waiting, waiting_bits
        waiting |= code << waiting_bits
        waiting_bits += length
        while waiting_bits >= 8:
            packed.append(waiting & 255)
            waiting >>= 8
            waiting_bits -= 8

    put(begin_anew)
    run = pixels[0]
    for pixel in pixels[1:]:
        longer = (run, pixel)
        if longer in table:
            run = table[longer]
            continue
        put(run)
        code = stop + 1 + len(table)
        if code < MOST_CODES:
            table[longer] = code
            if code == 1 << length:
                length += 1
        else:
            put(begin_anew)
            table, length = {}, bits + 1
        run = pixel
    put(run)
    put(stop)
    if waiting_bits:
        packed.append(waiting)
    return bytes(packed)


@dataclass(frozen=True)
class MovingPicture:
    """What a look through a GIF file finds."""

    width: int
    height: int
    seconds: list
    """How long each picture stays."""
    plays_again: bool
    """Whether it begins again by itself, without end."""


def look_through(contents):
    """Goes through a GIF file from part to part, to its very end, without unpacking the pictures.
    Fails if it is no GIF or is cut short."""
    if contents[:6] not in (b"GIF87a", b"GIF89a"):
        raise Failure("It is no GIF file.")
    try:
        width, height, settings = struct.unpack_from("<HHB", contents, 6)
        place = 13 + colour_list_size(settings)
        seconds, stays = [], 0
        while contents[place] != 0x3B:
            if contents[place] == 0x21:  # Something about the pictures, such as the time.
                if contents[place + 1] == 0xF9:
                    stays = struct.unpack_from("<H", contents, place + 4)[0] / 100
                place += 2
            elif contents[place] == 0x2C:  # A picture.
                seconds.append(stays)
                place += 11 + colour_list_size(contents[place + 9])
            else:
                raise Failure(f"The GIF file is damaged at byte {place}.")
            while contents[place]:  # Its contents, in pieces that each begin with their length.
                place += 1 + contents[place]
            place += 1
    except (IndexError, struct.error):
        raise Failure("The GIF file is cut short.") from None
    return MovingPicture(width, height, seconds, PLAY_AGAIN in contents)


def colour_list_size(settings):
    """How many bytes the list of colours takes, by the byte that tells of it."""
    return 3 << ((settings & 7) + 1) if settings & 0x80 else 0
