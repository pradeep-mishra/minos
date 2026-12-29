"""S7: a USB keyboard types, or minos shows why not. Everything here is seen from outside: keys on
emulated USB keyboards, the screen, and what was sent over USB.

What needs a look into the running PC, such as devices that answer wrongly, is in `s7_hardware.py`.
Times and answers no emulator gives are tested on the Mac, in the shared library's tests.
"""

import itertools
import re
import time

from checks import s1, s2, s6
from checks.s1 import OPENING
from kit.checks import PROGRAMS, Failure, Stage, check, expect_equal
from kit.emulator import START_LIMIT, key_for
from kit.picture import Picture
from kit.project import readme_command
from kit.screen import EMPTY_ROW, MARK, TYPED, differences, line, prompt
from kit.usb import (
    MORE_PORTS,
    NO_GUARD,
    NO_PS2,
    USB_TEST,
    OneKeyboard,
    RunOnUsb,
    controller_rows,
    device,
    device_rows,
    finished_screen,
    guard_row,
    in_columns,
    keyboard,
    keyboard_row,
    ports_in_use,
    requests_of_minos,
    start_test_copy,
    wait_until_finished,
)

REACHED_BY = PROGRAMS + (
    "README.md",
    "proof/checks/s1.py",
    "proof/checks/s2.py",
    "proof/checks/s6.py",
)
"""Files whose change can turn a check of this file. It uses what the other three know."""

NO_KEYBOARD = [
    line("minos found no keyboard it can use."),
    line("Plug a USB keyboard into this PC, then switch it off and on again."),
    EMPTY_ROW,
]
"""The message without any keyboard, as in the chosen picture `opening-no-keyboard.png`."""


def s7_check(name, covers):
    """Marks a function as a check of S7."""
    return check(name, "S7", covers, reached_by=REACHED_BY)


# Typing. S2's own checks, with every key on a USB keyboard of 12 Mb/s.


@s7_check("usb-every-character", "each of the 95 characters, typed once on USB, shows")
def usb_every_character(run, evidence):
    """As S2's `every-character`."""
    s2.every_character(RunOnUsb(run), evidence)


@s7_check("usb-capitals", "capitals on USB by either Shift and by Caps Lock")
def usb_capitals(run, evidence):
    """As S2's `capitals`."""
    s2.capitals(RunOnUsb(run), evidence)


@s7_check("usb-arrows", "the arrows, Enter and Backspace of a USB keyboard")
def usb_arrows(run, evidence):
    """As S2's `arrows`, which uses all of them."""
    s2.arrows(RunOnUsb(run), evidence)


@s7_check("usb-other-keys", "every other key of a USB keyboard changes nothing")
def usb_other_keys(run, evidence):
    """As S2's `other-keys`."""
    s2.other_keys(RunOnUsb(run), evidence)


@s7_check("usb-held-keys", "a key held on USB waits, repeats 10 to 30 times a second, and stops")
def usb_held_keys(run, evidence):
    """The emulated USB keyboard says once that the key is down, as a real one does. So minos itself
    must repeat it."""

    def length_now():
        """How many letters stand at the prompt now."""
        row = pc.wait_for_prompt(1).rows[-1].words
        return len(row) - len(prompt(1).words)

    with RunOnUsb(run).start(evidence) as pc:
        session = s2.Session(pc)
        pressed = time.monotonic()
        pc.send_key("m", True)
        time.sleep(max(0, pressed + 0.25 - time.monotonic()))
        looked, early = time.monotonic() - pressed, length_now()
        # On a busy Mac the look may come too late to say anything about the wait.
        if looked < 0.4 and time.monotonic() - pressed < 0.45:
            expect_equal("Letters after a quarter of a second", 1, early)
        time.sleep(max(0, pressed + 1 - time.monotonic()))
        first, began = length_now(), time.monotonic()
        if first < 2:
            raise Failure("The held key did not repeat within a second.")
        time.sleep(2)
        second, ended = length_now(), time.monotonic()
        pc.send_key("m", False)
        rate = (second - first) / (ended - began)
        evidence.note("letters", [early, first, second, f"{rate:.1f} a second"])
        if not 10 <= rate <= 30:
            raise Failure(f"The held key repeated {rate:.1f} times a second.")
        time.sleep(0.2)  # What was on its way when the key came up.
        session.line_becomes("m" * length_now())
        time.sleep(1)
        session.keep("no-more-once-let-go")

        pc.send_key("backspace", True)
        pc.wait_for("the line to be empty", lambda screen: screen.rows[-1] == prompt(1))
        time.sleep(1)
        pc.send_key("backspace", False)
        session.line_becomes("")
        session.keep("backspace-stopped-at-the-prompt")
        session.echo("still here")
        session.keep("typing-goes-on")


