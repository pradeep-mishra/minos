"""S7: a USB keyboard types, or minos shows why not. Everything here is seen from outside: keys on
emulated USB keyboards, the screen, and what was sent over USB.

What needs a look into the running PC, such as devices that answer wrongly, is in `s7_hardware.py`.
Times and answers no emulator gives are tested on the Mac, in the shared library's tests.
"""

import itertools
import re
import time
from contextlib import contextmanager

from checks import s1, s2, s6
from checks.s1 import OPENING
from kit.checks import PROGRAMS, Failure, Stage, check, expect_equal
from kit.emulator import START_LIMIT, Emulator, key_for
from kit.picture import Picture
from kit.project import readme_command
from kit.screen import EMPTY_ROW, MARK, QUIET, line, prompt, read
from kit.usb import (
    LISTEN_LIMIT,
    MORE_PORTS,
    NO_PS2,
    USB_TEST,
    OneKeyboard,
    RunOnUsb,
    controller_rows,
    device,
    device_rows,
    display_of,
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


QUARTER_SECOND = (0.25, 0.45)
"""When `usb-held-keys` looks for the first time at a line whose key is held, in seconds after the
key went down, and when that look would be too late to say anything about the wait. The key must
have typed once by then and not again."""
WITHIN_A_SECOND = (0.95, 1)
"""The same for its second look. The key must repeat within 1 second, so only what stands there
before the second is over counts. A PC that repeats later has nothing to show yet."""
TRIES_TO_LOOK_IN_TIME = 20
"""How often it tries to make both looks in time before it gives up."""


@s7_check(
    "usb-held-keys",
    "a key held on USB waits, repeats within 1 second, 10 to 30 times a second, and stops",
)
def usb_held_keys(run, evidence):
    """The emulated USB keyboard says once that the key is down, as a real one does. So minos itself
    must repeat it."""

    def length_now():
        """How many letters stand at the prompt now."""
        row = pc.wait_for_prompt(1).rows[-1].words
        return len(row) - len(prompt(1).words)

    def letters_at_both_looks():
        """Presses the key and holds it. How many letters there are at each look. None if the Mac
        was too busy to look in time, or to show even the first letter by the first look: that says
        nothing about how long minos waits.

        The PC stands still while its screen is read, and so does its clock. That time does not
        count, so the key counts as pressed that much later."""
        pressed = time.monotonic()
        pc.send_key("m", True)
        found = []
        for wanted, too_late in (QUARTER_SECOND, WITHIN_A_SECOND):
            time.sleep(max(0, pressed + wanted - time.monotonic()))
            pc.ask("stop")
            stopped = time.monotonic()
            passed = stopped - pressed
            letters = length_now()
            evidence.note("letters so far", [f"{passed:.3f} s", letters])
            pressed += time.monotonic() - stopped
            pc.ask("cont")
            if passed >= too_late or letters == 0 and not found:
                return None
            found.append(letters)
        return found

    with RunOnUsb(run).start(evidence) as pc:
        session = s2.Session(pc)
        for _ in range(TRIES_TO_LOOK_IN_TIME):
            found = letters_at_both_looks()
            if found is not None:
                break
            pc.send_key("m", False)
            time.sleep(0.5)  # What was on its way when the key came up.
            for _ in range(length_now()):
                pc.press("backspace")
        else:
            raise Failure("The Mac was too busy to see how long a held key waits. Try again.")
        early, in_time = found
        expect_equal("Letters after a quarter of a second", 1, early)
        if in_time < 2:
            raise Failure("The held key did not repeat within a second.")
        first, began = length_now(), time.monotonic()
        time.sleep(2)
        second, ended = length_now(), time.monotonic()
        pc.send_key("m", False)
        rate = (second - first) / (ended - began)
        evidence.note("letters", [early, in_time, first, second, f"{rate:.1f} a second"])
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
    listed = [f"{request.hex(' ')}  {sent.hex(' ')}" for request, sent in asked]
    evidence.save("requests.txt", "\n".join(listed).encode())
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


MORE_CONTROLLERS = 7
"""How many USB controllers `usb-memory` adds: with the README's own, as many as minos looks at."""
MOST_PORTS = 15
"""The most ports for USB 2 devices the emulator gives a controller."""


@s7_check("usb-memory", "`memory` counts what the USB driver takes for each device as used")
def usb_memory(run, evidence):
    """More than a hundred mice are plugged in while minos runs. The controller must keep a
    description of each, and lists to talk to it, and these are of whole pages: together more than a
    megabyte. So `Used` must grow and `Free` shrink by as much. As long as nothing is plugged in,
    neither may change."""
    names = [f"more{number}" for number in range(MORE_CONTROLLERS)]
    words = keyboard("usb")
    for name in names:
        words += device("qemu-xhci", id=name, p2=MOST_PORTS, p3=1)
    prompts = itertools.count(1)

    def amounts():
        """What `memory` says now: total, used and free."""
        number = next(prompts)
        pc.wait_for_prompt(number, START_LIMIT)
        pc.run("memory")
        rows = pc.wait_for_prompt(number + 1).rows[-5:]
        found = [int(amount) for row in rows for amount in re.findall(r"(\d+) MB$", row.words)]
        evidence.note("total, used and free", found)
        total, used, free = found
        if used <= 0 or used + free != total:
            raise Failure(f"{used} MB used and {free} MB free are not {total} MB.")
        return total, used, free

    with RunOnUsb(run, *words).start(evidence) as pc:
        before = amounts()
        time.sleep(1)
        expect_equal("The amounts while nothing is plugged in", before, amounts())
        for name in names:
            for port in range(1, MOST_PORTS + 1):
                pc.ask("device_add", driver="usb-mouse", bus=f"{name}.0", port=str(port))
        deadline = time.monotonic() + LISTEN_LIMIT
        while (after := amounts())[1] == before[1]:
            if time.monotonic() > deadline:
                raise Failure("What minos took for a hundred devices does not count as used.")
            time.sleep(1)
        pc.save_look("after")
    grown = after[1] - before[1]
    expect_equal("The total", before[0], after[0])
    expect_equal("What became less free", grown, before[2] - after[2])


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
            pc.expect(name, finished_screen(controllers, devices, rows, ready=1))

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
        pc.expect("pulled-out", finished_screen(controllers, devices, rows, ready=1))


def expect_nothing_more(pc, seconds):
    """Fails if the screen changes within this time."""
    before = pc.picture()
    time.sleep(seconds)
    pc.save_look(f"{seconds}-seconds-later")
    if pc.picture() != before:
        raise Failure(f"The screen changed within {seconds} seconds.")


MOUSE = ("0627:0001", "full", "3.1.2", "No keyboard")
CARD_READER = ("08e6:4433", "full", "11.0.0", "No keyboard")
FASTER_KEYBOARD = ("0627:0001", "high", "3.1.1", "Ready as a keyboard")
"""Three more of the emulator's devices, in the lower part of the columns."""


def on_more(port, words):
    """The words for a device, put on a port of the controller `MORE_PORTS` adds."""
    return [*words[:-1], f"{words[-1]},bus=more.0,port={port}"]


def name_on_more(port):
    """What minos calls that port. The controller counts its 15 fast ports first."""
    return f"2-{15 + port}"


def second_controller(in_use):
    """The rows of the controller with 30 ports. The list of those in use takes two rows if it is
    long."""
    ports = [15 + port for port in in_use]
    words, below = ports_in_use(ports), []
    while len(words) > 67:
        cut = words.rindex(" ", 0, 68)
        below.append(words[:cut])
        words = words[cut + 1 :]
    return controller_rows(2, "00:03.0", "1b36:000d", "Ready, 30 ports", *below, words)


STAYS_FOR = 300
"""Seconds after which a finished screen must be the same, without a key."""


@s7_check("usb-photo-large", "eight more devices at 2560x1600, and the same screen 5 minutes later")
def usb_photo_large(run, evidence):
    """Of every kind the emulator offers, on a controller of their own."""
    devices = [
        (keyboard("one"), KEYBOARD_KIND),
        (device("usb-mouse", usb_version=1), MOUSE),
        (device("usb-tablet"), ("0627:0001", "high", "3.0.0", "May be a keyboard")),
        (device("usb-hub"), ("0409:55aa", "full", "9.0.0", "No keyboard")),
        (keyboard("two", speed=2), FASTER_KEYBOARD),
        (device("usb-wacom-tablet"), ("056a:0000", "full", "3.1.2", "No keyboard")),
        (device("usb-ccid"), CARD_READER),
        (device("usb-mouse"), ("0627:0001", "high", "3.1.2", "No keyboard")),
    ]
    words = [*MORE_PORTS, *s2.size_words(2560, 1600)]
    rows = list(STICK)
    for port, (its_words, shown) in enumerate(devices, 1):
        words += on_more(port, its_words)
        rows += device_rows(name_on_more(port), *shown)
    keyboards = [keyboard_row(name) for name in ("PS/2", name_on_more(1), name_on_more(5))]
    controllers = [*readmes_controller([1]), *second_controller(range(1, 9))]
    with start_test_copy(run, evidence, *words) as pc:
        screen = wait_until_finished(pc)
        pc.expect("all-there", finished_screen(controllers, rows, keyboards, ready=2))
        expect_equal("Rows on the screen, of letters 16x32", 43, screen.row_count)
        expect_nothing_more(pc, STAYS_FOR)


@s7_check("usb-photo-crowded", "14 devices at 1280x800: the count of those left out is right")
def usb_photo_crowded(run, evidence):
    """The two keyboards stand last, and must be there all the same."""
    kinds = [(device("usb-ccid"), CARD_READER), (device("usb-mouse", usb_version=1), MOUSE)] * 5
    kinds += [(device("usb-tablet"), ("0627:0001", "high", "3.0.0", "May be a keyboard"))]
    kinds += [(keyboard("one"), KEYBOARD_KIND), (keyboard("two", speed=2), FASTER_KEYBOARD)]
    words = list(MORE_PORTS)
    all_rows = [STICK]
    for port, (its_words, shown) in enumerate(kinds, 1):
        words += on_more(port, its_words)
        all_rows.append(device_rows(name_on_more(port), *shown))
    keyboards = [keyboard_row(name) for name in ("PS/2", name_on_more(12), name_on_more(13))]
    controllers = [*readmes_controller([1]), *second_controller(range(1, 14))]
    with start_test_copy(run, evidence, *words) as pc:
        screen = wait_until_finished(pc)
        # Which of those that are no keyboard are shown is minos's choice. How many is not: as many
        # as fit.
        shown = [rows for rows in all_rows if rows[0] in screen.rows]
        left_out = [rows for rows in all_rows if rows[0] not in screen.rows]
        if any("No keyboard" not in rows[0].words for rows in left_out):
            raise Failure("A device that is or may be a keyboard was left out.")
        count = line((f"{len(left_out)} more devices are left out.", QUIET))
        devices = [*itertools.chain(*shown), count]
        expected = finished_screen(controllers, devices, keyboards, ready=2)
        pc.expect("some-left-out", expected)
        expect_equal("Rows used", screen.row_count, len(expected))


def plug_in(pc, name):
    """Plugs a USB keyboard in while the PC runs. Its display is there already."""
    settings = {"id": name, "display": display_of(name), "usb_version": 1}
    pc.ask("device_add", driver="usb-kbd", **settings)


@s7_check("usb-photo-plugged-in-late", "a keyboard plugged in while minos listens counts")
def usb_photo_plugged_in_late(run, evidence):
    """And one plugged in once minos has finished changes nothing on the screen."""
    displays = [device("bochs-display", id=display_of(name)) for name in ("usb", "later")]
    with start_test_copy(run, evidence, *itertools.chain(*displays)) as pc:
        listening = in_columns(
            (0, 13), [("Now", QUIET), ("All ports: listening for late devices", MARK)], mark=True
        )
        pc.wait_for("minos to listen", lambda screen: listening in screen.rows, START_LIMIT)
        plug_in(pc, "usb")
        screen = wait_until_finished(pc)
        # It comes 1 to 2 seconds after the start, so it may or may not be late.
        numbers, speed, kinds, result = KEYBOARD_KIND
        if any("a keyboard, late" in row.words for row in screen.rows):
            result += ", late"
        devices = [*STICK, *device_rows("1-6", numbers, speed, kinds, result)]
        rows = [keyboard_row("PS/2"), keyboard_row("1-6")]
        controllers = readmes_controller([1], after=[1, 6])
        pc.expect("listed", finished_screen(controllers, devices, rows, ready=1))
        plug_in(pc, "later")
        expect_nothing_more(pc, 5)
        OneKeyboard(pc, "usb").press("a")
        rows[1] = keyboard_row("1-6", 2, "00 00 04 00 00 00 00 00", "a")
        pc.expect("the-first-still-types", finished_screen(controllers, devices, rows, ready=1))


@s7_check("usb-photo-controllers", "an empty second controller, an old one, a guard that is off")
def usb_photo_controllers(run, evidence):
    """The emulator's memory guard is off unless somebody switches it on. A keyboard types all the
    same."""
    words = [*device("ich9-usb-ehci1"), *device("qemu-xhci"), *device("intel-iommu")]
    controllers = [
        *readmes_controller([1, 6]),
        *controller_rows(2, "00:04.0", "1b36:000d", "Ready, 8 ports", ports_in_use([])),
        *controller_rows(3, "00:03.0", "8086:293a", "A kind minos does not use"),
    ]
    guard = [guard_row(0xFED90000, "00000000/0", "Off")]
    with start_test_copy(run, evidence, *words, *on_readmes("one")) as pc:
        wait_until_finished(pc)
        devices = [*STICK, *device_rows("1-6", *KEYBOARD_KIND)]
        rows = [keyboard_row("PS/2"), keyboard_row("1-6")]
        pc.expect("finished", finished_screen(controllers, devices, rows, ready=1, guard=guard))


def on_readmes(name):
    """A keyboard on the README's own controller, for a PC with more than one."""
    words = keyboard(name)
    return [*words[:-1], f"{words[-1]},bus=usb-bus.0"]


@contextmanager
def with_another_stick(run, evidence, change):
    """Starts the test copy in a PC whose controller or stick is another one. Words added to the
    README's command cannot take either away. So the emulator is asked for the words it was started
    with, and started again with some of them changed."""
    with start_test_copy(run, evidence) as pc:
        listed = run.command(["ps", "-ww", "-o", "command=", "-p", str(pc.process.pid)]).stdout
    words = listed.split()
    for name in ("-qmp", "-display"):  # The kit adds these itself.
        place = words.index(name)
        del words[place : place + 2]
    for old, new in change.items():
        expect_equal(f"How often the emulator was given {old}", 1, words.count(old))
        words[words.index(old)] = new
    with Emulator(words, run.project, str(run.new_folder()), evidence) as pc:
        yield pc


@s7_check("usb-photo-nothing", "a PC with nothing on USB, and one without a USB 3 controller")
def usb_photo_nothing(run, evidence):
    """In the first minos starts from a built-in disk, in the second from a USB 2 controller."""
    stick = "usb-storage,drive=stick,bootindex=0"
    ps2 = [keyboard_row("PS/2")]
    disk = {stick: "nvme,drive=stick,serial=1,bootindex=0"}
    with with_another_stick(run, evidence, disk) as pc:
        wait_until_finished(pc)
        nothing = [line("Nothing is plugged into USB.")]
        pc.expect("nothing", finished_screen(readmes_controller([]), nothing, ps2, ready=0))
    with with_another_stick(run, evidence, {"qemu-xhci": "usb-ehci"}) as pc:
        wait_until_finished(pc)
        controllers = [
            *controller_rows(1, "00:02.0", "8086:24cd", "A kind minos does not use"),
            line("This PC has no USB 3 controller."),
        ]
        pc.expect("no-controller", finished_screen(controllers, None, ps2, ready=0))


# On the Mac.


@check(
    "usb-screens-drawn-on-the-mac",
    "S7",
    "every chosen picture of the test copy, the messages and the crash, drawn and compared",
    stage=Stage.ON_THE_MAC,
    reached_by=("Cargo.toml", "Cargo.lock", "shared/", "proof/shared-library-tests/"),
)
def usb_screens_drawn_on_the_mac(run, evidence):
    """The shared library's tests play a PC like the Legion and compare each screen with the picture
    that was chosen for it. Here they also leave their pictures, for whoever wants to look."""
    folder = run.new_folder()
    tests = ["cargo", "test", "-p", "shared-library-tests", "--test", "usb_test_screen"]
    result = run.command(["env", f"MINOS_PICTURE_FOLDER={folder}", *tests])
    if result.returncode != 0:
        raise Failure(result.stdout)
    expected = run.project / "proof" / "shared-library-tests" / "tests" / "chosen_screens"
    drawn = sorted(folder.glob("*.ppm"))
    for file in drawn:
        picture = Picture.from_ppm(file.read_bytes())
        evidence.save(f"{file.stem}.png", picture.to_png())
        # Read once more by the kit's own reader, which knows nothing of the tests'.
        chosen = (expected / f"{file.stem}.txt").read_text().partition("---\n")[0].rstrip()
        expect_equal(f"The words of {file.stem}", chosen, read(picture).words())
    names = {file.stem for file in expected.glob("*.txt")}
    expect_equal("The pictures", names, {file.stem for file in drawn})


@check(
    "usb-readme",
    "S7",
    "the README's part about USB keyboards, the test copy and both messages",
    stage=Stage.ON_THE_MAC,
    reached_by=("README.md",),
)
def usb_readme(run, evidence):
    """Looks for what S7 asks the README to say. Whether it reads well is for the reviewer."""
    file = run.project / "README.md"
    words = " ".join(file.read_text().split())
    for phrase in [
        NO_KEYBOARD[0].words.strip(),
        "minos could not make a USB keyboard ready.",
        "minos could not make a USB device ready.",
        "minos could not start a USB controller.",
        "image/minos-usb-test.img",
        "boot protocol",
        "Press the A key three times",
        "photograph the screen again",
    ]:
        if phrase not in words:
            raise Failure(f'The README lacks "{phrase}".')
    for gone in ["USB keyboards do not work", "minos does not support it. Switch off"]:
        if gone in words:
            raise Failure(f'The README still says "{gone}".')
    readme_command(USB_TEST, file)
    evidence.note("found", "all phrases")
