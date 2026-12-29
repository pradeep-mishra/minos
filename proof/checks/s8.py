"""S8: USB keyboards come and go while minos runs, also behind hubs, and show Caps Lock on their
light. Everything here is seen from outside: devices that are plugged in and pulled out, keys, the
screen, and what was sent over USB.

A key is never sent to a USB keyboard that has been pulled out: the emulator would give it to the
PS/2 keyboard, and it would type there. The emulator's hubs all run at 12 Mb/s, so a hub that
translates for slower devices is only tested on the Mac, in the shared library's tests.
"""

import re
import time

from checks import s2
from checks.s1 import OPENING
from checks.s7 import KEYBOARD_KIND, NO_KEYBOARD, STICK, readmes_controller
from checks.s7_hardware import FIRST, changed
from kit.checks import PROGRAMS, Failure, check, expect_equal
from kit.debugging import STALLED, is_lights
from kit.emulator import START_LIMIT
from kit.project import readme_command
from kit.screen import TYPED, prompt
from kit.usb import (
    NO_PS2,
    OneKeyboard,
    device,
    device_rows,
    displays,
    finished_screen,
    hub,
    in_columns,
    keyboard,
    keyboard_row,
    lights_set,
    plug_hub_in,
    plug_in,
    pull_out,
    start_test_copy,
    wait_until_finished,
)

REACHED_BY = PROGRAMS + (
    "README.md",
    "proof/checks/s1.py",
    "proof/checks/s2.py",
    "proof/checks/s7.py",
    "proof/checks/s7_hardware.py",
)
"""Files whose change can turn a check of this file. It uses what the other four know."""


TRY_HUBS = "### Try a hub, and plugging in while minos runs"
"""The README's heading over the command for that."""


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


# Hubs. Behind one that is in the emulator's port 2, port 1 is called `2.1`.


@s8_check(
    "usb-behind-a-hub",
    "keyboards behind a hub there at the start, one added later, and a second hub on the first",
)
def usb_behind_a_hub(run, evidence):
    """A line is half typed on the PS/2 keyboard meanwhile, and nothing else on the screen changes."""
    there = [*hub("hub", "2"), *keyboard("one", port="2.1"), *displays("two", "three")]
    with run.start(evidence, *there) as pc:
        session = s2.Session(pc)
        session.type("echo half")
        session.look()
        types_in_time(session, evidence, "one", time.monotonic())
        since = time.monotonic()
        plug_in(pc, "two", port="2.8")
        types_in_time(session, evidence, "two", since)
        since = time.monotonic()
        plug_hub_in(pc, "second", "2.3")
        plug_in(pc, "three", port="2.3.4")
        types_in_time(session, evidence, "three", since)
        session.keep("hub-on-hub")
        pull_out(pc, "three")
        since = time.monotonic()
        plug_in(pc, "three", port="2.5")
        types_in_time(session, evidence, "three", since)
        # Every kind of character, as on a keyboard straight on the PC.
        session.pc = OneKeyboard(pc, "three")
        session.type(" of it: ~!@#$%^&*()_+ QWERTY {}|")
        session.pc = OneKeyboard(pc, "one")
        session.type(' 0123456789 <>?":')
        session.enter(s2.line('half of it: ~!@#$%^&*()_+ QWERTY {}| 0123456789 <>?":'))
        session.keep("answered")


@s8_check(
    "usb-in-and-out-quickly",
    "a keyboard goes in and out of a hub port so fast that no try ends, and types once it stays",
)
def usb_in_and_out_quickly(run, evidence):
    """Many times in a row, and the times in between differ, so that each step of a try is the one
    that breaks off somewhere. Never is it out for a whole second."""
    words = [*hub("hub", "2"), *displays("usb")]
    with run.start(evidence, *words) as pc:
        session = s2.Session(pc)
        for rounds, stays_in, stays_out in (
            (6, 0.12, 0.2),
            (12, 0.11, 0.1),
            (12, 0.12, 0.2),
            (12, 0.13, 0.2),
            (12, 0.12, 0.4),
        ):
            for _ in range(rounds):
                plug_in(pc, "usb", port="2.1")
                time.sleep(stays_in)
                pull_out(pc, "usb")
                time.sleep(stays_out)
            evidence.note("seconds in, seconds out", [stays_in, stays_out])
            plug_in(pc, "usb", port="2.1")
            types_in_time(session, evidence, "usb", time.monotonic())
            pull_out(pc, "usb")
        session.keep("typed-each-time")


