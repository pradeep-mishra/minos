"""USB for the checks: keyboards that are typed on one at a time, other devices, the USB test copy
and what its screen must hold, and the emulator's record of what minos asked a keyboard.

A key sent to the emulator goes to whichever keyboard it thinks best. So each USB keyboard here is
tied to a display of its own, which nobody looks at: keys sent to that display reach only it. Keys
sent without naming one reach the PS/2 keyboard.
"""

import struct
import threading
import time

from kit.checks import Failure
from kit.emulator import KEY_PAUSE, Emulator
from kit.project import readme_command
from kit.screen import EMPTY_ROW, MARK, QUIET, TYPED, line

USB_TEST = "## See what minos finds on USB"
"""The README's heading over the command that starts the USB test copy."""

LISTEN_LIMIT = 60
"""Seconds the test copy may take from its start to its last rows. It gives up at 30 by itself, but
counts them only once it runs."""

IMAGE_LOCK = threading.Lock()
IMAGES = []
"""The test copy's image, once it is built. Only touched by whoever holds the lock."""


# Words for the emulator that add something to the PC.


def device(kind, **settings):
    """Words that add one device. A setting's name may stand with `_` for `-`."""
    listed = [f"{name.rstrip('_')}={value}" for name, value in settings.items()]
    return ["-device", ",".join([kind, *listed])]


def keyboard(name, speed=1, **settings):
    """Words that add a USB keyboard called `name`, tied to a display of its own. `speed` 1 is the
    12 Mb/s of nearly all real keyboards, 2 the faster 480 Mb/s."""
    screen = device("bochs-display", id=display_of(name))
    return screen + device(
        "usb-kbd", id=name, display=display_of(name), usb_version=speed, **settings
    )


def display_of(name):
    """The display a keyboard is tied to."""
    return f"{name}-display"


NO_PS2 = ["-machine", "i8042=off"]
"""Words that take the PC's PS/2 part away, and its keyboard with it."""

MORE_PORTS = device("qemu-xhci", id="more", p2=15, p3=15)
"""Words that add a second controller, with 30 ports. The README's own has 8, and the emulator adds
a hub by itself when they run out. Its devices are put on `bus="more.0"`."""


# Plugging in and pulling out while the PC runs.


def displays(*names):
    """Words that add the displays of keyboards that are plugged in later. A display cannot be added
    to a PC that runs."""
    return [word for name in names for word in device("bochs-display", id=display_of(name))]


def plug_in(pc, name, **settings):
    """Plugs a USB keyboard of 12 Mb/s in while the PC runs. Its display is there already. `settings`
    may name the port, as the emulator counts them."""
    words = {"id": name, "display": display_of(name), "usb_version": 1, **settings}
    pc.ask("device_add", driver="usb-kbd", **words)


def hub(name, port):
    """Words that add a USB hub to a port, as the emulator counts them. Like most real ones it gives
    its ports no power until it is told to."""
    return device("usb-hub", **{"id": name, "port": port, "port-power": "on"})


def plug_hub_in(pc, name, port):
    """Plugs such a hub in while the PC runs."""
    pc.ask("device_add", **{"driver": "usb-hub", "id": name, "port": port, "port-power": True})


def pull_out(pc, name):
    """Pulls a device out while the PC runs."""
    pc.ask("device_del", id=name)


# Keys for one keyboard.


class OneKeyboard:
    """A running emulator all of whose keys go to one USB keyboard. In everything else it is the
    emulator itself, so a check written for the PS/2 keyboard works with it as it is."""

    def __init__(self, pc, name):
        """`name` is what `keyboard` was given."""
        self.pc = pc
        self.name = name

    def __getattr__(self, name):
        return getattr(self.pc, name)

    def __enter__(self):
        self.pc.__enter__()
        return self

    def __exit__(self, *problem):
        self.pc.__exit__(*problem)

    def send_key(self, key, is_down):
        """Presses a key of this keyboard, or lets it go."""
        event = {"type": "key", "data": {"down": is_down, "key": {"type": "qcode", "data": key}}}
        self.pc.ask("input-send-event", device=display_of(self.name), events=[event])
        time.sleep(KEY_PAUSE)

    # These send each key through the function above.
    press = Emulator.press
    type = Emulator.type
    run = Emulator.run
    run_last = Emulator.run_last


class RunOnUsb:
    """The run, but every minos it starts has a USB keyboard and is typed on through that one."""

    def __init__(self, run, *keyboard_words):
        """The words, if any, must add a keyboard called `usb`."""
        self.run = run
        self.words = keyboard_words or keyboard("usb")

    def __getattr__(self, name):
        return getattr(self.run, name)

    def start(self, evidence, *extra_words, image=None):
        """Starts minos with the README's start command, as the run itself does."""
        return OneKeyboard(self.run.start(evidence, *self.words, *extra_words, image=image), "usb")


