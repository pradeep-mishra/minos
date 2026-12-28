"""Drives one emulator, without a window unless one is asked for: presses keys on its built-in
keyboard, takes pictures of its screen and reads them.

It is talked to through QEMU's own control channel (QMP): one line of JSON for each request and
each answer, over a socket that is a file in the run's folder.
"""

import json
import os
import select
import socket
import subprocess
import threading
import time

from kit.checks import Failure
from kit.command import END_LIMIT
from kit.picture import Picture
from kit.screen import FULL_CURSOR, HOLLOW_CURSOR, Unreadable, differences, read

START_LIMIT = 30
"""Seconds minos may take to start before the check gives up. How fast it must be is the startup
check's matter."""
ANSWER_LIMIT = 5
"""Seconds an answer may take."""
REPLY_LIMIT = 30
"""Seconds the emulator itself may take to reply to a request, the picture it asks for included."""
LOOK_AGAIN = 0.05
"""Seconds after which to look for something new from the emulator, told of it or not. On rare
occasions the Mac forgets to tell."""
PIPE_PIECE = 1 << 20
"""The most bytes to take from a pipe or a socket at once."""
KEY_PAUSE = 0.02
"""Seconds between two key codes. The emulated keyboard holds only 16, so a faster driver would lose
some; no person types this fast."""
LOOK_PAUSE = 0.1
"""Seconds between two pictures while waiting. Taking them without pause slows minos down."""

SAME_KEYS = "abcdefghijklmnopqrstuvwxyz0123456789"
"""Characters whose keys the emulator calls by the character itself."""
OTHER_KEYS = {
    " ": "spc",
    "-": "minus",
    "=": "equal",
    "[": "bracket_left",
    "]": "bracket_right",
    "\\": "backslash",
    ";": "semicolon",
    "'": "apostrophe",
    "`": "grave_accent",
    ",": "comma",
    ".": "dot",
    "/": "slash",
}
"""The emulator's names for the other keys that type a character."""
WITH_SHIFT = dict(zip('~!@#$%^&*()_+{}|:"<>?', "`1234567890-=[]\\;',./"))
"""For each character that needs Shift on a US keyboard, the one its key types without."""
WITH_SHIFT.update({character.upper(): character for character in SAME_KEYS if character.isalpha()})


def key_for(character):
    """The emulator's name of the key that types a character, and whether Shift is needed."""
    plain = WITH_SHIFT.get(character, character)
    return OTHER_KEYS.get(plain, plain), character in WITH_SHIFT


class NoReply(Failure):
    """The emulator itself no longer replies. Asking it anything else is no use."""


