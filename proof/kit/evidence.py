"""Keeps what a check saw: pictures, the text read from them, keys sent, commands, exit codes."""

import json
import time


class Evidence:
    """The evidence of one check, in a folder of its own."""

    def __init__(self, folder):
        """Starts with an empty folder: an earlier run's evidence is not this one's."""
        self.folder = folder
        folder.mkdir(parents=True, exist_ok=True)
        for old in folder.iterdir():
            old.unlink()
        self.started = time.monotonic()
        # Pictures are numbered through all emulators a check starts, so none replaces another.
        self.looks = 0
        self.log = open(folder / "log.txt", "w")

    def note(self, what, value):
        """Writes a line to the log, with the seconds since the check began."""
        if isinstance(value, (list, dict)):
            value = json.dumps(value)
        self.log.write(f"{time.monotonic() - self.started:8.3f}  {what}: {value}\n")

    def save(self, name, contents):
        """Saves a file and notes it in the log."""
        (self.folder / name).write_bytes(contents)
        self.note("saved", name)

    def close(self):
        """Ends the log."""
        self.log.close()
