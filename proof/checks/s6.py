"""S6: a crash says what went wrong. The crash-test copy of minos breaks itself on purpose."""

import re
import threading
import time

from checks.s1 import HELP_ANSWER, OPENING
from kit.checks import PROGRAMS, Failure, Stage, check, expect_equal
from kit.emulator import START_LIMIT, Emulator
from kit.picture import Picture
from kit.project import readme_command
from kit.screen import (
    CRASH_STRONG,
    CRASH_TEXT,
    EMPTY_ROW,
    TYPED,
    differences,
    line,
    prompt,
    read,
)

REACHED_BY = PROGRAMS + ("README.md", "proof/checks/s1.py")
"""Files whose change can turn a check of this file. S1's says what the opening screen
shows, and what `help` answers."""

CRASH_TEST = "## See a crash"
"""The README's heading over the crash-test command."""
CRASH_SOURCE = "kernel/src/commands/crash.rs"
"""The file that breaks minos."""

HELP_WITH_CRASH = [
    *HELP_ANSWER[:-1],
    line((f"{'crash':<10}", TYPED), "Break minos on purpose"),
    EMPTY_ROW,
    HELP_ANSWER[-1],
]
"""The crash-test copy's answer to `help`, as in `answer-help-crash-test-copy.png`."""

CHOICES = [
    line((f"{choice:<14}", TYPED), purpose)
    for choice, purpose in [
        ("crash code", "Make minos's own code fail"),
        ("crash memory", "Use memory minos must not touch"),
        ("crash stack", "Run out of stack"),
    ]
]
"""What `crash` lists, as in the chosen picture `crash-choices.png`."""

STAYS_FOR = 10
"""Seconds after which a crash message must still be there."""

IMAGE_LOCK = threading.Lock()
IMAGES = []
"""The crash-test image, once it is built. Only touched by whoever holds the lock."""


def crash_test_image(run):
    """The crash-test image, built once by the README's own command, which also starts it."""
    with IMAGE_LOCK:
        if not IMAGES:
            # Both builds leave their kernel in the same place, so they must not overlap.
            run.image()
            command = readme_command(CRASH_TEST, run.project / "README.md")
            with run.cargo_lock:
                # With this word the emulator only says its version, so all time goes to the build.
                result = run.command(command + ["-version"])
            built = run.project / "image" / "minos-crash-test.img"
            if result.returncode != 0 or not built.exists():
                raise Failure(f"The README's crash-test command failed.\n{result.stdout}")
            # Each start writes the image again, so what the checks copy is kept apart from it.
            kept = run.new_folder() / "crash-test.img"
            copy_file(run, built, kept)
            IMAGES.append(kept)
    return IMAGES[0]


def copy_file(run, source, copy):
    """Copies an image. `cp -c` makes a copy that takes no room until it is changed."""
    result = run.command(["cp", "-c", str(source), str(copy)])
    if result.returncode != 0:
        raise Failure(f"The image could not be copied.\n{result.stdout}")


def start_crash_test(run, evidence, *extra_words):
    """Starts a fresh crash-test copy of minos with the README's command, from an image of its own,
    and waits for the prompt."""
    image = run.new_folder() / "minos.img"
    copy_file(run, crash_test_image(run), image)
    command = readme_command(CRASH_TEST, run.project / "README.md")
    command += ["-set", f"drive.stick.file={image}", *extra_words]
    with run.cargo_lock:
        pc = Emulator(command, run.project, str(run.new_folder()), evidence)
    try:
        pc.wait_for_prompt(1, START_LIMIT)
    except BaseException:
        pc.stop()
        raise
    return pc


def crash_message(labelled):
    """The whole screen after a crash, as in the chosen pictures `crashed-....png`. What is given
    are the rows in its middle, each a label and what stands beside it."""
    return [
        line(("minos has crashed.", CRASH_STRONG)),
        EMPTY_ROW,
        *(line((label, CRASH_STRONG), (value, CRASH_TEXT)) for label, value in labelled),
        EMPTY_ROW,
        line(("Switch this PC off and on again.", CRASH_TEXT)),
        line(("If it does not switch off, hold the power button until it does.", CRASH_TEXT)),
    ]


