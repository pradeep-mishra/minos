"""S7, the part no attached device can show: USB devices and controllers that answer wrongly, late
or not at all, a keyboard with large messages, a memory guard left on, and each step named on the
screen before it is tried. The PC is stopped in the middle of its work for that, see
`kit/debugging.py`.

In the README's PC the stick is on port 1-1, and the keyboards added here on 1-6 and 1-7.
"""

import threading
from contextlib import contextmanager
from functools import partial
from pathlib import Path

from checks.s1 import OPENING
from checks.s6 import crash_message
from kit.checks import PROGRAMS, Failure, check, expect_equal
from kit.debugging import (
    REFUSED,
    SILENT,
    STALLED,
    TOO_MUCH,
    ChangedAnswers,
    Debugger,
    debugging_words,
    is_first_question,
    is_lights,
    is_simple_form,
    switch_guard_on,
    watch_guards_orders,
)
from kit.emulator import START_LIMIT
from kit.screen import EMPTY_ROW, line, prompt, read
from kit.usb import (
    NO_PS2,
    controller_rows,
    device_rows,
    finished_screen,
    guard_row,
    keyboard,
    keyboard_row,
    ports_in_use,
    press_on,
    run_on,
    start_test_copy,
    wait_until_finished,
)

REACHED_BY = PROGRAMS + ("README.md", "proof/checks/s1.py", "proof/checks/s6.py")
"""Files whose change can turn a check of this file. S1's says what the opening screen shows, S6's
what a crash does."""

STICKS_PORT = 1
"""The port of the stick."""
FIRST = 6
"""The port of the first keyboard a check adds."""
SECOND = 7
"""That of the second."""

ASKS_FOR_NUMBER = 9
"""The order for a device number, in the standard's table 6-91."""
GIVES_ADDRESS = 11
"""The order to give a device its address."""
NO_ORDER = 0
"""What the controller's answer names when it says that it gave up on its list of orders. It then
points at the place where it stopped, which is empty (4.6.1.2)."""
SETS_SIZE = 13
"""The order to correct the size of a device's messages."""

AND_THEN = [
    line("Switch this PC off and on again."),
    line("If this message comes back, start the USB test copy to see why."),
    EMPTY_ROW,
]
"""How each USB failure message ends."""
KEYBOARD_FAILED = [line("minos could not make a USB keyboard ready."), *AND_THEN]
"""The message when a keyboard failed, as in `opening-usb-keyboard-failed.png`."""
DEVICE_FAILED = [
    line("minos could not make a USB device ready. It may be a keyboard."),
    *AND_THEN,
]
"""The message when a device failed before it said what it is: `opening-usb-device-failed.png`."""

PROMPT_LIMIT = 2.7
"""Seconds from minos's first look at the controller to the prompt that a check allows, for the 2
seconds minos allows itself. What is over is for taking the picture. Two silent devices, tried three
times half a second each, would take 3."""

STICK = device_rows("1-1", "46f4:0001", "super", "8.6.80", "No keyboard")
"""The stick's row in the test copy."""
READY = device_rows("1-6", "0627:0001", "full", "3.1.1", "Ready as a keyboard")
"""The row of a keyboard on the first port that is ready."""
NO_DATA = [keyboard_row("PS/2")]
"""The PS/2 keyboard's row before it was ever used."""


@contextmanager
def changed(run, evidence, change, *words, start=None, at_first_look=None):
    """A PC whose devices' answers go through `change` first. `start` starts it, normal minos unless
    it is the USB test copy. Gives the PC and whoever listens to its controller."""
    more, file = debugging_words(run.new_folder())
    with (start or normal(run, evidence))(*more, *words) as pc:
        with ChangedAnswers(run.project, evidence, file, change, at_first_look) as listener:
            yield pc, listener


def normal(run, evidence):
    """What starts normal minos, given more words for the emulator."""
    return lambda *words: run.start(evidence, *words)


def test_copy(run, evidence):
    """What starts the USB test copy, given more words for the emulator."""
    return lambda *words: start_test_copy(run, evidence, *words)


def answer_with(code, is_meant, *ports):
    """A change that puts `code` into the answer to every question that `is_meant` says yes to, from
    the devices on these ports. Without any, the first keyboard is meant."""
    ports = ports or (FIRST,)
    return lambda _, asked: code if asked.port in ports and is_meant(asked) else None


def is_order(number):
    """Whether a question is this order to the controller."""
    return lambda asked: asked.order == number


# Normal minos: the messages, and what still works.


