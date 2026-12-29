"""How soon a key shows: S2 on the PS/2 keyboard, S7 on a USB one. The rule is fixed in the design,
under "How soon a key shows"."""

import contextlib
import statistics
import time

from checks.s1 import OPENING
from checks.s2 import CHARACTERS
from kit.checks import PROGRAMS, Failure, Stage, check
from kit.emulator import ANSWER_LIMIT, START_LIMIT, key_for
from kit.screen import FULL_CURSOR, TEXT_COLUMN, TYPED, cell_pixels, grid_for
from kit.timing import one_set
from kit.usb import RunOnUsb

MIDDLE_LIMIT = 0.2
"""The middle of all times may be this many seconds at most."""
LONGEST_LIMIT = 0.5
"""No key may take more than this many seconds."""

USB_CHARACTERS = "aeimquyz07AEIMQUYZ?+"
"""The 20 characters timed on a USB keyboard."""

PROMPT_ROW = len(OPENING)
"""The row of the first prompt, where every character is typed."""


@check(
    "key-timing",
    "S2",
    "95 keys, each shown within 0.5 s, the middle 0.2 s or less",
    stage=Stage.KEY_TIMING,
    reached_by=PROGRAMS + ("README.md", "proof/checks/s1.py", "proof/checks/s2.py"),
)
def key_timing(run, evidence):
    """Times each character once, in one emulator."""
    time_characters(run, evidence, "key-timing", CHARACTERS)


@check(
    "usb-key-timing",
    "S7",
    "20 keys on a USB keyboard, each shown within 0.5 s, the middle 0.2 s or less",
    stage=Stage.KEY_TIMING,
    reached_by=PROGRAMS + ("README.md", "proof/checks/s1.py", "proof/checks/s2.py"),
)
def usb_key_timing(run, evidence):
    """The same rule for some characters, half of them with Shift."""
    time_characters(RunOnUsb(run), evidence, "usb-key-timing", USB_CHARACTERS)


def time_characters(run, evidence, name, characters):
    """Times some characters, and judges the whole set."""
    run.image()  # Built before the Mac is looked at, so that this is not what keeps it busy.
    with contextlib.ExitStack() as at_the_end:
        started = []

        def measure(number):
            """Times one character. The first also starts the emulator, so that none is started when
            the saved set is only shown again."""
            if not started:
                started.append(at_the_end.enter_context(run.start(evidence)))
                started[0].wait_for_prompt(1, START_LIMIT)
            character = characters[number - 1]
            return {"character": character, "seconds": time_character(started[0], character)}

        def judge_set(results, free):
            """Keeps the whole set in words, then judges it."""
            evidence.save("times.txt", (table(results, free) + "\n").encode())
            judge(results, free)

        one_set(evidence, name, len(characters), measure, judge_set)


def time_character(pc, character):
    """The seconds from sending a character's key to the first picture that shows it, or none if it
    never does. Leaves the line empty again.

    It counts as shown when it stands in the first cell of the line with the cursor right after it.
    A key that needs Shift is timed from the key itself: Shift alone shows nothing."""
    key, needs_shift = key_for(character)
    if needs_shift:
        pc.send_key("shift", True)
    typed = (" ", " ") if character == " " else (character, TYPED)
    sent = time.monotonic()
    pc.send_key(key, True)
    shown = first_picture_with(pc, [typed, (FULL_CURSOR, TYPED)])
    pc.send_key(key, False)
    if needs_shift:
        pc.send_key("shift", False)
    pc.press("backspace")
    first_picture_with(pc, [(FULL_CURSOR, TYPED), (" ", " ")])
    return None if shown is None else round(shown - sent, 3)


def first_picture_with(pc, cells):
    """Takes pictures as fast as they come until one has these cells at the start of the line, and
    gives the moment it was there. Gives nothing if none has them in time.

    Only these cells are read: reading a whole picture takes longer than minos takes to draw."""
    deadline = time.monotonic() + ANSWER_LIMIT
    while time.monotonic() < deadline:
        picture = pc.picture()
        taken = time.monotonic()
        seen = [
            read_cell(picture, TEXT_COLUMN + place, PROMPT_ROW) for place in range(len(cells))
        ]
        if seen == cells:
            return taken
    return None


def read_cell(picture, column, row):
    """The character in one cell and what stands for its colour. Nothing if minos was still drawing
    it."""
    grid = grid_for(picture.width, picture.height)
    left = column * grid.letter_width
    top = grid.first_letter_top + row * grid.row_height
    look = b"".join(
        picture.row_part(line, left, left + grid.letter_width)
        for line in range(top, top + grid.letter_height)
    )
    ground = picture.pixel(0, 0)
    return cell_pixels((grid.letter_width, grid.letter_height), ground).get(look)


def judge(results, free):
    """Applies the rule to a set."""
    times = [one["seconds"] for one in results]
    slow = [seconds for seconds in times if seconds is None or seconds > LONGEST_LIMIT]
    if slow:
        raise Failure(
            f"{len(slow)} keys took more than {LONGEST_LIMIT} s to show.\n{table(results, free)}"
        )
    middle = statistics.median(times)
    if middle > MIDDLE_LIMIT:
        raise Failure(
            f"The middle time is {middle:.3f} s, over {MIDDLE_LIMIT} s.\n{table(results, free)}"
        )


def table(results, free):
    """The whole set in words, the slowest key first."""
    lines = [f"{free}% of the Mac's processor was free before.", "key  shown after (s)"]
    for one in sorted(results, key=lambda one: -(one["seconds"] or float("inf"))):
        seconds = one["seconds"]
        after = f"never, in {ANSWER_LIMIT} s" if seconds is None else f"{seconds:.3f}"
        lines.append(f"{one['character']!r:<5}{after}")
    return "\n".join(lines)