def expected_messages(run):
    """The message of each choice. The line and the address come from the source itself."""
    source = (run.project / CRASH_SOURCE).read_text()
    lines = enumerate(source.splitlines(), 1)
    breaking = [number for number, text in lines if re.match(r"\s*panic!\(", text)]
    addresses = re.findall(r"^\s*const \w+: u64 = (0x[0-9a-f_]+);", source, re.MULTILINE)
    if len(breaking) != 1 or len(addresses) != 1:
        found = f"lines {breaking}, addresses {addresses}"
        raise Failure(f"{CRASH_SOURCE} must fail on one line and name one address, not {found}.")
    return {
        "crash code": crash_message([
            ("What   ", "minos's own code failed: crash code broke it on purpose."),
            ("Where  ", f"{CRASH_SOURCE}, line {breaking[0]}"),
        ]),
        "crash memory": crash_message([
            ("What   ", "Bad memory access: minos used memory it must not touch."),
            ("Where  ", f"Address {int(addresses[0], 16):#x}"),
        ]),
        "crash stack": crash_message([("What   ", "minos ran out of stack.")]),
    }


def expect_no_restart(pc):
    """Fails if the emulator has reported that the PC restarted or went off."""
    # Events are read together with an answer, so one is asked for.
    status = pc.ask("query-status")["status"]
    ended = [event for event in pc.events if event in ("RESET", "SHUTDOWN", "GUEST_PANICKED")]
    expect_equal("The emulator's state and reports of a restart", ("running", []), (status, ended))


def crash_and_stay(run, evidence, command):
    """Breaks minos with its very first command. The message must stand there unchanged later on,
    whatever is typed."""
    with start_crash_test(run, evidence) as pc:
        pc.run(command)
        pc.expect("crashed", expected_messages(run)[command])
        before = pc.picture()
        shown = time.monotonic()
        pc.run("help")
        pc.press("up")
        time.sleep(max(0, shown + STAYS_FOR - time.monotonic()))
        pc.save_look(f"{STAYS_FOR}-seconds-later")
        if pc.picture() != before:
            raise Failure(f"The message did not stay unchanged for {STAYS_FOR} seconds.")
        expect_no_restart(pc)


@check(
    "crash-choices",
    "S6",
    "`help` lists `crash`, and `crash` alone or misspelt breaks nothing",
    reached_by=REACHED_BY,
)
def crash_choices(run, evidence):
    """Every wrong way to type it lists the choices, and the next command still works."""
    with start_crash_test(run, evidence) as pc:
        pc.run("clear")
        pc.expect("cleared", [prompt(2)])
        pc.run("help")
        pc.expect("help", [prompt(2, "help", cursor=""), *HELP_WITH_CRASH, EMPTY_ROW, prompt(3)])
        pc.run("clear")
        pc.expect("cleared-again", [prompt(4)])
        rows = []
        for number, command in enumerate(["crash", "crash hello", "crash code x"], 4):
            pc.run(command)
            rows += [prompt(number, command, cursor=""), *CHOICES, EMPTY_ROW]
            pc.expect(command.replace(" ", "-"), rows + [prompt(number + 1)])
        pc.run("echo still here")
        rows += [prompt(7, "echo still here", cursor=""), line("still here"), EMPTY_ROW, prompt(8)]
        pc.expect("still-works", rows)


@check(
    "crash-code",
    "S6",
    "`crash code` names the source file and line, and the message stays",
    reached_by=REACHED_BY,
)
def crash_code(run, evidence):
    """The line must be the one in the source that breaks."""
    crash_and_stay(run, evidence, "crash code")


@check(
    "crash-memory",
    "S6",
    "`crash memory` names the address, and the message stays",
    reached_by=REACHED_BY,
)
def crash_memory(run, evidence):
    """The address must be the one the source uses."""
    crash_and_stay(run, evidence, "crash memory")


@check(
    "crash-stack",
    "S6",
    "`crash stack` says that the stack is full, and the message stays",
    reached_by=REACHED_BY,
)
def crash_stack(run, evidence):
    """No place is given."""
    crash_and_stay(run, evidence, "crash stack")


