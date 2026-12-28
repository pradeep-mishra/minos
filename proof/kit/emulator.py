"""Drives one emulator, without a window unless one is asked for: presses keys on its built-in
keyboard, takes pictures of its screen and reads them.

It is talked to through QEMU's own control channel (QMP): one line of JSON for each request and
each answer, over a socket that is a file in the run's folder.
"""

import json
import os
import socket
import subprocess
import threading
import time

from kit.checks import Failure
from kit.picture import Picture
from kit.screen import FULL_CURSOR, HOLLOW_CURSOR, Unreadable, differences, read

START_LIMIT = 30
"""Seconds minos may take to start before the check gives up. How fast it must be is the startup
check's matter."""
ANSWER_LIMIT = 5
"""Seconds an answer may take."""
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
        if problem_type is not None and self.process.poll() is None:
            try:
                self.save_look("at-the-failure")
            except (OSError, ValueError):
                pass  # The failure itself matters more than its picture.
        self.stop()

    def keep_printed(self):
        """Keeps every line the build tool and the emulator print, until they end."""
        for line in self.process.stdout:
            self.printed.append(line)

    def stop(self):
        """Ends the emulator, if it has not ended by itself."""
        if self.process.poll() is None:
            self.process.kill()
        self.evidence.note("exit code", self.process.wait())
        self.listener.join()
        self.process.stdout.close()
        if self.channel is not None:
            self.lines.close()
            self.channel.close()

    # The control channel.

    def connect(self, channel_file):
        """Waits until the emulator listens, and greets it."""
        while self.channel is None:
            if self.process.poll() is not None:
                self.listener.join()
                raise Failure("The emulator did not start.\n" + "".join(self.printed))
            if time.monotonic() - self.started > START_LIMIT:
                raise Failure("The emulator did not answer in time.\n" + "".join(self.printed))
            channel = socket.socket(socket.AF_UNIX)
            try:
                channel.connect(channel_file)
                self.channel = channel
            except OSError:
                channel.close()
                time.sleep(0.01)
        self.channel.settimeout(START_LIMIT)
        self.lines = self.channel.makefile("r")
        self.lines.readline()
        self.ask("qmp_capabilities")

    def ask(self, request, **arguments):
        """Sends a request and gives the answer. Events that come before it are kept."""
        message = json.dumps({"execute": request, "arguments": arguments})
        self.channel.sendall(message.encode() + b"\n")
        while True:
            line = self.lines.readline()
            if not line:
                raise ConnectionError("The emulator has ended.")
            answer = json.loads(line)
            if "event" in answer:
                self.events.append(answer["event"])
            elif "error" in answer:
                raise ValueError(f"{request}: {answer['error']['desc']}")
            else:
                return answer["return"]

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
        """Takes a picture of the screen."""
        contents = []

        def take_from_pipe():
            """Reads until the emulator has written the whole picture."""
            with open(self.picture_pipe, "rb") as pipe:
                contents.append(pipe.read())

        reader = threading.Thread(target=take_from_pipe, daemon=True)
        reader.start()
        try:
            self.ask("screendump", filename=self.picture_pipe)
        except (ValueError, OSError):
            # The emulator never opened the pipe, so the reader still waits for somebody to.
            try:
                os.close(os.open(self.picture_pipe, os.O_WRONLY | os.O_NONBLOCK))
            except OSError:
                pass
            raise
        reader.join()
        return Picture.from_ppm(contents[0])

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
                self.listener.join()
                printed = "".join(self.printed)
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
