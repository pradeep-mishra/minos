"""S5: restart and switch off, straight after startup and after a longer session."""

import re
import time

from checks.s1 import LAST_WORDS, OPENING
from kit.checks import PROGRAMS, Failure, check, expect_equal
from kit.emulator import START_LIMIT
from kit.screen import EMPTY_ROW, MARK, line, prompt

REACHED_BY = PROGRAMS + ("README.md", "proof/checks/s1.py")
"""Files whose change can turn a check of this file. S1's says what the opening screen
shows, and the last words of both commands."""

SESSION = ["help", "devices", "echo before the restart", "memory", "cpu", "help"]
"""Commands whose answers fill more than one screen."""
SESSION_SECONDS = 15
"""How long minos has run at the end of a longer session. A restarted minos has not run that long
when it is asked, so an `uptime` that goes on counting shows."""
END_LIMIT = 5
"""Seconds the emulator may take to end by itself after `shutdown`."""


def seconds_of_uptime(pc, number):
    """Asks `uptime` at the prompt with this number, and gives its answer in seconds."""
    pc.run("uptime")
    answer = pc.wait_for_prompt(number + 1).rows[-3].words
    found = re.fullmatch(r" {8}(\d+) hours?, (\d+) minutes?, (\d+) seconds?", answer)
    if found is None:
        raise Failure(f"The answer to uptime reads: {answer}")
    hours, minutes, seconds = map(int, found.groups())
    return (hours * 60 + minutes) * 60 + seconds


def long_session(pc):
    """Runs commands until minos has been used for a while and its screen has scrolled. Gives the
    number of the prompt that then waits."""
    number = 1
    for command in SESSION:
        pc.run(command)
        number += 1
        pc.wait_for_prompt(number)
    deadline = time.monotonic() + START_LIMIT
    while seconds_of_uptime(pc, number) < SESSION_SECONDS:
        number += 1
        if time.monotonic() > deadline:
            raise Failure(f"uptime did not reach {SESSION_SECONDS} seconds in {START_LIMIT}.")
        time.sleep(1)
    return number + 1


SESSIONS = {"straight-away": lambda pc: 1, "after-a-session": long_session}
"""What happens before the restart or the switching off. Each gives the number of the prompt."""


@check(
    "restart",
    "S5",
    "`reboot` brings back the opening screen, with nothing kept from before",
    reached_by=REACHED_BY,
)
def restart(run, evidence):
    """No key is pressed between `reboot` and the opening screen."""
    for name, use in SESSIONS.items():
        with run.start(evidence) as pc:
            pc.wait_for_prompt(1, START_LIMIT)
            number = use(pc)
            pc.type("reboot")
            # Straight after startup the screen before the restart looks like the one after it. So
            # the typed word must have been seen first.
            typed = prompt(number, "reboot")
            pc.wait_for("the typed reboot", lambda screen: screen.rows[-1] == typed)
            pc.save_look(f"{name}-typed")
            asked = time.monotonic()
            pc.press("ret")
            pc.expect(f"{name}-back", OPENING + [prompt(1)], START_LIMIT)
            if "RESET" not in pc.events:
                raise Failure(f"The emulator reports no restart, only {pc.events}.")

            pc.run("history")
            listed = line((f"{1:>5}", MARK), "   history", column=0)
            answered = [prompt(1, "history", cursor=""), listed, EMPTY_ROW, prompt(2)]
            pc.expect(f"{name}-history", OPENING + answered)
            shown = seconds_of_uptime(pc, 2)
            passed = time.monotonic() - asked
            pc.save_look(f"{name}-uptime")
            evidence.note("uptime, and seconds since the restart was asked for", [shown, passed])
            # Both ends of the time shown are whole seconds, which can add one.
            if shown > passed + 1:
                raise Failure(f"uptime shows {shown} s, {passed:.1f} s after the restart.")
            if name == "after-a-session" and shown >= SESSION_SECONDS:
                raise Failure(f"The restart took so long that {shown} s of uptime prove nothing.")


@check(
    "switch-off",
    "S5",
    "after `shutdown` the emulator ends by itself, with exit code 0",
    reached_by=REACHED_BY,
)
def switch_off(run, evidence):
    """The kit does not stop the emulator here: if it still runs, that is a failure."""
    for name, use in SESSIONS.items():
        with run.start(evidence) as pc:
            pc.wait_for_prompt(1, START_LIMIT)
            use(pc)
            pc.save_look(f"{name}-before")
            pc.run_last("shutdown")
            code = pc.wait_for_end(END_LIMIT)
            evidence.note(f"{name}: ended by itself with", code)
            expect_equal("The emulator's exit code", 0, code)


@check(
    "last-words-after-a-session",
    "S5",
    "the words of both commands on a screen that scrolls",
    reached_by=REACHED_BY,
)
def last_words_after_a_session(run, evidence):
    """The emulator is told to stand still instead, so that the words can be read. Straight after
    startup, S1's `last-words` reads them."""
    for command, words in LAST_WORDS.items():
        with run.start(evidence, "-action", "reboot=shutdown,shutdown=pause") as pc:
            pc.wait_for_prompt(1, START_LIMIT)
            number = long_session(pc)
            pc.run_last(command)
            # Nothing comes after the words: no new prompt.
            end = [prompt(number, command, cursor=""), *words]
            pc.wait_for(f"the words of {command}", lambda screen: screen.rows[-len(end) :] == end)
            pc.save_look(command)