@check(
    "crash-over-a-used-screen",
    "S6",
    "nothing of a half-full or scrolled screen shows through",
    reached_by=REACHED_BY,
)
def crash_over_a_used_screen(run, evidence):
    """Each crash after the screen has scrolled, and one over a screen that is half full."""
    for command, message in expected_messages(run).items():
        with start_crash_test(run, evidence) as pc:
            pc.run("help")
            half_full = [prompt(1, "help", cursor=""), *HELP_WITH_CRASH, EMPTY_ROW, prompt(2)]
            pc.expect("half-full", OPENING + half_full)
            pc.run("help")
            top = pc.wait_for_prompt(3).rows[0]
            if top == OPENING[0]:
                raise Failure("The screen has not scrolled, so this check would prove nothing.")
            pc.save_look("scrolled")
            pc.run(command)
            pc.expect(f"{command.replace(' ', '-')}-after-scrolling", message)
            expect_no_restart(pc)
    with start_crash_test(run, evidence) as pc:
        pc.run("help")
        pc.wait_for_prompt(2)
        pc.run("crash code")
        pc.expect("crash-code-over-half-a-screen", expected_messages(run)["crash code"])
        expect_no_restart(pc)


@check(
    "normal-image-lacks-crash",
    "S6",
    "the normal image does not know `crash`",
    reached_by=REACHED_BY,
)
def normal_image_lacks_crash(run, evidence):
    """`crash` is an unknown command there, and `help` does not list it."""
    unknown = line(
        'There is no command called "crash". Type ', ("help", TYPED), " to see every command."
    )
    with run.start(evidence) as pc:
        pc.wait_for_prompt(1, START_LIMIT)
        rows = OPENING + [prompt(1, "crash", cursor=""), unknown, EMPTY_ROW]
        pc.run("crash")
        pc.expect("unknown", rows + [prompt(2)])
        pc.run("clear")
        pc.expect("cleared", [prompt(3)])
        pc.run("help")
        pc.expect("help", [prompt(3, "help", cursor=""), *HELP_ANSWER, EMPTY_ROW, prompt(4)])


ANOTHER_FAULT = [
    ("What   ", "The processor stopped minos: an instruction it does not know."),
    ("Where  ", "Address 0xffffffff80014c2e"),
]
"""The message of `crashed-another-fault.png`."""
A_VERY_LONG_REASON = [
    ("What   ", "minos's own code failed: the list of memory areas has a hole where none"),
    ("       ", "may be, the list of memory areas has a hole where none may be, the list"),
    ("       ", "of memory areas has a hole where none may be, the list of memory areas"),
    ("       ", "has a hole where none may be, the list of memory areas has a hole where"),
    ("       ", "none may be, the list of memory areas has a hole where none may be, the"),
    ("       ", "list of memory areas has a hole where none may be, the list of memory"),
    ("       ", "areas has a hole where none may be, the list of memory areas has a hole"),
    ("       ", "where none may be, the list of memory areas has a hole where none may be,"),
    ("       ", "the list of memory areas has a hole where none may be, the list of memory"),
    ("       ", "areas has a hole where none may be, the list of memory areas has a..."),
    ("Where  ", "kernel/src/memory/areas_reported_by_the_firmware.rs, line 1207"),
]
"""The message of `crashed-a-very-long-reason.png`: cut at 10 rows, right behind a whole word."""


@check(
    "crash-messages-drawn-on-the-mac",
    "S6",
    "another processor fault, and a reason too long for its rows",
    stage=Stage.ON_THE_MAC,
    reached_by=PROGRAMS + ("proof/checks/s1.py", "proof/shared-library-tests/"),
)
def crash_messages_drawn_on_the_mac(run, evidence):
    """The two messages no choice of `crash` brings about. The shared library draws them into a
    picture on the Mac. Which fault gets which words is for the reviewer to read."""
    draw = ["cargo", "run", "-q", "-p", "shared-library-tests", "--bin", "draw-crash"]
    messages = {"another-fault": ANOTHER_FAULT, "a-very-long-reason": A_VERY_LONG_REASON}
    for name, labelled in messages.items():
        file = run.new_folder() / "picture.ppm"
        result = run.command(draw + [name, str(file)])
        if result.returncode != 0:
            raise Failure(f"The message could not be drawn.\n{result.stdout}")
        picture = Picture.from_ppm(file.read_bytes())
        evidence.save(f"{name}.png", picture.to_png())
        rows, expected = read(picture).rows, crash_message(labelled)
        if rows != expected:
            raise Failure(f"The message {name}:\n{differences(expected, rows)}")
