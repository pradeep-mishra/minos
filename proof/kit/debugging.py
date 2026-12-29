"""Stops the emulated PC in the middle of its work, looks into it, and changes what minos is about
to read. Used for USB devices and controllers that answer wrongly, and for a memory guard left on.

It goes through the emulator's debugging channel, which speaks the language of the debugger GDB: one
line of text for each request and each answer, over a socket that is a file in the run's folder.

What it knows of the insides is what the USB 3 standard ("xHCI 1.2") and Intel's standard for memory
guards ("VT-d 4.0") lay down, and one address, which it reads from minos's source. The numbers in
brackets are sections of the first.
"""

import re
import socket
import struct
import threading
import time
from dataclasses import dataclass
from typing import Optional

from kit.checks import Failure
from kit.image import SECTOR_SIZE, find_file

REPLY_LIMIT = 30
"""Seconds the emulator may take to reply to a request."""
LAST_WORDS = 0.1
"""Seconds in which the emulator says a second time that the PC has stopped, if it does at all."""
PIECE = 1 << 16
"""The most bytes to take from the socket at once."""

HANDOVER_FILE = "shared/src/handover.rs"
"""Where minos says at which address the registers of its USB controllers are."""
CONTROLLER_SIZE = 64 * 1024
"""Bytes between the registers of one controller and those of the next."""


def debugging_words(folder):
    """Words for the emulator that open its debugging channel, and the channel's file."""
    file = str(folder / "g")
    return ["-gdb", f"unix:{file},server=on,wait=off"], file


class Debugger:
    """The debugging channel. Once connected, the PC stands still until it is let go."""

    def __init__(self, file):
        """Connects. The emulator must be running and must have opened the channel."""
        self.received = b""
        self.reads_real_addresses = False
        self.channel = socket.socket(socket.AF_UNIX)
        self.channel.settimeout(REPLY_LIMIT)
        self.channel.connect(file)

    def close(self):
        """Ends the connection. The PC runs on by itself if it was let go."""
        self.channel.close()

    # Lines: `$`, the words, `#` and a sum of all bytes. A `+` before a line confirms the one of the
    # other side, but the emulator takes the next line for that as well, and any byte sent while the
    # PC runs would stop it. So none is ever sent.

    def say(self, words):
        """Sends one line."""
        contents = words.encode()
        self.channel.settimeout(REPLY_LIMIT)
        self.channel.sendall(b"$%s#%02x" % (contents, sum(contents) & 0xFF))

    def next_line(self, limit):
        """The next line from the emulator, or none if none comes within so many seconds."""
        deadline = time.monotonic() + limit
        while True:
            _, dollar, rest = self.received.partition(b"$")
            contents, end, after = rest.partition(b"#")
            if dollar and end and len(after) >= 2:
                self.received = after[2:]
                return contents.decode()
            left = deadline - time.monotonic()
            if left <= 0:
                return None
            self.channel.settimeout(left)
            try:
                piece = self.channel.recv(PIECE)
            except socket.timeout:
                return None
            if not piece:
                raise ConnectionError("The emulator has closed its debugging channel.")
            self.received += piece

    def ask(self, words):
        """Sends a line and gives the answer. Only while the PC stands still."""
        self.say(words)
        answer = self.next_line(REPLY_LIMIT)
        if answer is None:
            raise Failure(f"The debugging channel gave no answer to {words[:40]}.")
        if re.fullmatch(r"E..", answer):
            raise Failure(f"The debugging channel refused {words[:40]}: {answer}.")
        return answer

    def expect_ok(self, words):
        """Sends a line that is answered with OK."""
        answer = self.ask(words)
        if answer != "OK":
            raise Failure(f"The debugging channel does not know {words[:40]}: {answer!r}.")

    # Memory, and registers that look like memory.

    def use_real_addresses(self, wanted):
        """Whether the next address is a real one, or one as the running program sees it."""
        if self.reads_real_addresses != wanted:
            self.expect_ok(f"Qqemu.PhyMemMode:{int(wanted)}")
            self.reads_real_addresses = wanted

    def read(self, address, count, real=False):
        """Reads some bytes."""
        self.use_real_addresses(real)
        return bytes.fromhex(self.ask(f"m{address:x},{count:x}"))

    def write(self, address, contents, real=False):
        """Writes some bytes. Only a write to a real address reaches a device's register."""
        self.use_real_addresses(real)
        self.expect_ok(f"M{address:x},{len(contents):x}:{contents.hex()}")

    def numbers(self, address, count, real=False):
        """Reads numbers of 4 bytes standing side by side, each by itself, as a register must be."""
        places = range(address, address + 4 * count, 4)
        return [struct.unpack("<I", self.read(place, 4, real))[0] for place in places]

    # Stopping and going on.

    def stop_at(self, address):
        """Stops the PC whenever it is about to run the code at this address."""
        self.expect_ok(f"Z1,{address:x},1")

    def forget_stop_at(self, address):
        """No longer stops there."""
        self.expect_ok(f"z1,{address:x},1")

    def watch(self, address, count, reads_too=False):
        """Stops the PC right after it wrote to one of these bytes, or read one if that counts."""
        self.expect_ok(f"Z{4 if reads_too else 2},{address:x},{count:x}")

    def forget_watch(self, address, count, reads_too=False):
        """No longer watches these bytes."""
        self.expect_ok(f"z{4 if reads_too else 2},{address:x},{count:x}")

    def go_on(self):
        """Lets the PC run."""
        self.say("c")

    def wait_for_stop(self, limit):
        """Waits until the PC stops by itself, and says whether it did."""
        line = self.next_line(limit)
        if line is None:
            return False
        if line[:1] not in ("T", "S"):
            raise Failure(f"The debugging channel said {line!r} instead of why the PC stopped.")
        return True

    INTERRUPT = b"\x03"
    """The one byte that is no line. It stops the PC."""

    def stop(self):
        """Stops the PC, wherever it is, unless it has just stopped by itself."""
        self.channel.sendall(self.INTERRUPT)
        if not self.wait_for_stop(REPLY_LIMIT):
            raise Failure("The PC did not stop.")
        while self.wait_for_stop(LAST_WORDS):
            pass  # It had stopped by itself in this very moment, and says so too.

    INSTRUCTION = 0x10
    """The debugger's number for the register that holds the address of the next instruction."""

    def go_astray(self, address):
        """Makes the program go on at another address."""
        self.expect_ok(f"P{self.INSTRUCTION:x}={struct.pack('<Q', address).hex()}")

    def let_go(self):
        """Lets the PC run for good: it is not watched any more."""
        self.expect_ok("D")


