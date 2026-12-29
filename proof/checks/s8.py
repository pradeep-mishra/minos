"""S8: USB keyboards come and go while minos runs, also behind hubs, and show Caps Lock on their
light. Everything here is seen from outside: devices that are plugged in and pulled out, keys, the
screen, and what was sent over USB.

A key is never sent to a USB keyboard that has been pulled out: the emulator would give it to the
PS/2 keyboard, and it would type there. The emulator's hubs all run at 12 Mb/s, so a hub that
translates for slower devices is only tested on the Mac, in the shared library's tests.
"""

import time

from checks import s2
from checks.s1 import OPENING
from checks.s7 import NO_KEYBOARD
from kit.checks import PROGRAMS, Failure, check, expect_equal
from kit.emulator import START_LIMIT
from kit.screen import prompt
from kit.usb import (
    NO_PS2,
    OneKeyboard,
    device,
    displays,
    keyboard,
    plug_in,
    pull_out,
)

REACHED_BY = PROGRAMS + (
    "README.md",
    "proof/checks/s1.py",
    "proof/checks/s2.py",
    "proof/checks/s7.py",
)
"""Files whose change can turn a check of this file. It uses what the other three know."""


def s8_check(name, covers):
    """Marks a function as a check of S8."""
    return check(name, "S8", covers, reached_by=REACHED_BY)


# How soon something plugged in types.

READY_LIMIT = 2
"""Seconds from plugging a keyboard in until its keys must type."""
KEYS_APART = 0.1
"""Seconds between the keys that try whether it does already."""
STILL_ON_THE_WAY = 0.5
"""Seconds after which the last of them has arrived, if it ever does."""


def types_in_time(session, evidence, name, since):
    """Presses `x` on a keyboard that was plugged in at the moment `since`, again and again, until
    one shows at the end of the line. That must come within 2 seconds. Then takes all of them away
    again. A keyboard that is not ready yet forgets what is pressed.

    The PC stands still while its screen is read, and so does its clock. That time does not
    count."""
    pc, before = session.pc, session.typed
    keys = OneKeyboard(pc, name)

    def letters():
        """How many more letters stand at the prompt now."""
        row = pc.wait_for_prompt(session.number).rows[-1].words
        return len(row) - len(prompt(session.number, before).words)

    while letters() == 0:
        if time.monotonic() - since > READY_LIMIT:
            raise Failure(f"The keyboard did not type within {READY_LIMIT} seconds.")
        keys.press("x")
        time.sleep(KEYS_APART)
        pc.ask("stop")
        stopped = time.monotonic()
        passed = stopped - since
        found = letters()
        since += time.monotonic() - stopped
        pc.ask("cont")
        if found:
            evidence.note("seconds until it typed", round(passed, 2))
    time.sleep(STILL_ON_THE_WAY)
    count = letters()
    session.line_becomes(before + "x" * count)
    session.look()
    for _ in range(count):
        keys.press("backspace")
    session.line_becomes(before)
    session.look()


@s8_check(
    "usb-plugged-in",
    "a keyboard plugged in, out and in again on two ports types within 2 s, the line unharmed",
)
def usb_plugged_in(run, evidence):
    """A line is half typed on the PS/2 keyboard meanwhile. The whole screen is compared after each
    step, so nothing else may change on it."""
    with run.start(evidence, *displays("usb")) as pc:
        session = s2.Session(pc)
        session.type("echo half")
        session.look()
        for name, port in {"first": 2, "same-port": 2, "other-port": 3, "last-port": 4}.items():
            since = time.monotonic()
            plug_in(pc, "usb", port=str(port))
            types_in_time(session, evidence, "usb", since)
            session.keep(name)
            pull_out(pc, "usb")
            session.expect_nothing_changed()  # Typed on the PS/2 keyboard.
        plug_in(pc, "usb", port="2")
        types_in_time(session, evidence, "usb", time.monotonic())
        session.pc = OneKeyboard(pc, "usb")
        session.type(" and whole")
        session.enter(s2.line("half and whole"))
        session.keep("answered")


@s8_check(
    "usb-plugged-in-without-any",
    "a start without a keyboard: the message says to plug one in, and then it types",
)
def usb_plugged_in_without_any(run, evidence):
    """The message stays as it was drawn."""
    with run.start(evidence, *NO_PS2, *displays("usb", "other")) as pc:
        pc.expect("opening", OPENING + NO_KEYBOARD + [prompt(1)], START_LIMIT)
        session = s2.Session(pc)
        session.above += NO_KEYBOARD
        time.sleep(3)  # Long after minos has stopped looking.
        for name in ("usb", "other"):
            since = time.monotonic()
            plug_in(pc, name)
            types_in_time(session, evidence, name, since)
            session.pc = OneKeyboard(pc, name)
            session.echo(f"typed on {name}")
            session.keep(name)
            session.pc = pc
            pull_out(pc, name)


