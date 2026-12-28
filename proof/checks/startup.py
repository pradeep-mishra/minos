"""S1: how long minos takes to start. The rule is fixed in the design, under "Startup check"."""

import re
import statistics
import time
from datetime import datetime, timezone

from checks.s1 import OPENING
from kit.checks import PROGRAMS, Failure, Stage, check
from kit.emulator import START_LIMIT
from kit.image import find_file
from kit.screen import COLOURS, GROUND, MARK, Unreadable, prompt, read
from kit.timing import one_set

REACHED_BY = PROGRAMS + ("README.md", "proof/checks/s1.py")
"""Files whose change can turn a check of this file. S1's says what the opening screen shows."""

STARTS = 10
"""How many starts make a set. None is left out."""
LIMIT = 5
"""Every start must take less than this many seconds, from the command to the prompt."""
OWN_LIMIT = 0.2
"""The middle value of minos's own share may be this many seconds at most. It runs from the
emulator's last read of the bootloader file to the prompt."""

READ_EVENT = "scsi_disk_dma_command_READ"
"""The emulator's own name for a read from the stick, in its log."""
LOG_WORDS = ["-trace", READ_EVENT, "-msg", "timestamp=on"]
"""Words for the emulator that make it write each of those reads to its log, with the time. They
change nothing about the PC in it."""
READ_LINE = re.compile(rf"(\S+)Z {READ_EVENT} .*\(sector (\d+), count (\d+)\)")
"""A line of that log: when, from which sector, and how many."""
PICTURES_IN_A_ROW = 6
"""How many pictures are taken before any is read, once the prompt begins to show."""


@check(
    "startup-time",
    "S1",
    "ten starts, each under 5 s; minos's own share 0.2 s or less",
    stage=Stage.STARTUP,
    reached_by=REACHED_BY,
)
def startup_time(run, evidence):
    """Starts the already built image ten times in a row."""
    bootloader = find_file(run.image(), b"BOOTX64 EFI").sectors

    def measure(number):
        """Times one start."""
        return time_start(run, evidence, bootloader, number)

    def judge_set(results, free):
        """Keeps the whole set in words, then judges it."""
        evidence.save("times.txt", (table(results, free) + "\n").encode())
        judge(results, free)

    one_set(evidence, "startup", STARTS, measure, judge_set)


def time_start(run, evidence, bootloader, number):
    """Starts minos once, without a window, and gives its two times."""
    with run.start(evidence, *LOG_WORDS) as pc:
        return time_prompt(pc, evidence, bootloader, number)


def time_prompt(pc, evidence, bootloader, number):
    """Waits for the prompt of an emulator that has just been started with `LOG_WORDS`. Gives the
    two times of that start in seconds, or none if there was no prompt.

    Whatever this does meanwhile slows the start itself. So it only listens until the bootloader has
    been read, then takes pictures as fast as they come, and reads them afterwards.
    """
    # The emulator's log uses the clock of the day; this is the start on that clock.
    started = time.time() - (time.monotonic() - pc.started)
    # A limit must not depend on that clock, which can be set back.
    deadline = pc.started + START_LIMIT
    while not reads_of(bootloader, pc.printed) and time.monotonic() < deadline:
        time.sleep(0.005)
    prompt_seen, picture = first_prompt(pc, deadline)
    if picture is None:
        pc.save_look(f"start-{number}-without-a-prompt")
        return {"start": None, "own share": None}
    evidence.save(f"start-{number:02}.png", picture.to_png())
    last_read = reads_of(bootloader, pc.printed)[-1]
    return {
        "start": round(prompt_seen - started, 3),
        "own share": round(prompt_seen - last_read, 3),
    }


def reads_of(sectors, log):
    """The times at which the emulator read any of these sectors."""
    times = []
    for line in list(log):
        found = READ_LINE.search(line)
        if found:
            first, count = int(found[2]), int(found[3])
            if first < sectors.stop and first + count > sectors.start:
                moment = datetime.fromisoformat(found[1]).replace(tzinfo=timezone.utc)
                times.append(moment.timestamp())
    return times


def first_prompt(pc, deadline):
    """Takes pictures until one shows the prompt, or the deadline has passed. Gives the time of the
    first that does, and that picture.

    Reading a picture takes far longer than taking one. The prompt's number is the only thing on the
    opening screen in its colour, so pictures without that colour are passed over. The first with it
    may show a prompt that is only half drawn, so some more are taken before any is read.
    """
    mark = COLOURS[GROUND][MARK]
    taken = []
    while time.monotonic() < deadline:
        picture = pc.picture()
        if taken or mark in picture.pixels:
            taken.append((time.time(), picture))
        if len(taken) == PICTURES_IN_A_ROW:
            for moment, candidate in taken:
                if shows_prompt(candidate):
                    return moment, candidate
            taken = []
    return None, None


def shows_prompt(picture):
    """Whether a picture shows the opening screen complete, down to the prompt and its cursor."""
    try:
        screen = read(picture)
    except Unreadable:
        return False  # minos was still drawing.
    return screen is not None and screen.rows == OPENING + [prompt(1)]


def judge(results, free):
    """Applies the rule to a set."""
    slow = [one["start"] for one in results if one["start"] is None or one["start"] >= LIMIT]
    if slow:
        raise Failure(f"{len(slow)} starts took {LIMIT} s or more.\n{table(results, free)}")
    middle = statistics.median(one["own share"] for one in results)
    if middle > OWN_LIMIT:
        raise Failure(
            f"The middle of minos's own share is {middle:.3f} s, over {OWN_LIMIT} s.\n"
            + table(results, free)
        )


def table(results, free):
    """The whole set in words, the slowest start first."""
    lines = [f"{free}% of the Mac's processor was free before.", "start (s)  own share (s)"]
    for one in sorted(results, key=lambda one: -(one["start"] or float("inf"))):
        if one["start"] is None:
            lines.append(f"no prompt after {START_LIMIT} s")
        else:
            lines.append(f"{one['start']:9.3f}  {one['own share']:13.3f}")
    return "\n".join(lines)