# A USB controller, looked at from outside.


@dataclass(frozen=True)
class Question:
    """Something minos asked a controller or a device, whose answer it has not read yet."""

    device: int
    """The number the controller gave the device; 0 for an order that names none."""
    port: int
    """The port of that device, 0 if none is known."""
    order: Optional[int]
    """For an order to the controller, its number in the standard's table 6-91, else none."""
    request: bytes
    """For a question to a device, its 8 bytes, else none."""
    data: int
    """The real address of what came with the answer, 0 if nothing can."""
    answer: int
    """The real address of the answer in the controller's list of news."""

    @property
    def step(self):
        """How far minos was with this device, as a word for the log."""
        return f"order {self.order}" if self.order is not None else self.request.hex(" ")


ADDRESS = 11
"""The order to give a device its address."""


def is_simple_form(question):
    """Whether minos asked a keyboard for the simple form of its data ("Set Protocol")."""
    return question.request[:2] == bytes([0x21, 0x0B])


def is_lights(question):
    """Whether minos set a keyboard's lights ("Set Report")."""
    return question.request[:2] == bytes([0x21, 0x09])


def is_first_question(question):
    """Whether minos asked for the first 8 bytes of a device's description."""
    return question.request == bytes([0x80, 6, 0, 1, 0, 0, 8, 0])


REFUSED = 4
"""The controller's number for a device that does not answer as it should ("transaction error")."""
STALLED = 6
"""Its number for a refusal by the device ("stall")."""
TOO_MUCH = 3
"""Its number for more data than there was room for ("babble")."""
SILENT = 0
"""Not a number of the controller's: the answer is made unreadable, so to minos none came."""