@s8_check(
    "usb-hub-out-and-in",
    "a hub pulled out takes only its own keyboards away; in again, they type",
)
def usb_hub_out_and_in(run, evidence):
    """One of them is behind a second hub, and holds a key when the first is pulled out."""
    names = ("behind", "further")
    straight = keyboard("straight", port="4")
    with run.start(evidence, *straight, *displays(*names)) as pc:
        session = s2.Session(pc)
        session.type("echo half")
        session.look()
        for port in ("2", "3", "2"):
            since = time.monotonic()
            plug_hub_in(pc, "hub", port)
            plug_in(pc, "behind", port=f"{port}.1")
            types_in_time(session, evidence, "behind", since)
            since = time.monotonic()
            plug_hub_in(pc, "second", f"{port}.2")
            plug_in(pc, "further", port=f"{port}.2.1")
            types_in_time(session, evidence, "further", since)

            OneKeyboard(pc, "further").send_key("m", True)
            begin = prompt(1, session.typed + "mmm", "").words
            pc.wait_for(
                "the held key to repeat",
                lambda screen, begin=begin: screen.rows[-1].words.startswith(begin),
            )
            pull_out(pc, "hub")
            time.sleep(STILL_ON_THE_WAY)
            row = pc.wait_for_prompt(1).rows[-1].words
            before = session.typed
            repeated = len(row) - len(prompt(1, before).words)
            session.line_becomes(before + "m" * repeated)
            time.sleep(1)
            session.keep(f"no-more-from-port-{port}")
            for session.pc in (OneKeyboard(pc, "straight"), pc):
                session.expect_nothing_changed()
            session.backspace(repeated)
            session.look()
        session.enter(s2.line("half"))
        session.keep("the-others-go-on")


@s8_check(
    "usb-hub-50-times",
    "a hub with a keyboard on it goes out and in 50 times, and takes no more memory than after 10",
)
def usb_hub_50_times(run, evidence):
    """A device takes 16 KB. Were they never used again, the 80 more devices would show as 1 MB or
    2."""
    with run.start(evidence, *displays("usb")) as pc:
        session = s2.Session(pc)

        def rounds(count):
            """Plugs both in and pulls the hub out so many times. The keyboard must type each time."""
            for _ in range(count):
                since = time.monotonic()
                plug_hub_in(pc, "hub", "2")
                plug_in(pc, "usb", port="2.1")
                types_in_time(session, evidence, "usb", since)
                pull_out(pc, "hub")

        rounds(10)
        after_10 = amounts(session)
        rounds(40)
        after_50 = amounts(session)
        evidence.note("memory", [after_10, after_50])
        expect_equal("What `memory` says", after_10, after_50)


# The light for Caps Lock.


@s8_check(
    "usb-caps-lock-light",
    "Caps Lock lights up on every USB keyboard, whichever one switched it, also on a later one",
)
def usb_caps_lock_light(run, evidence):
    """What the emulator's record says each keyboard was told: 2 is on, 0 is off."""
    folder = run.new_folder()
    records = {name: folder / f"{name}.pcap" for name in ("one", "two", "later")}
    words = [
        *keyboard("one", port="2", pcap=records["one"]),
        *hub("hub", "3"),
        *keyboard("two", port="3.1", pcap=records["two"]),
        *displays("later"),
    ]
    told = {"one": [0], "two": [0]}
    with run.start(evidence, *words) as pc:
        session = s2.Session(pc)

        def expect_lights(after):
            """Waits until each record says what it must."""
            deadline = time.monotonic() + READY_LIMIT
            while True:
                seen = {name: lights_set(records[name]) for name in told}
                if seen == told or time.monotonic() > deadline:
                    break
                time.sleep(0.05)
            evidence.note(f"lights after {after}", seen)
            expect_equal(f"What the keyboards were told of their lights after {after}", told, seen)

        def caps_lock(keys, light, after):
            """Presses it, and expects the light and what a letter then looks like."""
            keys.press("caps_lock")
            for lights in told.values():
                lights.append(light)
            expect_lights(after)
            keys.press("a")
            session.line_becomes(session.typed + ("A" if light else "a"))
            session.look()

        expect_lights("the start")
        for name in ("one", "two"):
            caps_lock(OneKeyboard(pc, name), 2, f"Caps Lock on {name}")
            caps_lock(OneKeyboard(pc, name), 0, f"Caps Lock on {name} again")
        caps_lock(pc, 2, "Caps Lock on PS/2")
        plug_in(pc, "later", port="4", pcap=str(records["later"]))
        told["later"] = [2]
        time.sleep(READY_LIMIT)
        expect_lights("one more was plugged in")
        caps_lock(OneKeyboard(pc, "later"), 0, "Caps Lock on the later one")
        caps_lock(pc, 2, "Caps Lock on PS/2 again")
        session.keep("typed")


@s8_check(
    "usb-light-refused",
    "a keyboard that refuses to be told about its light still types",
)
def usb_light_refused(run, evidence):
    """The emulated one never does, so the controller's answer is changed to the number for a refusal
    before minos reads it. That this happened is looked at too."""
    refused = []

    def change(_, asked):
        """Refuses the light of the first keyboard."""
        if asked.port == FIRST and is_lights(asked):
            refused.append(asked.step)
            return STALLED
        return None

    with changed(run, evidence, change, *keyboard("one"), *NO_PS2) as (pc, listener):
        session = s2.Session(pc)
        listener.end()
        expect_equal("How often the light was refused", 1, len(refused))
        session.pc = OneKeyboard(pc, "one")
        session.echo("still here")
        session.pc.press("caps_lock")
        session.type("echo ")
        session.line_becomes("ECHO ")
        session.look()
        session.pc.press("caps_lock")
        session.backspace(5)
        session.echo("and here")
        session.keep("typed")