@s7_check("usb-overlapping-keys", "keys that overlap on USB come once each and in order")
def usb_overlapping_keys(run, evidence):
    """Each key of a sentence is still down when the next one goes down, as fast typists do it. Two
    equal letters in a row cannot overlap."""
    sentence = "echo a quick brown fox jumps over the lazy dog, 1234567890 times"
    with RunOnUsb(run).start(evidence) as pc:
        session = s2.Session(pc)
        held = None
        for character in sentence:
            key, _ = key_for(character)
            if held == key:
                pc.send_key(held, False)
                held = None
            pc.send_key(key, True)
            if held is not None:
                pc.send_key(held, False)
            held = key
        pc.send_key(held, False)
        session.line_becomes(sentence)
        session.keep("typed")
        session.enter(line(sentence[len("echo ") :]))
        session.keep("answered")


@s7_check("usb-faster-and-in-6-gb", "a USB keyboard of 480 Mb/s, and one in a PC with 6 GB")
def usb_faster_and_in_6_gb(run, evidence):
    """With 6 GB minos's lists for the controller lie above 4 GB, where 32 bits do not reach."""
    for name, words in {
        "480-mbit": keyboard("usb", speed=2),
        "6-gb": [*keyboard("usb"), "-m", "6G"],
    }.items():
        with RunOnUsb(run, *words).start(evidence) as pc:
            session = s2.Session(pc)
            session.echo("Hello, World! It types.")
            session.keep(name)


@s7_check("usb-requests", "what minos asks a keyboard, from the emulator's record of USB")
def usb_requests(run, evidence):
    """Typing cannot show this: the emulated keyboard types the same without it. The bytes are those
    of the standards: USB 2.0, 9.4, and HID 1.11, 7.2."""
    record = run.new_folder() / "record.pcap"
    with RunOnUsb(run, *keyboard("usb", pcap=record)).start(evidence) as pc:
        session = s2.Session(pc)
        session.echo("a")
        asked = requests_of_minos(record)
    evidence.save("requests.txt", "\n".join(f"{one.hex(' ')}  {sent.hex(' ')}" for one, sent in asked).encode())
    descriptions = [request for request, _ in asked if request[1] == 6]
    expect_equal(
        "The descriptions minos asked for: the device's twice, that of its parts twice",
        [bytes([0x80, 6, 0, kind]) for kind in (1, 1, 2, 2)],
        [request[:4] for request in descriptions],
    )
    expect_equal(
        "What minos told the keyboard: its setup, the simple form, changes only, no lights",
        [
            (bytes([0x00, 9, 1, 0, 0, 0, 0, 0]), b""),
            (bytes([0x21, 0x0B, 0, 0, 0, 0, 0, 0]), b""),
            (bytes([0x21, 0x0A, 0, 0, 0, 0, 0, 0]), b""),
            (bytes([0x21, 0x09, 0, 2, 0, 0, 1, 0]), b"\0"),
        ],
        [one for one in asked if one[0][1] != 6],
    )


@s7_check("usb-several-keyboards", "two USB keyboards and PS/2 in turn, and a second controller")
def usb_several_keyboards(run, evidence):
    """Each types while the others are silent, then all of them on one line."""
    words = [*keyboard("one"), *MORE_PORTS, *keyboard("two", bus="more.0")]
    with run.start(evidence, *words) as pc:
        # For `Session` all three are one keyboard; which key goes where is chosen here.
        keyboards = [OneKeyboard(pc, "one"), OneKeyboard(pc, "two"), pc]
        session = s2.Session(pc)
        for number, one in enumerate(keyboards, 1):
            session.pc = one
            session.echo(f"only keyboard {number}")
        session.keep("each-alone")
        sentence = "echo all of them in turn, letter by letter"
        for character, one in zip(sentence, itertools.cycle(keyboards)):
            session.pc = one
            session.type(character)
        session.look()
        session.enter(line(sentence[len("echo ") :]))
        # Shift on one keyboard counts for the others, as on every PC.
        keyboards[0].send_key("shift", True)
        for one in keyboards[1:]:
            one.press("a")
        keyboards[0].send_key("shift", False)
        session.line_becomes("AA")
        session.keep("in-turn")