@check(
    "usb-one-refused",
    "S7",
    "the controller refuses one keyboard: the message, the prompt, and the other types",
    reached_by=REACHED_BY,
)
def usb_one_refused(run, evidence):
    """Refuses the first keyboard at its address, at every try."""
    change = answer_with(REFUSED, is_order(GIVES_ADDRESS))
    with changed(run, evidence, change, *keyboard("one"), *keyboard("two")) as (pc, listener):
        pc.wait_for_prompt(1, START_LIMIT)
        pc.expect("opening", OPENING + DEVICE_FAILED + [prompt(1)])
        listener.end()
        run_on(pc, "two", "echo Hello")
        rows = [prompt(1, "echo Hello", cursor=""), line("Hello"), EMPTY_ROW, prompt(2)]
        pc.expect("typed", OPENING + DEVICE_FAILED + rows)


@check(
    "usb-only-one-refused",
    "S7",
    "with no other keyboard at all, only the USB failure message shows",
    reached_by=REACHED_BY,
)
def usb_only_one_refused(run, evidence):
    """The same with no PS/2 part and no second keyboard."""
    change = answer_with(REFUSED, is_order(GIVES_ADDRESS))
    with changed(run, evidence, change, *keyboard("one"), *NO_PS2) as (pc, _):
        pc.wait_for_prompt(1, START_LIMIT)
        pc.expect("opening", OPENING + DEVICE_FAILED + [prompt(1)])


@check(
    "usb-refuses-simple-form",
    "S7",
    "a keyboard refuses the simple form: the keyboard message",
    reached_by=REACHED_BY,
)
def usb_refuses_simple_form(run, evidence):
    """The device itself refuses. By then minos knows that it is a keyboard."""
    change = answer_with(STALLED, is_simple_form)
    with changed(run, evidence, change, *keyboard("one")) as (pc, listener):
        pc.wait_for_prompt(1, START_LIMIT)
        pc.expect("opening", OPENING + KEYBOARD_FAILED + [prompt(1)])
        listener.end()
        pc.run("echo still here")  # On the PS/2 keyboard.
        rows = [prompt(1, "echo still here", cursor=""), line("still here"), EMPTY_ROW, prompt(2)]
        pc.expect("typed", OPENING + KEYBOARD_FAILED + rows)


@check(
    "usb-silent-device",
    "S7",
    "silent devices: the message, the prompt within the 2 seconds, and the other keyboard types",
    reached_by=REACHED_BY,
)
def usb_silent_device(run, evidence):
    """The stick and the first keyboard never answer the first question about themselves."""
    change = answer_with(SILENT, is_first_question, STICKS_PORT, FIRST)
    words = keyboard("one") + keyboard("two") + NO_PS2
    with changed(run, evidence, change, *words) as (pc, listener):
        pc.wait_for_prompt(1, START_LIMIT)
        seconds = listener.time_since_first_look()
        evidence.note("seconds to the prompt", round(seconds, 2))
        pc.expect("opening", OPENING + DEVICE_FAILED + [prompt(1)])
        if seconds > PROMPT_LIMIT:
            raise Failure(f"The prompt came {seconds:.1f} seconds after minos began with USB.")
        listener.end()
        run_on(pc, "two", "echo Hello")
        rows = [prompt(1, "echo Hello", cursor=""), line("Hello"), EMPTY_ROW, prompt(2)]
        pc.expect("typed", OPENING + DEVICE_FAILED + rows)


@check(
    "usb-lights-silent",
    "S7",
    "a keyboard that never answers about its lights is ready all the same, and types",
    reached_by=REACHED_BY,
)
def usb_lights_silent(run, evidence):
    """Lights are no reason to do without a keyboard. minos then asks that one nothing more."""
    asked_after = []

    def change(controller, asked):
        """Keeps the first answer about lights back, and notes all that is asked later."""
        if asked.port != FIRST:
            return None
        if is_lights(asked):
            asked_after.append(asked.step)
            return SILENT
        if asked_after:
            asked_after.append(asked.step)
        return None

    with changed(run, evidence, change, *keyboard("one"), *NO_PS2) as (pc, listener):
        pc.wait_for_prompt(1, START_LIMIT)
        pc.expect("opening", OPENING + [prompt(1)])
        listener.end()
        run_on(pc, "one", "echo Hello")
        rows = [prompt(1, "echo Hello", cursor=""), line("Hello"), EMPTY_ROW, prompt(2)]
        pc.expect("typed", OPENING + rows)
    expect_equal("How often it was asked from the lights on", 1, len(asked_after))