def press_on(pc, name, *keys):
    """Presses keys of one USB keyboard and lets them go, all held together."""
    OneKeyboard(pc, name).press(*keys)


def type_on(pc, name, words):
    """Types some text on one USB keyboard."""
    OneKeyboard(pc, name).type(words)


def run_on(pc, name, words):
    """Types a line on one USB keyboard and presses its Enter."""
    OneKeyboard(pc, name).run(words)


# The USB test copy.


def test_copy_image(run):
    """The test copy's image, built once by the README's own command, which also starts it."""
    with IMAGE_LOCK:
        if not IMAGES:
            # All builds leave their kernel in the same place, so they must not overlap.
            run.image()
            command = readme_command(USB_TEST, run.project / "README.md")
            with run.cargo_lock:
                # With this word the emulator only says its version, so all time goes to the build.
                result = run.command(command + ["-version"])
            built = run.project / "image" / "minos-usb-test.img"
            if result.returncode != 0 or not built.exists():
                raise Failure(f"The README's USB test command failed.\n{result.stdout}")
            # Each start writes the image again, so what the checks copy is kept apart from it.
            kept = run.new_folder() / "usb-test.img"
            copy_file(run, built, kept)
            IMAGES.append(kept)
    return IMAGES[0]


def copy_file(run, source, copy):
    """Copies an image. `cp -c` makes a copy that takes no room until it is changed."""
    result = run.command(["cp", "-c", str(source), str(copy)])
    if result.returncode != 0:
        raise Failure(f"The image could not be copied.\n{result.stdout}")


def start_test_copy(run, evidence, *extra_words):
    """Starts a fresh USB test copy with the README's command, from an image of its own. Gives the
    running emulator at once, without waiting for anything on its screen."""
    image = run.new_folder() / "minos.img"
    copy_file(run, test_copy_image(run), image)
    command = readme_command(USB_TEST, run.project / "README.md")
    command += ["-set", f"drive.stick.file={image}", *extra_words]
    with run.cargo_lock:
        return Emulator(command, run.project, str(run.new_folder()), evidence)


FINISHED = "minos has finished looking."
"""How the first of the test copy's last three rows begins."""


def wait_until_finished(pc):
    """Waits until the test copy has finished looking, and gives its screen."""
    screen = pc.wait_for(
        "the test copy to finish",
        lambda screen: any(row.words.strip().startswith(FINISHED) for row in screen.rows),
        limit=LISTEN_LIMIT,
        still_limit=LISTEN_LIMIT,  # While it listens, nothing need change.
    )
    pc.save_look("finished")
    return screen


# What the test copy must show: its places, words and colours, written down here a second time, so
# that a mistake in minos's own code shows.


def in_columns(places, parts, mark=False):
    """A row whose parts each begin at a place of their own, counted from where text begins. Each
    part is `(words, colour)`, or words alone in the text colour. With `mark`, a `>` before it."""
    row, end = [("> " if mark else "  ", MARK)], 0
    for place, part in zip(places, parts):
        words = part if isinstance(part, str) else part[0]
        if words:
            row += [" " * (place - end), part]
            end = place + len(words)
    return line(*row, column=6)


UPPER = (0, 13, 22, 33)
"""Where the columns of controllers, memory guards and PS/2 begin."""
DEVICES = (0, 9, 20, 26, 46)
"""Where those of the devices begin."""
KEYBOARDS = (0, 9, 20, 49)
"""Where those of the keyboards begin."""


def controller_rows(number, place, numbers, result, *below, failed=False):
    """The rows of a USB controller: its result, then what stands under it."""
    head = (f"Controller {number}", QUIET)
    colour = MARK if failed else "t"
    rows = [in_columns(UPPER, [head, place, numbers, (result, colour)], failed)]
    return rows + [in_columns((13,), [part]) for part in below]


def ports_in_use(before, after=None):
    """The row that says which ports had something plugged in."""
    lists = [" ".join(map(str, ports)) or "none" for ports in (before, after or before)]
    return f"In use before: {lists[0]}. After: {lists[1]}."


def device_rows(port, numbers, speed, kinds, result, why=None):
    """The rows of a device. `why` is the row under one that failed; both are marked then."""
    failed = why is not None
    colour = MARK if failed else "t"
    rows = [in_columns(DEVICES, [port, numbers, speed, kinds, (result, colour)], failed)]
    if failed:
        rows.append(in_columns((9,), [(why, MARK)]))
    if result.startswith("May be a keyboard"):
        rows.append(line(" " * 9 + "It does not offer the simple form of data that minos reads."))
    return rows