@s7_check("usb-keys-while-minos-prints", "keys pressed on USB while 100 lines are printed")
def usb_keys_while_minos_prints(run, evidence):
    """Fills the history, prints it, and types on at once."""
    with RunOnUsb(run).start(evidence) as pc:
        session = s2.Session(pc)
        for _ in range(s2.LINES_KEPT):
            session.type("a")
            session.enter(s2.unknown("a"))
        session.look()
        session.type("history")
        pc.press("ret")
        pc.type("echo typed meanwhile")
        lines = ["a"] * (s2.LINES_KEPT - 1) + ["history"]
        session.line_was_run(*s2.history_rows(lines, 2, session.columns))
        session.line_becomes("echo typed meanwhile")
        session.keep("nothing-lost")


# The opening screen.


@s7_check("usb-messages", "the no-keyboard message, and no message when all is well")
def usb_messages(run, evidence):
    """The whole screen before any key is pressed. The other messages are in `s7_hardware.py`."""
    mouse, tablet = device("usb-mouse"), device("usb-tablet")
    all_is_well = {
        "with-ps2-alone": [],
        "with-usb-alone": [*NO_PS2, *keyboard("usb")],
        "with-everything": [*keyboard("usb"), *mouse, *tablet],
        "with-ps2-and-a-tablet": tablet,
    }
    without = {
        "without-any": NO_PS2,
        "with-only-a-mouse": [*NO_PS2, *mouse],
        "with-only-a-tablet": [*NO_PS2, *tablet],
    }
    for message, cases in (([], all_is_well), (NO_KEYBOARD, without)):
        for name, words in cases.items():
            with run.start(evidence, *words) as pc:
                pc.expect(name, OPENING + message + [prompt(1)], START_LIMIT)
                time.sleep(1)  # Nothing is added once the prompt is there.
                pc.expect(f"{name}-a-second-later", OPENING + message + [prompt(1)])


# The end of a session.


@s7_check("usb-restart-and-switch-off", "`reboot` and `shutdown` typed on a USB keyboard")
def usb_restart_and_switch_off(run, evidence):
    """After the restart the same keyboard types, and the history is empty."""
    with RunOnUsb(run, *NO_PS2, *keyboard("usb")).start(evidence) as pc:
        pc.wait_for_prompt(1, START_LIMIT)
        pc.run("echo before")
        pc.wait_for_prompt(2)
        pc.type("reboot")
        typed = prompt(2, "reboot")
        pc.wait_for("the typed reboot", lambda screen: screen.rows[-1] == typed)
        pc.press("ret")
        pc.expect("back", OPENING + [prompt(1)], START_LIMIT)
        if "RESET" not in pc.events:
            raise Failure(f"The emulator reports no restart, only {pc.events}.")
        pc.run("history")
        listed = line((f"{1:>5}", MARK), "   history", column=0)
        answered = [prompt(1, "history", cursor=""), listed, EMPTY_ROW, prompt(2)]
        pc.expect("history-is-empty", OPENING + answered)
        pc.run_last("shutdown")
        expect_equal("The emulator's exit code", 0, pc.wait_for_end(START_LIMIT))


@s7_check("usb-crash", "each of the three crashes, typed on a USB keyboard")
def usb_crash(run, evidence):
    """The message is S6's, and stays the same while keys are pressed."""
    for command, message in s6.expected_messages(run).items():
        with s6.start_crash_test(run, evidence, *NO_PS2, *keyboard("usb")) as started:
            pc = OneKeyboard(started, "usb")
            pc.run(command)
            pc.expect(command.replace(" ", "-"), message)
            before, shown = pc.picture(), time.monotonic()
            pc.run("help")
            pc.press("up")
            time.sleep(max(0, shown + s6.STAYS_FOR - time.monotonic()))
            if pc.picture() != before:
                raise Failure(f"The message changed within {s6.STAYS_FOR} seconds.")
            s6.expect_no_restart(started)


@s7_check("usb-disks-unchanged", "all eleven commands typed on USB leave both disks as they were")
def usb_disks_unchanged(run, evidence):
    """As S1's `disks-unchanged`."""
    s1.disks_unchanged(RunOnUsb(run), evidence)


