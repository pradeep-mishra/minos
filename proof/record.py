"""Makes the moving picture at the top of the README: starts minos in the emulator, types on its
keyboard and records the screen.

    python3 proof/record.py

It builds the image from the code as it stands and shows no window. Everything in the picture was on
the emulated screen, for as long as it stood there; only each pixel is made two by two, so that the
letters stay sharp on a Mac's fine screen. It ends with `reboot`: minos comes back to its opening
screen, which is where the picture begins again.
"""

import sys
import time

# Python would keep a second form of every file beside it, which only clutters the folder.
sys.dont_write_bytecode = True

from kit import gif  # noqa: E402
from kit.checks import Failure  # noqa: E402
from kit.emulator import START_LIMIT, key_for  # noqa: E402
from kit.evidence import Evidence  # noqa: E402
from kit.project import PROJECT, Run  # noqa: E402
from kit.screen import Unreadable, read  # noqa: E402

FILE = PROJECT / "pictures" / "minos.gif"
"""The finished moving picture. The README shows it."""

SMALL_SCREEN = ["-global", "VGA.xres=640", "-global", "VGA.yres=480"]
"""Words for the emulator: the smallest screen minos works on. Its letters are as large as the
README's own, so they need not be shrunk to fit the page."""
SCALE = 2
"""How many pixels wide and high each of the screen's becomes."""

OPENING_PAUSE = 2.5
"""Seconds to look at the opening screen before the first key."""
KEY_TIME = 0.11
"""Seconds from one key to the next, as an unhurried person types."""
ENTER_PAUSE = 0.35
"""Seconds between the last letter of a command and Enter."""
SCENE = [
    ("help", 5.5),
    ("echo Hello, World!", 2),
    ("cpu", 2.5),
    ("memory", 3),
    ("devices", 4),
]
"""What is typed, and how many seconds there are to read the answer."""

LOOK_PAUSE = 0.02
"""Seconds between two pictures. Taking them without pause slows minos down."""


class Recorder:
    """Keeps each new picture of the screen, with the second it was taken."""

    def __init__(self, pc):
        """Starts the clock."""
        self.pc = pc
        self.started = time.monotonic()
        self.moments = []

    def now(self):
        """Seconds since the recording began."""
        return time.monotonic() - self.started

    def look(self):
        """Takes a picture and keeps it if it is new. Gives the screen as text, or none when it is
        not minos's. A picture taken while minos was halfway through a letter is passed over: the
        next one is only a moment later."""
        second, picture = self.now(), self.pc.picture()
        try:
            screen = read(picture)
        except Unreadable:
            return None
        if not self.moments or self.moments[-1][1] != picture:
            self.moments.append((second, picture))
        return screen

    def watch(self, until):
        """Records until that second, and gives the last screen."""
        while True:
            screen = self.look()
            if self.now() >= until:
                return screen
            time.sleep(LOOK_PAUSE)

    def press(self, character):
        """Presses the key of one character and records until it is time for the next."""
        next_key = self.now() + KEY_TIME
        key, needs_shift = key_for(character)
        self.pc.press(*(["shift"] if needs_shift else []), key)
        self.watch(next_key)

    def run(self, words):
        """Types a command and presses Enter."""
        for character in words:
            self.press(character)
        self.watch(self.now() + ENTER_PAUSE)
        self.pc.press("ret")


def record(pc):
    """Plays the scene, and gives the pictures and the second at which the last one ends."""
    opening = pc.wait_for_prompt(1, START_LIMIT)
    recorder = Recorder(pc)
    recorder.watch(OPENING_PAUSE)
    for number, (command, reading_time) in enumerate(SCENE, 2):
        recorder.run(command)
        screen = recorder.watch(recorder.now() + reading_time)
        if screen is None or not screen.rows[-1].words.startswith(f"{number:>5} > "):
            raise Failure(f"minos did not finish its answer to {command} in time.")
    recorder.run("reboot")
    give_up = recorder.now() + START_LIMIT
    while recorder.look() != opening:
        if recorder.now() > give_up:
            raise Failure("minos did not come back after the restart.")
        time.sleep(LOOK_PAUSE)
    # The picture just taken is the same as the first, so the first takes its place.
    end, _ = recorder.moments.pop()
    return recorder.moments, end


def main():
    """Records, writes the file, and says where it is."""
    run = Run()
    try:
        with run.start(Evidence(run.new_folder()), *SMALL_SCREEN) as pc:
            moments, end = record(pc)
    finally:
        run.close()
    contents = gif.write(moments, end, SCALE)
    FILE.parent.mkdir(exist_ok=True)
    FILE.write_bytes(contents)
    print(f"{FILE}: {end:.0f} seconds, {len(contents) / 1000:.0f} KB")


if __name__ == "__main__":
    try:
        main()
    except Failure as problem:
        sys.exit(str(problem))