@s8_check(
    "usb-held-keys-pulled-out",
    "a letter, Shift, Ctrl and Alt held on a keyboard that is pulled out all come up",
)
def usb_held_keys_pulled_out(run, evidence):
    """Another USB keyboard and the PS/2 one go on."""
    words = [*keyboard("other"), *displays("usb")]
    with run.start(evidence, *words) as pc:
        session = s2.Session(pc)
        for one in (OneKeyboard(pc, "other"), pc):
            plug_in(pc, "usb")
            types_in_time(session, evidence, "usb", time.monotonic())
            usb = OneKeyboard(pc, "usb")
            usb.send_key("m", True)
            pc.wait_for(
                "the held key to repeat",
                lambda screen: screen.rows[-1].words.startswith(prompt(1, "mmm", "").words),
            )
            pull_out(pc, "usb")
            time.sleep(STILL_ON_THE_WAY)
            row = pc.wait_for_prompt(1).rows[-1].words
            session.line_becomes("m" * (len(row) - len(prompt(1).words)))
            time.sleep(1)
            session.keep("no-more-once-pulled-out")
            session.pc = one
            session.backspace(len(session.typed))
            session.type("still here")
            session.look()
            session.backspace(len(session.typed))
            session.look()

            for held in ("shift", "shift_r", "ctrl", "ctrl_r", "alt", "alt_r"):
                plug_in(pc, "usb")
                session.pc = pc
                types_in_time(session, evidence, "usb", time.monotonic())
                usb.send_key(held, True)
                time.sleep(0.2)
                pull_out(pc, "usb")
                time.sleep(STILL_ON_THE_WAY)
                session.pc = one
                session.type("a")
                session.look()
                session.backspace()
                session.look()
            session.pc = pc
            session.keep("nothing-stays-held")


def amounts(session):
    """The three rows `memory` answers with: total, used and free. Clears the screen afterwards."""
    pc = session.pc
    pc.run("memory")
    session.number += 1
    rows = [row.words.split() for row in pc.wait_for_prompt(session.number).rows[-5:-2]]
    expect_equal("The rows of `memory`", ["Total", "Used", "Free"], [row[0] for row in rows])
    session.clear()
    session.look()
    return rows


@s8_check(
    "usb-100-times",
    "a keyboard goes out and in 100 times, types, and takes no more memory than after 10",
)
def usb_100_times(run, evidence):
    """A device takes 16 KB. Were they never used again, 90 more devices would show as 1 MB or 2."""
    with run.start(evidence, *displays("usb")) as pc:
        session = s2.Session(pc)

        def rounds(count):
            """Plugs it in and pulls it out so many times. It must type each time."""
            for _ in range(count):
                plug_in(pc, "usb")
                types_in_time(session, evidence, "usb", time.monotonic())
                pull_out(pc, "usb")

        rounds(10)
        after_10 = amounts(session)
        rounds(90)
        after_100 = amounts(session)
        evidence.note("memory", [after_10, after_100])
        expect_equal("What `memory` says", after_10, after_100)
        plug_in(pc, "usb")
        types_in_time(session, evidence, "usb", time.monotonic())
        session.keep("still-types")


def sticks_place(pc):
    """The name by which the emulator knows the stick minos started from. It has none of its own."""
    folder = "/machine/peripheral-anon"
    for item in pc.ask("qom-list", path=folder):
        if item["type"] == "child<usb-storage>":
            return f"{folder}/{item['name']}"
    raise Failure("The emulator knows no stick.")


@s8_check(
    "usb-others-out-and-in",
    "a mouse, a second stick and minos's own stick go out and in: nothing changes",
)
def usb_others_out_and_in(run, evidence):
    """Not one cell, and typing goes on, on USB and on PS/2."""
    empty = '{"driver": "null-co", "node-name": "empty", "size": 1048576, "read-zeroes": true}'
    words = [*keyboard("usb"), *device("usb-mouse", id="mouse"), "-blockdev", empty]
    with run.start(evidence, *words) as pc:
        session = s2.Session(pc)
        session.type("echo half")
        session.look()

        def nothing_changes(what):
            """Compares every pixel for 2 seconds, then types on both keyboards."""
            before, end = pc.picture(), time.monotonic() + 2
            while time.monotonic() < end:
                if pc.picture() != before:
                    pc.save_look("changed")
                    raise Failure(f"The screen changed after {what}.")
            for session.pc in (OneKeyboard(pc, "usb"), pc):
                session.expect_nothing_changed()
            evidence.note("nothing changed after", what)

        pull_out(pc, "mouse")
        nothing_changes("the mouse was pulled out")
        pc.ask("device_add", driver="usb-mouse", id="mouse")
        nothing_changes("the mouse was plugged in")
        pc.ask("device_add", driver="usb-storage", id="second", drive="empty")
        nothing_changes("a second stick was plugged in")
        pull_out(pc, "second")
        nothing_changes("the second stick was pulled out")
        [image] = [
            drive["inserted"]["file"]
            for drive in pc.ask("query-block")
            if drive["device"] == "stick"
        ]
        pull_out(pc, sticks_place(pc))
        nothing_changes("minos's own stick was pulled out")
        file = {"driver": "file", "filename": image}
        pc.ask("blockdev-add", **{"driver": "raw", "node-name": "again", "file": file})
        pc.ask("device_add", driver="usb-storage", id="again", drive="again")
        nothing_changes("minos's own stick was plugged in again")
        session.enter(s2.line("half"))
        session.keep("typing-goes-on")