def keyboard_row(port, count=0, numbers="", understood="", problem=None):
    """The row of a keyboard: what came from it last, or that nothing has."""
    name = (port, TYPED)
    if problem is not None:
        words = f"Reading failed: {problem}."
        return in_columns(KEYBOARDS, [name, (times(count), TYPED), (words, MARK)], True)
    if count == 0:
        return in_columns(KEYBOARDS, [name, "no key data has arrived yet"])
    parts = [name] + [(words, TYPED) for words in (times(count), numbers, understood)]
    return in_columns(KEYBOARDS, parts)


def times(count):
    """How often data came, in words."""
    return "1 time" if count == 1 else f"{count} times"


NO_GUARD = [in_columns((0, 13), [("Memory guard", QUIET), "This PC has none"])]
"""The memory guard's row in a PC without one, as the emulator's is unless it is asked for."""


def guard_row(address, state, result, failed=False):
    """The row of the only memory guard."""
    colour = MARK if failed else "t"
    words = [f"{address:08x}", state, (result, colour)]
    label = ("Memory guard", QUIET)
    return in_columns((0, 13, 22, 33), [label, *words], failed)


def finished_screen(controllers, devices, keyboards, ready, guard=NO_GUARD, ps2=True):
    """The whole screen of a test copy that has finished. The first three are lists of rows. No list
    for the devices stands for a PC without a controller for them: their table is left out."""
    answer = "Answers" if ps2 else "Does not answer"
    screen = [
        line(("minos", TYPED), " USB test copy"),
        EMPTY_ROW,
        in_columns((0, 13), [("Now", QUIET), "Finished"]),
        EMPTY_ROW,
        *controllers,
        *guard,
        in_columns((0, 13), [("PS/2", QUIET), answer]),
        EMPTY_ROW,
    ]
    if devices is not None:
        heads = ("Port", "Device", "Speed", "Kinds", "Result")
        screen += [in_columns(DEVICES, [(head, QUIET) for head in heads]), *devices, EMPTY_ROW]
    heads = ("Keyboard", "Data came", "Last numbers", "minos understood")
    screen.append(in_columns(KEYBOARDS, [(head, QUIET) for head in heads]))
    screen += [*(keyboards or [line("No keyboard is ready.")]), EMPTY_ROW]
    press_a = ["Photograph this screen, press the ", ("A", TYPED), " key 3 times,"]
    press_a.append(" photograph it again.")
    return screen + [
        line(f"{FINISHED} USB keyboards ready: {ready}."),
        line(*press_a) if keyboards else line("Photograph this screen."),
        line("To switch this PC off, hold the power button until it goes dark."),
    ]


# The emulator's record of what was asked of a device.

RECORD_HEAD = 24
"""Bytes at the start of the record, before the first entry."""
ENTRY_HEAD = struct.Struct("<IIII")
"""What the record's own form ("pcap") puts before each entry: two of time, two of length."""
MESSAGE = struct.Struct("<QcBBBHcc")
"""How each entry begins, in the form Linux records USB in: its number, whether something is asked
or answered, the sort of channel, the channel, the device, the bus, whether a request is in it, and
whether data is."""
REQUEST_PLACE = 40
"""Where the 8 bytes of the request stand in an entry."""
DATA_PLACE = 64
"""Where what was sent begins."""
CONTROL = 2
"""The sort of channel requests go through."""


def requests_in(record):
    """Every request in a record, in order: its 8 bytes, and what was sent with it."""
    contents, place, found = record.read_bytes(), RECORD_HEAD, []
    while place + ENTRY_HEAD.size <= len(contents):
        length = ENTRY_HEAD.unpack_from(contents, place)[2]
        place += ENTRY_HEAD.size
        entry = contents[place : place + length]
        place += length
        if len(entry) < DATA_PLACE:
            break  # The emulator was still writing it.
        _, sort, channel_sort, _, _, _, has_request, _ = MESSAGE.unpack_from(entry)
        if sort == b"S" and channel_sort == CONTROL and has_request == b"\0":
            request = entry[REQUEST_PLACE : REQUEST_PLACE + 8]
            found.append((request, entry[DATA_PLACE:]))
    return found


FIRST_QUESTION = bytes([0x80, 6, 0, 1, 0, 0, 8, 0])
"""minos's first request to any device: the first 8 bytes of its description."""


def lights_set(record):
    """What minos told a keyboard about its lights, in order: one byte each time, of which the bit
    of the value 2 is Caps Lock (HID 1.11, 7.2.2 and B.1)."""
    set_lights = bytes([0x21, 0x09, 0, 2, 0, 0, 1, 0])
    return [sent[0] for request, sent in requests_of_minos(record) if request == set_lights]


def requests_of_minos(record):
    """What minos asked, from its own first request on. The firmware used the keyboard before and
    asked much the same, so everything up to there is left out."""
    asked = requests_in(record)
    first = [number for number, (request, _) in enumerate(asked) if request == FIRST_QUESTION]
    if not first:
        raise Failure("The record holds no request for the first 8 bytes of a description.")
    return asked[first[-1] :]
