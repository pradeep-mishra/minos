"""One run of the kit: the fresh copy of minos it tests, built by the README's own command.

The project is found from where this file is, not from the folder the command is given in. So the
kit inside a copy of the project tests that copy and nothing else.
"""

import os
import shlex
import shutil
import tempfile
import threading
from pathlib import Path

from kit.checks import Failure
from kit.command import run_command
from kit.emulator import Emulator
from kit.evidence import Evidence

PROJECT = Path(__file__).resolve().parent.parent.parent

BUILD = "## Build it"
"""The README's heading over the build command."""
START = "## Start it"
"""The README's heading over the start command."""


def git(*words):
    """Asks git about the project, and gives the lines of its answer."""
    if not (PROJECT / ".git").exists():
        raise Failure(
            "This folder was not made by git clone, and the checks and the recording need what "
            'that keeps.\nGet minos as the README says under "Get the code", and run this there.'
        )
    result = run_command(["git", "-C", str(PROJECT), *words], errors=None)
    if result.returncode != 0:
        raise Failure(f"git {' '.join(words)} failed.")
    return result.stdout.splitlines()


def version_name():
    """The saved version under test, which its evidence is kept under. Work that is not saved is
    marked so."""
    version = git("rev-parse", "--short", "HEAD")[0]
    return f"{version}-unsaved" if git("status", "--porcelain") else version


def readme_command(heading, readme):
    """The one command under a heading of the README, as separate words."""
    _, _, section = readme.read_text().partition(f"\n{heading}\n")
    block = section.partition("\n## ")[0].partition("```\n")[2].partition("```")[0]
    commands = block.strip().splitlines()
    if len(commands) != 1:
        raise Failure(f'The README has no single command under "{heading}".')
    words = shlex.split(commands[0])
    # Whatever the README says, the kit runs nothing but the project's own tool.
    if words[:2] != ["cargo", "run"]:
        raise Failure(f'The README\'s command under "{heading}" is not the project\'s own tool.')
    return words


class Run:
    """The fresh copy and everything made in it. Removed at the end; the evidence stays."""

    def __init__(self):
        """Copies the project as it stands into a new folder outside it."""
        names = git("ls-files", "--cached", "--others", "--exclude-standard")
        self.folder = Path(tempfile.mkdtemp(prefix="minos-proof-"))
        self.project = self.folder / "minos"
        self.lock = threading.Lock()
        self.cargo_lock = threading.Lock()
        self.built_image = None
        self.folders = 0
        for name in names:
            if (PROJECT / name).is_file():
                (self.project / name).parent.mkdir(parents=True, exist_ok=True)
                shutil.copy(PROJECT / name, self.project / name)

    def close(self):
        """Removes everything but the evidence."""
        shutil.rmtree(self.folder, ignore_errors=True)

    def command(self, words, folder=None):
        """Runs a command in the fresh copy, or in another folder of this run, and gives its result
        with all it printed."""
        return run_command(words, folder or self.project)

    def image(self):
        """The image, built once in the fresh copy by the README's build command."""
        with self.lock:
            if self.built_image is None:
                result = self.command(readme_command(BUILD, self.project / "README.md"))
                path = self.project / "image" / "minos.img"
                if result.returncode != 0 or not path.exists():
                    raise Failure(f"The README's build command failed.\n{result.stdout}")
                self.built_image = path
        return self.built_image

    def copy_of_image(self):
        """A copy of the image that belongs to one check alone, so checks side by side cannot
        disturb each other. `cp -c` makes one that takes no room until it is changed."""
        copy = self.new_folder() / "minos.img"
        result = self.command(["cp", "-c", str(self.image()), str(copy)])
        if result.returncode != 0:
            raise Failure(f"The image could not be copied.\n{result.stdout}")
        return copy

    def new_folder(self):
        """An empty folder. Its name is short, since a control file's whole path must stay under
        104 characters."""
        with self.lock:
            self.folders += 1
            folder = self.folder / str(self.folders)
        folder.mkdir()
        return folder

    def start(self, evidence, *extra_words, image=None, window=False):
        """Starts minos with the README's start command and no window; only the window run asks for
        one. The settings stay the README's; words added here only say what this check needs
        besides."""
        image = image or self.copy_of_image()
        command = readme_command(START, self.project / "README.md")
        command += ["-set", f"drive.stick.file={image}", *extra_words]
        folder = str(self.new_folder())
        # Each time Cargo is asked to run the build tool, it first puts the tool in its place anew.
        # Another start at that very moment would not find it, so they go one by one.
        with self.cargo_lock:
            pc = Emulator(command, self.project, folder, evidence, window)
        drives = [drive["inserted"]["file"] for drive in pc.ask("query-block") if "inserted" in drive]
        if str(image) not in drives:
            pc.stop()
            raise Failure(f"The emulator did not start from this check's own image: {drives}")
        return pc


def evidence_for(check):
    """Where the evidence of a check goes.

    In the main folder, which holds `.ril`, it is part of the proof. In a builder's copy it stays
    with the copy's own build output, since a run there proves nothing.
    """
    is_main_folder = (PROJECT / ".ril").is_dir()
    top = PROJECT / (".ril/evidence" if is_main_folder else "target/evidence")
    return Evidence(top / check.scenario / version_name() / check.name)