@check(
    "usb-64-byte-messages",
    "S7",
    "a keyboard with messages of 64 bytes: the controller is told, and it types",
    reached_by=REACHED_BY,
)
def usb_64_byte_messages(run, evidence):
    """The Legion's keyboard is one. The emulator's has 8, so the 8 in its description is changed
    before minos reads it. Then the controller itself must hold 64 before the next question."""
    held = []

    def change(controller, asked):
        """Changes the size, and later reads what the controller holds."""
        if asked.port == FIRST and is_first_question(asked):
            controller.debugger.write(asked.data + 7, bytes([64]), real=True)
        elif asked.port == FIRST and asked.order is None and not held:
            held.append(controller.message_size(asked.device))
        return None

    with changed(run, evidence, change, *keyboard("one"), *NO_PS2) as (pc, listener):
        pc.wait_for_prompt(1, START_LIMIT)
        listener.end()
        run_on(pc, "one", "echo Hello")
        rows = [prompt(1, "echo Hello", cursor=""), line("Hello"), EMPTY_ROW, prompt(2)]
        pc.expect("typed", OPENING + rows)
    expect_equal("The message size the controller holds at the next question", [64], held)


# The USB test copy: what went wrong, for the photo.


def test_copy_with(run, evidence, change, devices, *below, second=False):
    """Starts the test copy with one keyboard whose answers are changed, or two of them, and
    compares its whole last screen, on which no USB keyboard is ready. `below` are more rows under
    the controller."""
    ports = ports_in_use([1, FIRST, SECOND] if second else [1, FIRST])
    controller = controller_rows(1, "00:02.0", "1b36:000d", "Ready, 8 ports", ports, *below)
    words = keyboard("one") + (keyboard("two") if second else [])
    start = test_copy(run, evidence)
    with changed(run, evidence, change, *words, start=start) as (pc, _):
        wait_until_finished(pc)
        pc.expect("finished", finished_screen(controller, devices, NO_DATA, 0))


def failed(code, step, reason, numbers="", kinds="", late=False, port=FIRST):
    """The rows of a keyboard once it has failed. The port's raw state is always the same: on, with
    power, 12 Mb/s."""
    result = f"Failed{f' {code}' if code else ''}, port 00000603"
    why = f"{step}: {reason}{', late' if late else ''}."
    return device_rows(f"1-{port}", numbers, "full", kinds, result, why)


@check(
    "usb-photo-refused",
    "S7",
    "test copy: the controller refuses a device's address, with its code 4",
    reached_by=REACHED_BY,
)
def usb_photo_refused(run, evidence):
    """A broken connection."""
    rows = failed(REFUSED, "giving it an address", "the connection broke")
    change = answer_with(REFUSED, is_order(GIVES_ADDRESS))
    test_copy_with(run, evidence, change, STICK + rows)


@check(
    "usb-photo-stalled",
    "S7",
    "test copy: a keyboard refuses the simple form, with code 6 and its own numbers",
    reached_by=REACHED_BY,
)
def usb_photo_stalled(run, evidence):
    """By then minos knows its maker and what it is."""
    step = "asking for the simple form"
    rows = failed(STALLED, step, "the device refused", "0627:0001", "3.1.1")
    test_copy_with(run, evidence, answer_with(STALLED, is_simple_form), STICK + rows)


@check(
    "usb-photo-too-much",
    "S7",
    "test copy: a device sends more than was asked for, with code 3",
    reached_by=REACHED_BY,
)
def usb_photo_too_much(run, evidence):
    """What a wrong message size looks like."""
    rows = failed(TOO_MUCH, "asking for its message size", "more came than fits")
    change = answer_with(TOO_MUCH, is_first_question)
    test_copy_with(run, evidence, change, STICK + rows)


@check(
    "usb-photo-silent",
    "S7",
    "test copy: devices never answer, so there is no code, and they are late",
    reached_by=REACHED_BY,
)
def usb_photo_silent(run, evidence):
    """Three tries of half a second for each of two, so the last ones end after the prompt's 2
    seconds, on any Mac."""
    ask = "asking for its message size"
    rows = [
        row
        for port in (FIRST, SECOND)
        for row in failed(None, ask, "no answer in time", late=True, port=port)
    ]
    change = answer_with(SILENT, is_first_question, FIRST, SECOND)
    test_copy_with(run, evidence, change, STICK + rows, second=True)


