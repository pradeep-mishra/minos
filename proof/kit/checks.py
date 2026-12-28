"""What a check is, how it reports, and the list of all checks.

A check is a function marked with `@check`. It is given the run (see `project.py`) and says that
something is wrong by raising `Failure`. Every file in `proof/checks/` is found by itself, so a new
one needs no list to be edited.
"""

import enum
import importlib
from dataclasses import dataclass
from pathlib import Path
from typing import Callable, Tuple


class Failure(Exception):
    """Something is not as it must be. Its words say what was expected and what was seen."""


class NotMeasured(Exception):
    """The Mac was too busy to measure. That is not a pass."""


class Stage(enum.IntEnum):
    """When a check runs. Each stage begins when the one before it has ended."""

    ON_THE_MAC = 1
    """Reads the code, or runs the shared library's tests. One after the other."""
    EMULATED = 2
    """Starts emulators. Several side by side."""
    CLOCK = 3
    """Compares with the Mac's clock. One after the other."""
    KEY_TIMING = 4
    """Times keys, with nothing else running."""
    STARTUP = 5
    """Times startup, with nothing else running."""


@dataclass(frozen=True)
class Check:
    """One check."""

    name: str
    """What `--only` calls it."""
    scenario: str
    """The scenario it belongs to, such as `S1`; its evidence is kept under that name."""
    covers: str
    """What it proves, in a few words, for `--list`."""
    stage: Stage
    """When it runs."""
    reached_by: Tuple[str, ...]
    """Files and folders whose change can turn its result. `--since` goes by these."""
    run: Callable
    """The work itself."""


ALL_CHECKS = []

PROGRAMS = ("Cargo.toml", "Cargo.lock", "bootloader/", "kernel/", "shared/", "build-tool/")
"""Whatever ends up in the image, or starts it."""


def check(name, scenario, covers, stage=Stage.EMULATED, reached_by=PROGRAMS + ("README.md",)):
    """Marks a function as a check and puts it on the list."""

    def add_to_list(run):
        """Puts it on the list and leaves the function as it is."""
        own_file = f"proof/{run.__module__.replace('.', '/')}.py"
        ALL_CHECKS.append(
            Check(name, scenario, covers, stage, tuple(reached_by) + (own_file,), run)
        )
        return run

    return add_to_list


def find_all_checks():
    """Loads every file in `proof/checks/`, which fills the list, and gives it in running order."""
    folder = Path(__file__).resolve().parent.parent / "checks"
    for file in sorted(folder.glob("*.py")):
        importlib.import_module(f"checks.{file.stem}")
    names = [one.name for one in ALL_CHECKS]
    doubled = {name for name in names if names.count(name) > 1}
    if doubled:
        raise ValueError(f"Two checks have the same name: {', '.join(sorted(doubled))}")
    return sorted(ALL_CHECKS, key=lambda one: one.stage)


def expect_equal(what, expected, observed):
    """Fails unless both are the same."""
    if expected != observed:
        raise Failure(f"{what}\n  expected: {expected!r}\n  observed: {observed!r}")