class Controller:
    """The registers and lists of one of minos's USB controllers. Only used while the PC stands
    still, and only once minos has found the controller."""

    ENTRY = 16
    """Bytes of an entry in any of the lists."""

    def __init__(self, debugger, project, index=0):
        """`index` counts the controllers from 0."""
        self.debugger = debugger
        source = (project / HANDOVER_FILE).read_text()
        found = re.search(r"DEVICE_WINDOW_ADDRESS: u64 = (0x[0-9a-f_]+);", source)
        if found is None:
            raise Failure(f"{HANDOVER_FILE} no longer says where the USB registers are.")
        self.base = int(found.group(1).replace("_", ""), 16) + index * CONTROLLER_SIZE
        self.seen = 0
        self.turn = 1

    def find_registers(self):
        """Learns from the first registers where the others are (5.3)."""
        first, _, _, _, _, doorbells, runtime = self.debugger.numbers(self.base, 7)
        self.steering = self.base + (first & 0xFF)
        self.bells = self.base + (doorbells & ~0b11)
        self.news = self.base + (runtime & ~0x1F) + 0x20

    BELL_COUNT = 65
    """The bells of the controller itself and of the 64 devices minos uses at most."""

    def watch_bells(self):
        """Stops the PC each time minos rings, which tells the controller of new work."""
        self.debugger.watch(self.bells, 4 * self.BELL_COUNT)

    def real_address(self, place):
        """Reads an address from two registers side by side."""
        low, high = self.debugger.numbers(place, 2)
        return high << 32 | low

    def entry(self, address):
        """The four numbers of an entry."""
        return struct.unpack("<4I", self.debugger.read(address, self.ENTRY, real=True))

    def unread_answers(self):
        """All questions whose answers have come since the last time this was called. The emulator's
        devices answer at once, so an answer is there as soon as minos has rung."""
        pieces = self.real_address(self.news + 0x10)
        if pieces == 0:
            return
        start, length = struct.unpack("<QI", self.debugger.read(pieces, 12, real=True))
        if self.seen and self.entry(start + (self.seen - 1) * self.ENTRY) == (0, 0, 0, 0):
            self.seen, self.turn = 0, 1  # The controller was started anew, with an empty list.
        while True:
            place = start + self.seen * self.ENTRY
            low, high, _, last = self.entry(place)
            if last & 1 != self.turn:
                return
            self.seen += 1
            if self.seen == length:
                self.seen, self.turn = 0, self.turn ^ 1
            kind, device, asked = last >> 10 & 0x3F, last >> 24, high << 32 | low
            if kind == 33:
                _, _, _, order = self.entry(asked)
                named = device or order >> 24
                number = order >> 10 & 0x3F
                yield Question(named, self.port_of(named), number, b"", 0, place)
            elif kind == 32 and last >> 16 & 0x1F == 1:
                yield self.question_before(asked, device, place)

    def question_before(self, entry, device, answer):
        """The question to a device that one of its entries belongs to: its request is the entry of
        kind 2 at most two places before (4.11.2.2)."""
        data = 0
        for place in (entry, entry - self.ENTRY, entry - 2 * self.ENTRY):
            low, high, _, last = self.entry(place)
            kind = last >> 10 & 0x3F
            if kind == 2:
                request = struct.pack("<2I", low, high)
                return Question(device, self.port_of(device), None, request, data, answer)
            if kind == 3:
                data = high << 32 | low
        raise Failure("An answer came to something that is no question to a device.")

    def description_of(self, device):
        """The real address of what the controller itself says about a device (6.1)."""
        table = self.real_address(self.steering + 0x30)
        return struct.unpack("<Q", self.debugger.read(table + 8 * device, 8, real=True))[0]

    def port_of(self, device):
        """The port a device is on (6.2.2), 0 if the controller does not say."""
        description = self.description_of(device) if device else 0
        if description == 0:
            return 0
        return self.debugger.numbers(description + 4, 1, real=True)[0] >> 16 & 0xFF

    def message_size(self, device):
        """How many bytes a message on the device's control channel has, as the controller holds it
        (6.2.3). The entries of the README's controller have 32 bytes."""
        control_channel = self.description_of(device) + 32
        return self.debugger.numbers(control_channel + 4, 1, real=True)[0] >> 16

    def change_answer(self, question, code):
        """Puts another number for "how it went" into an answer minos has not read yet, or makes it
        an entry of a kind that does not exist, which minos has to pass over."""
        low, high, status, last = self.entry(question.answer)
        if code == SILENT:
            last |= 0x3F << 10
        else:
            status = status & 0xFFFFFF | code << 24
        contents = struct.pack("<4I", low, high, status, last)
        self.debugger.write(question.answer, contents, real=True)


