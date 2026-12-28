"""The shared library's tests, which run on the Mac: the logic with many cases."""

import re

from kit.checks import Failure, Stage, check


@check(
    "shared-library-tests",
    "S1",
    "wrapping, typing, keys, history, the kernel file and dates, each with many cases",
    stage=Stage.ON_THE_MAC,
    reached_by=("Cargo.toml", "Cargo.lock", "shared/", "proof/shared-library-tests/", "proof/font/"),
)
def shared_library_tests(run, evidence):
    """Runs them all. None at all is no pass."""
    result = run.command(["cargo", "test", "-p", "shared-library-tests"])
    evidence.save("output.txt", result.stdout.encode())
    if result.returncode != 0:
        raise Failure(result.stdout)
    passed = sum(int(count) for count in re.findall(r"(\d+) passed", result.stdout))
    if passed == 0:
        raise Failure(f"No test was run.\n{result.stdout}")
