"""The proof kit: builds minos in a fresh folder, starts it in emulators without a window, types on
their keyboards, reads their screens, and says which checks passed.

    python3 proof/verify.py                    every check
    python3 proof/verify.py --only NAME ...    some of them, by name
    python3 proof/verify.py --since VERSION    those a change since a saved version can reach
    python3 proof/verify.py --list             the name of each check and what it covers
    python3 proof/verify.py --doctor           whether the kit itself works on this Mac
    python3 proof/verify.py --window           the one run with a real window and a person at it

The last is no part of the first. It is done once, and only after the person has said yes to it.
"""

import argparse
import sys
import time
import traceback
from concurrent.futures import ThreadPoolExecutor

# Python would keep a second form of every file beside it, which only clutters the folder.
sys.dont_write_bytecode = True

from kit import doctor, font  # noqa: E402
from kit.checks import Failure, NotMeasured, Stage, find_all_checks  # noqa: E402
from kit.project import Run, evidence_for, git, version_name  # noqa: E402
from window_run import WINDOW_RUN  # noqa: E402

SHARED_BY_ALL = ("proof/verify.py", "proof/kit/", "proof/font/")
"""The parts of the kit every check goes through."""

SIDE_BY_SIDE = 4
"""How many emulators run at once. More would slow each other down until checks run out of time."""


def main():
    """Does what the command asks and gives the exit code: 0 only if everything passed."""
    words = argparse.ArgumentParser(description="Checks minos.")
    words.add_argument("--only", nargs="+", metavar="NAME", help="run only these checks")
    words.add_argument("--since", metavar="VERSION", help="run what a change since then can reach")
    words.add_argument("--list", action="store_true", help="name every check")
    words.add_argument("--doctor", action="store_true", help="check the kit itself")
    words.add_argument(
        "--window",
        action="store_true",
        help="open one real window, with a person at it who has said yes to that",
    )
    asked = words.parse_args()

    checks = find_all_checks()
    if asked.list:
        for check in checks:
            print(f"{check.name:<33}{check.scenario:<8}{check.covers}")
        print(f"{len(checks)} checks")
        return 0
    font.check_all_files()
    if asked.doctor:
        return doctor.examine(checks)
    if asked.window:
        return run_checks([WINDOW_RUN])
    if asked.only:
        unknown = set(asked.only) - {check.name for check in checks}
        if unknown:
            words.error(f"no check is called {', '.join(sorted(unknown))}")
        checks = [check for check in checks if check.name in asked.only]
    elif asked.since:
        checks = reached_since(asked.since, checks)
    return run_checks(checks)


def reached_since(version, checks):
    """The checks whose result a change since a saved version can turn. All of them, if a changed
    file is one that no check names, such as a part of the kit that all share."""
    changed = git("diff", "--name-only", version)
    changed += git("ls-files", "--others", "--exclude-standard")
    reached = set()
    for name in changed:
        turned = [check.name for check in checks if name.startswith(check.reached_by)]
        # The static checks look at the kit's files too, which says nothing about the others.
        if not turned or name.startswith(SHARED_BY_ALL):
            return checks
        reached.update(turned)
    return [check for check in checks if check.name in reached]


def run_checks(checks):
    """Runs the checks stage by stage and prints each as it ends, the count last."""
    print(f"minos {version_name()}: {len(checks)} checks", flush=True)
    outcomes = []
    run = Run()
    try:
        for stage in Stage:
            of_stage = [check for check in checks if check.stage == stage]
            at_once = SIDE_BY_SIDE if stage == Stage.EMULATED else 1
            with ThreadPoolExecutor(at_once) as workers:
                outcomes += workers.map(lambda check: run_check(check, run), of_stage)
    finally:
        run.close()
    counts = [f"{outcomes.count(name)} {name}" for name in ("passed", "FAILED", "NOT MEASURED")]
    print(f"{len(outcomes)} checks: {', '.join(counts)}")
    return 0 if outcomes and set(outcomes) == {"passed"} else 1


def run_check(check, run):
    """Runs one check, prints how it ended and keeps that with its evidence."""
    evidence = evidence_for(check)
    started = time.monotonic()
    outcome, why = "passed", ""
    try:
        check.run(run, evidence)
    except NotMeasured as problem:
        outcome, why = "NOT MEASURED", str(problem)
    except Failure as problem:
        outcome, why = "FAILED", str(problem)
    except Exception:  # A mistake in the kit is no pass either.
        outcome, why = "FAILED", traceback.format_exc()
    seconds = time.monotonic() - started
    evidence.note("outcome", f"{outcome} {why}".strip())
    evidence.close()
    explanation = "".join(f"\n    {line}" for line in why.splitlines())
    print(f"{outcome:<13}{check.name} ({seconds:.1f} s){explanation}", flush=True)
    return outcome


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Failure as problem:
        sys.exit(str(problem))