class ChangedAnswers:
    """Listens to one USB controller in the background, for as long as a `with` lasts, and shows
    each question minos asks to `change`, before minos reads the answer.

    `change` is given the controller and the question. It gives the number the answer is to say, or
    none to leave it alone, and may change more by itself. `at_first_look`, if there is one, is
    called when minos has read the very first register of the controller, before it orders anything.
    The PC stands still during both."""

    def __init__(self, project, evidence, file, change, at_first_look=None, index=0):
        """Connects to the emulator's debugging channel, whose file `debugging_words` gave."""
        self.at_first_look = at_first_look
        self.began = None
        self.evidence = evidence
        self.change = change
        self.is_over = False
        self.problem = None
        self.stood_still = 0
        self.debugger = Debugger(file)
        self.controller = Controller(self.debugger, project, index)
        self.listener = threading.Thread(target=self.listen, daemon=True)

    def __enter__(self):
        self.listener.start()
        return self

    def __exit__(self, problem_type, problem, trace):
        self.is_over = True
        self.listener.join(REPLY_LIMIT)
        self.debugger.close()
        if self.problem is not None and problem_type is None:
            raise self.problem

    def end(self):
        """Lets the PC run for good, without anybody listening. Before keys are pressed: each report
        rings a bell too, and the emulator takes no key while the PC stands still for one."""
        self.is_over = True
        self.listener.join(REPLY_LIMIT)
        if self.problem is None:
            self.debugger.stop()
            self.debugger.let_go()

    def listen(self):
        """Goes from bell to bell until it is over."""
        try:
            controller = self.controller
            first_register = (controller.base, 4, True)
            self.debugger.watch(*first_register)
            self.debugger.go_on()
            if not self.has_stopped():
                return
            self.began = time.monotonic()
            self.debugger.forget_watch(*first_register)
            if self.at_first_look is not None:
                self.at_first_look()
            controller.find_registers()
            controller.watch_bells()
            self.debugger.go_on()
            while self.has_stopped():
                stopped = time.monotonic()
                for question in controller.unread_answers():
                    code = self.change(controller, question)
                    if code is not None:
                        controller.change_answer(question, code)
                    words = f"port {question.port}: {question.step}"
                    self.evidence.note("asked", words + ("" if code is None else f" -> {code}"))
                self.stood_still += time.monotonic() - stopped
                self.debugger.go_on()
        except ConnectionError:
            pass  # The emulator has ended, and with it what there was to hear.
        except Exception as problem:  # Told to the check itself when it ends.
            self.problem = problem

    def time_since_first_look(self):
        """Seconds the PC has run since minos first looked at the controller."""
        return time.monotonic() - self.began - self.stood_still

    def has_stopped(self):
        """Waits for the next bell. Says no once nobody needs to know any more."""
        while not self.is_over:
            if self.debugger.wait_for_stop(0.2):
                return True
        return False


# A memory guard, as the PC's firmware may leave it.

GUARD = 0xFED90000
"""Where the emulator's memory guard has its registers."""
KERNEL = b"KERNEL  ELF"
"""The kernel's file, as its folder entry in the image names it."""
KERNEL_ENTRY = 24
"""Where that file says at which address the kernel begins, a number of 8 bytes."""


GUARDS_IN_WINDOW = 1024 * 1024
"""How far behind the registers of the first controller minos reaches those of the first guard."""


def watch_guards_orders(debugger, project):
    """Stops the PC right after minos wrote an order to the first memory guard (11.4.4.1)."""
    debugger.watch(Controller(debugger, project).base + GUARDS_IN_WINDOW + 0x18, 4)


def switch_guard_on(debugger, image):
    """Lets a PC that has not started yet run up to the kernel's first instruction, and switches its
    memory guard on there, with an empty table: no device reaches any memory. The PC stands still
    after that. `image` is what it starts from."""
    kernel = find_file(image, KERNEL).first_sector * SECTOR_SIZE
    entry = struct.unpack_from("<Q", image.read_bytes(), kernel + KERNEL_ENTRY)[0]
    debugger.stop_at(entry)
    debugger.go_on()
    if not debugger.wait_for_stop(REPLY_LIMIT):
        raise Failure("The kernel did not start.")
    debugger.forget_stop_at(entry)

    def order(bit):
        """Orders the guard to do something, and looks whether it says that it did (11.4.4)."""
        before = debugger.numbers(GUARD + 0x1C, 1, real=True)[0]
        debugger.write(GUARD + 0x18, struct.pack("<I", before | 1 << bit), real=True)
        if not debugger.numbers(GUARD + 0x1C, 1, real=True)[0] >> bit & 1:
            raise Failure(f"The memory guard did not follow order {bit}.")

    table = empty_page(debugger)
    debugger.write(GUARD + 0x20, struct.pack("<Q", table), real=True)
    order(30)  # Take the table.
    order(31)  # Guard.


def empty_page(debugger):
    """The real address of a page of memory with nothing but zeros in it."""
    page = 4096
    for address in range(64 * 1024 * 1024, 128 * 1024 * 1024, page):
        if not any(debugger.read(address, page, real=True)):
            return address
    raise Failure("The PC has no empty page of memory.")