@check(
    "usb-photo-silent-orders",
    "S7",
    "test copy: a controller leaves orders unanswered, with its own raw state",
    reached_by=REACHED_BY,
)
def usb_photo_silent_orders(run, evidence):
    """No order for a device number is ever answered. Each is taken back, and the next is tried."""
    step = "asking for a device number"
    why = f"{step}: no answer in time, late."
    stick = device_rows("1-1", "", "super", "", "Failed, port 00001203", why)
    rows = failed(None, step, "no answer in time", late=True)
    raw = "command 00000001, status 00000008, PCI 0007 0010"

    def change(_, asked):
        """Keeps back every answer to such an order, whichever port it is for."""
        return SILENT if asked.order == ASKS_FOR_NUMBER else None

    test_copy_with(run, evidence, change, stick + rows, raw)


@check(
    "usb-order-taken-back",
    "S7",
    "test copy: one order hangs and is taken back; after that the controller works as before",
    reached_by=REACHED_BY,
)
def usb_order_taken_back(run, evidence):
    """Only the very first order for a device number gets no answer."""
    hung, stopped = [], []

    def change(controller, asked):
        """Keeps the first answer back, and notes that the controller gave up on its list."""
        if asked.order == NO_ORDER:
            stopped.append(asked)
        if asked.order != ASKS_FOR_NUMBER or hung:
            return None
        hung.append(asked)
        return SILENT

    raw = "command 00000001, status 00000008, PCI 0007 0010"
    ports = ports_in_use([1, FIRST])
    controller = controller_rows(1, "00:02.0", "1b36:000d", "Ready, 8 ports", ports, raw)
    typed = [*NO_DATA, keyboard_row("1-6", 2, "00 00 04 00 00 00 00 00", "a")]
    start = test_copy(run, evidence)
    with changed(run, evidence, change, *keyboard("one"), start=start) as (pc, listener):
        wait_until_finished(pc)
        listener.end()
        press_on(pc, "one", "a")
        pc.expect("finished", finished_screen(controller, STICK + READY, typed, 1))
    expect_equal("How often the controller was told to give up on its orders", 1, len(stopped))


# Each step on the screen before it is tried.

STEPS = {
    ASKS_FOR_NUMBER: "asking for a device number",
    GIVES_ADDRESS: "giving it an address",
    SETS_SIZE: "setting its message size",
    12: "opening its key channel",
    "80 06 00 01 00 00 08 00": "asking for its message size",
    "80 06 00 01 00 00 12 00": "asking what it is",
    "80 06 00 02 00 00 09 00": "asking for its parts",
    "80 06 00 02 00 00 22 00": "asking for its parts",
    "00 09 01 00 00 00 00 00": "choosing its setup",
    "21 0b 00 00 00 00 00 00": "asking for the simple form",
    "21 0a 00 00 00 00 00 00": "asking for changes only",
    "21 09 00 02 00 00 01 00": "setting its lights",
}
"""What `Now` must say while minos waits for each answer, by the order's number or the request."""


@check(
    "usb-steps-named-in-time",
    "S7",
    "test copy: each step is on the screen before it is tried",
    reached_by=REACHED_BY,
)
def usb_steps_named_in_time(run, evidence):
    """Stops the PC at its first look at the controller, and each time minos has asked the keyboard
    something and not read the answer yet. The screen must name that very step at that moment."""
    wrong, named, is_ready = [], [], threading.Event()
    screens = []

    def now():
        """What stands beside `Now` on the screen."""
        screen = read(screens[0].picture())
        rows = [row.words.strip("> ") for row in screen.rows] if screen else []
        return next((row[3:].strip() for row in rows if row.startswith("Now")), None)

    def compare(expected):
        """Notes the step that is on the screen, and whether it is the right one."""
        seen = now()
        named.append(expected)
        evidence.note("on the screen", seen)
        if seen != expected:
            wrong.append(f"On the screen: {seen}. Tried: {expected}.")

    def change(controller, asked):
        """Changes nothing, only looks."""
        if asked.port == FIRST or not named[1:]:
            step = STEPS[asked.order or asked.step]
            compare(f"Port 1-{FIRST}: {step}")
            if is_lights(asked):
                is_ready.set()
        return None

    more, file = debugging_words(run.new_folder())
    with start_test_copy(run, evidence, *more, *keyboard("one")) as pc:
        screens.append(pc)
        first_step = partial(compare, "Controller 1: asking the firmware to let go")
        with ChangedAnswers(run.project, evidence, file, change, first_step):
            if not is_ready.wait(START_LIMIT):
                raise Failure("minos never came to the keyboard's lights.")
    if wrong:
        raise Failure("\n".join(wrong))
    expect_equal("The number of steps looked at", len(STEPS), len(named))


