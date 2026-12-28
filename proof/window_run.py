"""The one run with a real window: minos started just as the README says, with a person at the keys.

Every other check presses the emulated PC's keys itself and shows nothing. This one proves the path
those leave out: from the Mac's keyboard, through the emulator's window, to minos. It is started
with `python3 proof/verify.py --window` only, once, and only after the person has said yes to a
window.
"""

import os
import re
import select
import time

from checks.startup import LIMIT, LOG_WORDS, table, time_prompt
from kit.checks import Check, Failure, NotMeasured, Stage
from kit.image import find_file
from kit.project import version_name
from kit.timing import one_set

WORDS = "the person's own words"
"""What the result calls them, so that nobody takes them for something the kit saw."""
PERSON_LIMIT = 180
"""Seconds the person has for each of the two steps."""
WORDS_LIMIT = 600
"""Seconds to wait for the person's own words afterwards."""

STEPS = [
    (
        "a-held-key",
        "Click into the window. Hold the letter A down for about two seconds, let go, press Enter.",
        re.compile(r" *\d+ > ([a-z])\1{9,}"),
    ),
    (
        "caps-lock",
        "Turn Caps Lock on. Type a few letters without Shift, press Enter, turn Caps Lock off.",
        re.compile(r" *\d+ > [A-Z]{3,}"),
    ),
]
"""For each step: its name, what the person is asked, and how the row they typed must then begin."""


def window_run(run, evidence):
    """Times one start with its window, then reads what the person types there.

    One saved version gets one window, whatever comes of it. Asked again, this shows the saved
    result and opens none."""
    if version_name().endswith("-unsaved"):
        raise NotMeasured("The work is not saved, so no window was opened.")
    bootloader = find_file(run.image(), b"BOOTX64 EFI").sectors

    def measure(number):
        """Does the whole run, and gives the time, what went wrong, and the person's words."""
        with run.start(evidence, *LOG_WORDS, window=True) as pc:
            result = time_prompt(pc, evidence, bootloader, number)
            result["problem"] = "" if result["start"] is None else problem_at_the_keys(pc)
        try:
            result[WORDS] = ask_what_was_seen()
        except Failure as problem:
            result[WORDS] = "None: the time for them ran out."
            result["problem"] = result["problem"] or str(problem)
        return result

    def judge_run(results, free):
        """Keeps the result in words, then judges it."""
        only = results[0]
        words = f"The person's own words:\n{only[WORDS]}\n"
        evidence.save("window.txt", f"{table(results, free)}\n\n{words}".encode())
        if only["start"] is None or only["start"] >= LIMIT:
            raise Failure(f"The start took {LIMIT} s or more.\n{table(results, free)}")
        if only["problem"]:
            raise Failure(only["problem"])

    one_set(evidence, "window", 1, measure, judge_run)


def problem_at_the_keys(pc):
    """Asks the person for each step and waits until minos shows it. Gives what went wrong, if
    anything did, so that the time already taken is kept all the same.

    From the screen alone, a held key looks like one tapped ten times, and Caps Lock like Shift. The
    person's own words say which it was."""
    for name, request, row_start in STEPS:
        print(f"\nIn the window: {request}", flush=True)

        def is_there(screen):
            """Whether a row as wanted has been run: another row has followed it."""
            return any(row_start.match(row.words) for row in screen.rows[:-1])

        try:
            pc.wait_for(name, is_there, PERSON_LIMIT, still_limit=PERSON_LIMIT)
            pc.save_look(name)
        except (Failure, OSError) as problem:
            return f"{name}: {problem}"
    print("\nDone. The window closes by itself.", flush=True)
    return ""


def ask_what_was_seen():
    """The person's own words on what they saw. Whoever runs this may type them in for them."""
    print("\nWhat did you see, in your own words? ", end="", flush=True)
    keyboard = 0
    deadline = time.monotonic() + WORDS_LIMIT
    typed = b""
    while b"\n" not in typed:
        if not select.select([keyboard], [], [], max(0, deadline - time.monotonic()))[0]:
            raise Failure(f"The person's own words did not come in {WORDS_LIMIT} seconds.")
        piece = os.read(keyboard, 4096)
        if not piece:
            break
        typed += piece
    if not typed:
        return "Not asked here: nobody could type an answer."
    return typed.decode(errors="replace").strip() or "None given."


WINDOW_RUN = Check(
    "window",
    "S1",
    "one start with its real window, a held key and Caps Lock",
    Stage.STARTUP,
    (),
    window_run,
)
"""Not marked with `@check`, so it is not on the list and no other command runs it."""