# The USB test copy.


@s8_check(
    "usb-photo-hubs",
    "test copy: hubs, and the keyboards behind them with the ports that lead there",
)
def usb_photo_hubs(run, evidence):
    """And a keyboard and a hub plugged in once it has finished change nothing."""
    words = [
        *hub("hub", "2"),
        *keyboard("one", port="2.1"),
        *device("usb-mouse", port="2.2", usb_version=1),
        *hub("second", "2.3"),
        *keyboard("two", port="2.3.1"),
        *hub("third", "2.3.8"),
        *keyboard("three", port="2.3.8.4"),
        *keyboard("straight", port="3"),
        *displays("later"),
        *s2.size_words(2560, 1600),  # On the README's screen not all of them have room.
    ]
    a_hub = ("0409:55aa", "full", "9.0.0", "A hub with 8 ports")
    # A name of more than 8 letters has a row of its own, in both tables.
    long_name = "1-6.3.8.4"
    devices = [
        *STICK,
        *device_rows("1-6", *a_hub),
        *device_rows("1-6.1", *KEYBOARD_KIND),
        *device_rows("1-6.2", "0627:0001", "full", "3.1.2", "No keyboard"),
        *device_rows("1-6.3", *a_hub),
        *device_rows("1-6.3.1", *KEYBOARD_KIND),
        *device_rows("1-6.3.8", *a_hub),
        in_columns((0,), [long_name]),
        *device_rows("", *KEYBOARD_KIND),
        *device_rows("1-7", *KEYBOARD_KIND),
    ]
    with start_test_copy(run, evidence, *words) as pc:
        controllers = readmes_controller([1, 6, 7])

        def shows(name, **sent):
            """Compares the whole screen: `sent` is what came from the keyboards."""
            rows = [
                keyboard_row("PS/2"),
                keyboard_row("1-6.1", *sent.get("one", ())),
                keyboard_row("1-6.3.1", *sent.get("two", ())),
                in_columns((0,), [(long_name, TYPED)]),
                keyboard_row("", *sent.get("three", ())),
                keyboard_row("1-7"),
            ]
            pc.expect(name, finished_screen(controllers, devices, rows, ready=4))

        wait_until_finished(pc)
        shows("finished")
        OneKeyboard(pc, "one").press("a")
        shows("a", one=(2, "00 00 04 00 00 00 00 00", "a"))
        OneKeyboard(pc, "three").press("b")
        sent = {
            "one": (2, "00 00 04 00 00 00 00 00", "a"),
            "three": (2, "00 00 05 00 00 00 00 00", "b"),
        }
        shows("b", **sent)
        plug_hub_in(pc, "late", "4")
        plug_in(pc, "later", port="4.1")
        time.sleep(3)
        shows("nothing-is-added", **sent)


# The README.


@s8_check(
    "usb-readme-hubs",
    "the README's way to try a hub and plugging in, order by order, and what it says of both",
)
def usb_readme_hubs(run, evidence):
    """The README's emulator is started with the words it gives, and its orders are given to it as a
    person would in Terminal. The PC has no PS/2 keyboard here, so every key comes over USB. Without
    a display of its own, the keyboard plugged in last gets the keys.

    Then the same on a PC with a PS/2 keyboard, up to where the hub is pulled out. From there on that
    one gets the keys, as the README says."""
    file = run.project / "README.md"
    words = " ".join(file.read_text().split())
    for phrase in (
        "into a USB hub",
        "plugged in while it runs",
        "It works without a restart.",
        "Your keys go to the PC's PS/2 keyboard.",
    ):
        if phrase not in words:
            raise Failure(f'The README lacks "{phrase}".')
    for gone in ("does not work yet", "then switch it off and on again"):
        if gone in words:
            raise Failure(f'The README still says "{gone}".')
    command = readme_command(TRY_HUBS, file)
    orders = re.findall(r"^\| `(device_\w+ [^`]+)` \|", file.read_text(), re.MULTILINE)
    expect_equal("The README's orders", 5, len(orders))
    added = command[command.index("stdio") + 1 :]

    def give(pc, order):
        """Gives an order to the emulator, and waits as long as a keyboard may take."""
        answer = pc.ask("human-monitor-command", **{"command-line": order})
        expect_equal(f"The emulator's answer to {order}", "", answer)
        time.sleep(READY_LIMIT)

    with run.start(evidence, *NO_PS2, *added) as pc:
        session = s2.Session(pc)
        session.type("echo a")
        session.look()
        for order in orders:
            give(pc, order)
            has_keyboard = "hub" not in order
            if has_keyboard:
                session.type("b")
            session.look()
        session.enter(s2.line("abbb"))
        session.keep("answered")

    hub_is_gone = orders.index("device_del hub")
    with run.start(evidence, *added) as pc:
        session = s2.Session(pc)
        session.type("echo a")
        session.look()
        for order in orders[: hub_is_gone + 1]:
            give(pc, order)
        session.type("b")
        session.enter(s2.line("ab"))
        session.keep("answered-on-ps2")