class Emulator:
    """A running emulator. Used with `with`, so that it is always stopped at the end."""

    def __init__(self, command, project, folder, evidence, window=False):
        """Starts it with the given command, as a person in the project's folder would. `folder`
        is a new one for its control files. Without `window`, nothing shows on the Mac."""
        self.evidence = evidence
        self.events = []
        self.channel = None
        channel_file = os.path.join(folder, "q")
        # The emulator writes a picture in thousands of small pieces. Into a file that takes seconds
        # on some Macs, and minos stands still meanwhile. Into a pipe it takes no time.
        self.picture_pipe = os.path.join(folder, "picture")
        os.mkfifo(self.picture_pipe)
        command = command + ["-qmp", f"unix:{channel_file},server=on,wait=off"]
        if not window:
            command += ["-display", "none"]
        evidence.note("command", command)
        self.started = time.monotonic()
        # The README's command turns into the emulator, so its process is the emulator's.
        self.process = subprocess.Popen(
            command,
            cwd=project,
            stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
        self.printed = []
        self.listener = threading.Thread(target=self.keep_printed, daemon=True)
        self.listener.start()
        try:
            self.connect(channel_file)
        except BaseException:
            self.stop()
            raise

    def __enter__(self):
        return self

    def __exit__(self, problem_type, problem, trace):
        try:
            replies = problem_type is not None and not issubclass(problem_type, NoReply)
            if replies and self.process.poll() is None:
                self.save_look("at-the-failure")
        except (OSError, ValueError, Failure):
            pass  # The failure itself matters more than its picture.
        finally:
            try:
                self.stop()
            except Failure as not_stopped:
                self.evidence.note("not stopped", not_stopped)
                if problem_type is None:
                    raise

    def keep_printed(self):
        """Keeps every line the build tool and the emulator print, until they end."""
        for line in self.process.stdout:
            self.printed.append(line)

    def all_printed(self):
        """All that was printed, once the emulator has ended or is about to."""
        self.listener.join(END_LIMIT)
        return "".join(self.printed)

    def stop(self):
        """Ends the emulator, if it has not ended by itself."""
        if self.process.poll() is None:
            self.process.kill()
        if self.channel is not None:
            self.channel.close()
        try:
            self.evidence.note("exit code", self.process.wait(END_LIMIT))
        except subprocess.TimeoutExpired:
            number = self.process.pid
            raise Failure(f"The emulator, process {number}, could not be stopped.") from None
        self.listener.join(END_LIMIT)
        if self.listener.is_alive():
            raise Failure("The emulator has ended, but something keeps its output open.")
        self.process.stdout.close()

    # The control channel.

    def connect(self, channel_file):
        """Waits until the emulator listens, and greets it."""
        while self.channel is None:
            if self.process.poll() is not None:
                raise Failure("The emulator did not start.\n" + self.all_printed())
            if time.monotonic() - self.started > START_LIMIT:
                raise Failure("The emulator did not answer in time.\n" + "".join(self.printed))
            channel = socket.socket(socket.AF_UNIX)
            channel.settimeout(REPLY_LIMIT)
            try:
                channel.connect(channel_file)
                self.channel = channel
            except OSError:
                channel.close()
                time.sleep(0.01)
        self.received = b""
        deadline = time.monotonic() + REPLY_LIMIT
        while self.next_message() is None:  # Its greeting.
            self.wait_for_news(deadline, "The emulator did not greet", self.channel)
        self.ask("qmp_capabilities")

    def ask(self, request, **arguments):
        """Sends a request and gives the answer. Events that come before it are kept."""
        deadline = time.monotonic() + REPLY_LIMIT
        self.send(request, arguments)
        while True:
            answer = self.answer_to(request)
            if answer is not None:
                return answer["return"]
            self.wait_for_news(deadline, f"The emulator gave no answer to {request}", self.channel)

    def send(self, request, arguments):
        """Sends a request."""
        message = json.dumps({"execute": request, "arguments": arguments})
        try:
            self.channel.settimeout(REPLY_LIMIT)
            self.channel.sendall(message.encode() + b"\n")
        except socket.timeout:
            raise NoReply(f"The emulator took no request in {REPLY_LIMIT} seconds.") from None

    def answer_to(self, request):
        """The answer to the request sent last, or none if it is not there yet. Never waits."""
        while True:
            message = self.next_message()
            if message is None:
                return None
            if "event" in message:
                self.events.append(message["event"])
            elif "error" in message:
                raise ValueError(f"{request}: {message['error']['desc']}")
            else:
                return message

    def next_message(self):
        """The next whole message from the emulator, or none if there is none yet. Never waits."""
        self.channel.setblocking(False)
        while b"\n" not in self.received:
            try:
                piece = self.channel.recv(PIPE_PIECE)
            except BlockingIOError:
                return None
            if not piece:
                raise ConnectionError("The emulator has ended.")
            self.received += piece
        line, _, self.received = self.received.partition(b"\n")
        return json.loads(line)

    def wait_for_news(self, deadline, problem, *sources):
        """Sleeps until one of the sources has something new, but only for a moment: whoever calls
        this looks for himself afterwards, told or not. Fails once the deadline has passed."""
        if time.monotonic() > deadline:
            raise NoReply(f"{problem} in {REPLY_LIMIT} seconds.")
        select.select(sources, [], [], LOOK_AGAIN)

    # The keyboard.

    def send_key(self, key, is_down):
        """Presses a key or lets it go."""
        event = {"type": "key", "data": {"down": is_down, "key": {"type": "qcode", "data": key}}}
        self.ask("input-send-event", events=[event])
        time.sleep(KEY_PAUSE)

    def press(self, *keys):
        """Presses keys and lets them go, all held together, such as `shift` and `a`."""
        self.evidence.note("keys", "+".join(keys))
        for key in keys:
            self.send_key(key, True)
        for key in reversed(keys):
            self.send_key(key, False)

    def type(self, words):
        """Types some text."""
        self.evidence.note("typed", words)
        for character in words:
            key, needs_shift = key_for(character)
            if needs_shift:
                self.send_key("shift", True)
            self.send_key(key, True)
            self.send_key(key, False)
            if needs_shift:
                self.send_key("shift", False)

    def run(self, words):
        """Types a line and presses Enter."""
        self.type(words)
        self.press("ret")

    def run_last(self, words):
        """Types a line and holds Enter down. For a command that ends the session: the emulator may
        be gone before the key could come up again."""
        self.type(words)
        self.evidence.note("keys", "ret, held")
        self.send_key("ret", True)

    # The screen.

    def picture(self):
        """Takes a picture of the screen.

        The emulator writes it into the pipe and answers when it is done. Both are listened to at
        once, since it cannot finish writing before somebody reads."""
        deadline = time.monotonic() + REPLY_LIMIT
        pieces = []
        pipe = os.open(self.picture_pipe, os.O_RDONLY | os.O_NONBLOCK)
        # While we could write to it ourselves, the pipe does not count as ended. So it does not
        # seem to end before the emulator has opened it.
        held_open = os.open(self.picture_pipe, os.O_WRONLY | os.O_NONBLOCK)
        try:
            self.send("screendump", {"filename": self.picture_pipe})
            while True:
                try:
                    piece = os.read(pipe, PIPE_PIECE)
                except BlockingIOError:
                    piece = None  # Nothing there now, but the emulator may still write.
                if piece:
                    pieces.append(piece)
                elif piece is not None:
                    return Picture.from_ppm(b"".join(pieces))  # Nobody can write any more.
                elif held_open is not None and self.answer_to("screendump") is not None:
                    os.close(held_open)
                    held_open = None
                else:
                    sources = [pipe] if held_open is None else [pipe, self.channel]
                    self.wait_for_news(deadline, "The picture of the screen did not end", *sources)
        finally:
            os.close(pipe)
            if held_open is not None:
                os.close(held_open)

    def save_look(self, name):
        """Keeps the picture of this moment, and the text read from it, as evidence."""
        picture = self.picture()
        self.evidence.looks += 1
        name = f"{self.evidence.looks:02}-{name}"
        self.evidence.save(f"{name}.png", picture.to_png())
        try:
            screen = read(picture)
            words = "Not drawn by minos." if screen is None else screen.words()
        except Unreadable as problem:
            words = str(problem)
        self.evidence.save(f"{name}.txt", words.encode() + b"\n")

    def wait_for(self, what, is_there, limit=ANSWER_LIMIT, still_limit=ANSWER_LIMIT):
        """Looks at the screen until `is_there` says yes to it, and gives that screen.

        Gives up after `limit` seconds, or sooner if minos has drawn something else and changed
        nothing for `still_limit` seconds, normally as long as an answer may take: then waiting
        longer is no use."""
        started = last_change = time.monotonic()
        last_seen = None
        while True:
            seen = None
            try:
                screen = read(self.picture())
                if screen is not None:
                    if is_there(screen):
                        return screen
                    seen = screen.words()
            except Unreadable as problem:
                # Perhaps minos was still drawing. If it stays like that, the time runs out.
                seen = str(problem)
            except ConnectionError:
                printed = self.all_printed()
                raise Failure(f"The emulator ended while waiting for {what}.\n{printed}") from None
            now = time.monotonic()
            if seen is None or seen != last_seen:
                last_seen, last_change = seen, now
            if now > started + limit or now > last_change + still_limit:
                waited = f"Waited {now - started:.0f} seconds for {what}."
                raise Failure(f"{waited} On the screen then:\n{seen or 'Nothing drawn by minos.'}")
            time.sleep(LOOK_PAUSE)

    def wait_for_prompt(self, number, limit=ANSWER_LIMIT):
        """Waits for the prompt with this number, ready for typing, in the last row."""
        start = f"{number:>5} > "
        return self.wait_for(
            f"prompt {number}",
            lambda screen: bool(screen.rows)
            and screen.rows[-1].words.startswith(start)
            and screen.rows[-1].words[-1] in (FULL_CURSOR, HOLLOW_CURSOR),
            limit,
        )

    def expect(self, name, rows, limit=ANSWER_LIMIT):
        """Waits until the whole screen holds exactly these rows, and keeps the picture of it."""
        last_seen = []

        def is_there(screen):
            """Compares, and remembers the screen for the report if the time runs out."""
            last_seen[:] = [screen.rows]
            return screen.rows == rows

        try:
            self.wait_for(name, is_there, limit)
        except NoReply:
            raise
        except Failure:
            if not last_seen:
                raise
            different = differences(rows, last_seen[0])
            raise Failure(f"The screen is not as expected: {name}.\n{different}") from None
        self.save_look(name)

    def wait_for_printed(self, words, limit):
        """Waits until the emulator has printed these words, and gives all it printed."""
        deadline = time.monotonic() + limit
        while words not in "".join(self.printed):
            if self.process.poll() is not None or time.monotonic() > deadline:
                printed = "".join(self.printed)
                raise Failure(f'"{words}" was never printed. This was:\n{printed}')
            time.sleep(LOOK_PAUSE)
        return "".join(self.printed)

    def wait_for_end(self, limit):
        """Waits until the emulator ends by itself, and gives its exit code."""
        try:
            return self.process.wait(limit)
        except subprocess.TimeoutExpired:
            raise Failure(f"The emulator did not end by itself in {limit} seconds.") from None