@check(
    "usb-crash-names-the-step",
    "S7",
    "test copy: a crash in the middle of USB names the step",
    reached_by=REACHED_BY,
)
def usb_crash_names_the_step(run, evidence):
    """Sends minos astray right after it asked the keyboard for the simple form."""
    nowhere = 0xDEADBEEF000

    def change(controller, asked):
        """Lets minos go on where there is no code."""
        if asked.port == FIRST and is_simple_form(asked):
            controller.debugger.go_astray(nowhere)
        return None

    start = test_copy(run, evidence)
    with changed(run, evidence, change, *keyboard("one"), start=start) as (pc, _):
        expected = crash_message([
            ("What   ", "Bad memory access: minos used memory it must not touch."),
            ("Where  ", f"Address {nowhere:#x}"),
            ("USB    ", "Port 1-6: asking for the simple form"),
        ])
        pc.expect("crashed", expected, START_LIMIT)


# A memory guard.

INTELS_GUARD = ["-device", "intel-iommu"]
"""Words that add a memory guard, which is off until somebody switches it on."""


def drive_image(pc):
    """The image file the PC started from."""
    drives = [drive["inserted"]["file"] for drive in pc.ask("query-block") if "inserted" in drive]
    return Path(next(file for file in drives if file.endswith(".img")))


@contextmanager
def guarded(run, start, *words, before_it_runs=None):
    """A PC whose firmware left its memory guard on, so that no device reaches any memory. As long as
    it still stands at the kernel's first instruction, `before_it_runs` is given the PC and the
    debugging channel."""
    more, file = debugging_words(run.new_folder())
    # With `-S` the PC stands still from the start, until it is let go.
    with start(*INTELS_GUARD, *more, "-S", *words) as pc:
        debugger = Debugger(file)
        try:
            switch_guard_on(debugger, drive_image(pc))
            if before_it_runs is not None:
                before_it_runs(pc, debugger)
            debugger.let_go()
        finally:
            debugger.close()
        yield pc


@check(
    "usb-guard-left-on",
    "S7",
    "a memory guard was left on: minos switches it off, and the USB keyboard types",
    reached_by=REACHED_BY,
)
def usb_guard_left_on(run, evidence):
    """Normal minos, with only the USB keyboard."""
    start = normal(run, evidence)
    with guarded(run, start, *keyboard("one"), *NO_PS2) as pc:
        pc.wait_for_prompt(1, START_LIMIT)
        run_on(pc, "one", "echo Hello")
        rows = [prompt(1, "echo Hello", cursor=""), line("Hello"), EMPTY_ROW, prompt(2)]
        pc.expect("typed", OPENING + rows)


@check(
    "usb-photo-guard",
    "S7",
    "test copy: the memory guard's row, for one that is off and one that was on",
    reached_by=REACHED_BY,
)
def usb_photo_guard(run, evidence):
    """The raw state before proves that the guard was really on. A key proves that it is off now."""
    controller = controller_rows(1, "00:02.0", "1b36:000d", "Ready, 8 ports", ports_in_use([1, 6]))
    key = "00 00 04 00 00 00 00 00"
    typed = NO_DATA + [keyboard_row("1-6", 2, key, "a")]
    start = test_copy(run, evidence)

    def look(pc, state, result):
        """Presses a key and compares the whole screen."""
        wait_until_finished(pc)
        press_on(pc, "one", "a")
        guard = [guard_row(0xFED90000, state, result)]
        pc.expect(result, finished_screen(controller, STICK + READY, typed, 1, guard))

    with start(*INTELS_GUARD, *keyboard("one")) as pc:
        look(pc, "00000000/0", "Off")
    with guarded(run, start, *keyboard("one")) as pc:
        look(pc, "c0000000/0", "Was on, switched off")


@check(
    "usb-guard-named-in-time",
    "S7",
    "test copy: a memory guard's address and state are on the screen before it is switched off",
    reached_by=REACHED_BY,
)
def usb_guard_named_in_time(run, evidence):
    """Stops the PC at minos's first order to the guard. If it stopped there for good, the photo
    would have to say which guard it was and how it stood."""

    def look(pc, debugger):
        """Lets the PC run up to that order, and compares the row."""
        watch_guards_orders(debugger, run.project)
        debugger.go_on()
        if not debugger.wait_for_stop(START_LIMIT):
            raise Failure("minos gave the memory guard no order.")
        pc.save_look("at-the-order")
        screen = read(pc.picture())
        rows = [row for row in screen.rows if row.words.strip().startswith("Memory guard")]
        expect_equal("The guard's row", [guard_row(0xFED90000, "c0000000/0", "")], rows)

    start = test_copy(run, evidence)
    with guarded(run, start, *keyboard("one"), before_it_runs=look) as pc:
        wait_until_finished(pc)
