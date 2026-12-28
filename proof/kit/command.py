"""Runs a command to its end, with a limit to how long that may take."""

import os
import signal
import subprocess

from kit.checks import Failure

COMMAND_LIMIT = 1200
"""Seconds a command may take. Far more than the longest needs, which is the first build on a busy
Mac: only something that hangs runs into it."""
END_LIMIT = 30
"""Seconds a program that is being stopped may take to be gone."""


def run_command(words, folder=None, limit=COMMAND_LIMIT, errors=subprocess.STDOUT):
    """Runs a command and gives its result, with all it printed; `errors` says where its complaints
    go. When the time runs out, it is stopped with every program it started, and that is a failure.
    """
    # In a group of its own, so that Cargo's compilers can be stopped with it. Any of them left over
    # would keep the output open, and the wait for its end would never end either.
    process = subprocess.Popen(
        words,
        cwd=folder,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=errors,
        text=True,
        start_new_session=True,
    )
    try:
        printed, complaints = process.communicate(timeout=limit)
    except BaseException as problem:
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except (ProcessLookupError, PermissionError):
            pass  # All of them have just ended.
        try:
            process.wait(END_LIMIT)
        except subprocess.TimeoutExpired:
            pass  # The reason below matters more.
        if isinstance(problem, subprocess.TimeoutExpired):
            shown = " ".join(str(word) for word in words)
            raise Failure(f"This command did not end in {limit} seconds: {shown}") from None
        raise
    return subprocess.CompletedProcess(words, process.returncode, printed, complaints)