@s7_check("usb-memory", "`memory` adds up with two USB keyboards attached")
def usb_memory(run, evidence):
    """What the driver took for itself counts as used."""
    words = [*keyboard("usb"), *keyboard("two")]
    with RunOnUsb(run, *words).start(evidence) as pc:
        pc.wait_for_prompt(1, START_LIMIT)
        pc.run("memory")
        rows = pc.wait_for_prompt(2).rows
        pc.save_look("memory")
    amounts = [int(number) for row in rows for number in re.findall(r"(\d+) MB", row.words)]
    evidence.note("total, used and free", amounts)
    total, used, free = amounts
    if used <= 0 or used + free != total:
        raise Failure(f"{used} MB used and {free} MB free are not {total} MB.")


# The USB test copy. Every place, word and colour of its screen.

STICK = device_rows("1-1", "46f4:0001", "super", "8.6.80", "No keyboard")
"""The stick minos starts from, always in the first port of the README's controller."""
KEYBOARD_KIND = ("0627:0001", "full", "3.1.1", "Ready as a keyboard")
"""The emulated keyboard at 12 Mb/s, in the lower part of the columns."""


def readmes_controller(ports, after=None):
    """The rows of the README's own controller, with these ports in use."""
    return controller_rows(
        1, "00:02.0", "1b36:000d", "Ready, 8 ports", ports_in_use(ports, after)
    )


def expect_screen(pc, name, expected):
    """Waits until the whole screen is this one, and keeps its picture."""
    pc.expect(name, expected)


@s7_check("usb-test-copy", "the test copy's whole screen, and what it says about each key")
def usb_test_copy(run, evidence):
    """A keyboard, a tablet and the stick. No key is pressed until it has finished."""
    words = [*keyboard("usb"), *device("usb-tablet", usb_version=1)]
    with start_test_copy(run, evidence, *words) as pc:
        devices = [
            *STICK,
            *device_rows("1-6", *KEYBOARD_KIND),
            *device_rows("1-7", "0627:0001", "full", "3.0.0", "May be a keyboard"),
        ]

        def shows(name, usb, ps2):
            """Compares the screen after some keys: what the lines of both keyboards say."""
            rows = [keyboard_row("PS/2", *ps2), keyboard_row("1-6", *usb)]
            controllers = readmes_controller([1, 6, 7])
            expect_screen(pc, name, finished_screen(controllers, devices, rows, ready=1))

        wait_until_finished(pc)
        shows("finished", (), ())
        usb = OneKeyboard(pc, "usb")
        usb.press("a")
        shows("a", (2, "00 00 04 00 00 00 00 00", "a"), ())
        usb.press("shift", "a")
        shows("shift-and-a", (6, "02 00 04 00 00 00 00 00", "A"), ())
        usb.press("ret")
        shows("enter", (8, "00 00 28 00 00 00 00 00", "Enter"), ())
        usb.press("f1")
        shows("f1", (10, "00 00 3a 00 00 00 00 00", "nothing"), ())
        pc.press("a")
        shows("ps2-a", (10, "00 00 3a 00 00 00 00 00", "nothing"), (2, "1e", "a"))
        pc.press("up")
        shows("ps2-up", (10, "00 00 3a 00 00 00 00 00", "nothing"), (4, "e0 48", "Up"))

        # Pulled out, its row says so. The devices stay as they were on the first photo.
        pc.ask("device_del", id="usb")
        rows = [
            keyboard_row("PS/2", 4, "e0 48", "Up"),
            keyboard_row("1-6", 10, problem="pulled out"),
        ]
        controllers = readmes_controller([1, 6, 7])
        expect_screen(pc, "pulled-out", finished_screen(controllers, devices, rows, ready=1))


MANY = [
    (keyboard("k1", bus="more.0", port=1), KEYBOARD_KIND),
    (device("usb-mouse", bus="more.0", port=2), ("0627:0001", "high", "3.1.2", "No keyboard")),
    (device("usb-tablet", bus="more.0", port=3), ("0627:0001", "high", "3.0.0", "May be a keyboard")),
    (device("usb-hub", bus="more.0", port=4), ("0409:55aa", "full", "9.0.0", "No keyboard")),
    (keyboard("k2", speed=2, bus="more.0", port=5), ("0627:0001", "high", "3.1.1", "Ready as a keyboard")),
    (device("usb-wacom-tablet", bus="more.0", port=6), None),
    (device("usb-ccid", bus="more.0", port=7), None),
    (device("usb-mouse", usb_version=1, bus="more.0", port=8), ("0627:0001", "full", "3.1.2", "No keyboard")),
]
