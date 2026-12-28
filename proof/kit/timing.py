"""What every timed check shares: waiting until the Mac has time to spare, and one set of
measurements for each saved version.

A set is never repeated until it looks good. Asked again on the same version, the saved result is
shown and nothing is measured. Work that is not saved can be timed as a trial, which never counts.
"""

import json
import re
import time

from kit.checks import Failure, NotMeasured
from kit.command import run_command
from kit.project import version_name

FREE_WANTED = 20
"""Percent of the Mac's processor that must be free before anything is timed."""
LOOK_SECONDS = 5
"""Seconds over which that is measured."""
WAIT_LIMIT = 600
"""Seconds to wait for it at most."""


def free_processor():
    """Measures how many percent of the Mac's processor are free now."""
    answer = run_command(["top", "-l", "2", "-n", "0", "-s", str(LOOK_SECONDS)], limit=WAIT_LIMIT)
    if answer.returncode != 0:
        raise Failure(f"The Mac does not say how busy it is.\n{answer.stdout}")
    # The first of the two numbers is about all the time since the Mac started.
    return float(re.findall(r"([\d.]+)% idle", answer.stdout)[-1])


def wait_until_free(evidence):
    """Waits until the Mac has time to spare, and gives the percentage. If that never comes, nothing
    is measured, which is not a pass."""
    deadline = time.monotonic() + WAIT_LIMIT
    while True:
        free = free_processor()
        evidence.note("free processor, percent", free)
        if free >= FREE_WANTED:
            return free
        if time.monotonic() > deadline:
            raise NotMeasured(f"The Mac stayed too busy for {WAIT_LIMIT} seconds: {free}% free.")


def one_set(evidence, name, count, measure, judge):
    """Measures once per saved version, and judges.

    `measure(number)` gives the result of one measurement, which can be kept as JSON. `judge` is
    given all of them and the free processor, and raises `Failure` if they are not good enough.
    Each result is kept as soon as it is there, so a set that was broken off cannot be begun again
    unseen: it counts as failed.
    """
    # Beside the check's evidence, which every run of the check empties.
    file = evidence.folder.parent / f"{name}-set.json"
    is_trial = version_name().endswith("-unsaved")
    if file.exists() and not is_trial:
        kept = json.loads(file.read_text())
        evidence.note("shown again, nothing measured", kept)
        if len(kept["results"]) < count:
            raise Failure(f"This version's one set was broken off: {file}")
        judge(kept["results"], kept["free processor"])
        return

    kept = {"free processor": wait_until_free(evidence), "results": []}
    file.write_text(json.dumps(kept))
    for number in range(1, count + 1):
        kept["results"].append(measure(number))
        file.write_text(json.dumps(kept))
    judge(kept["results"], kept["free processor"])
    if is_trial:
        raise NotMeasured("Good, but a trial: the work is not saved, so this never counts.")
