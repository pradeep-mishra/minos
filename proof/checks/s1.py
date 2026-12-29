"""S1: first run, from the README to every command. The startup check has a file of its own."""

import hashlib
import os
import re
import struct

from kit import gif
from kit.checks import PROGRAMS, Failure, Stage, check, expect_equal
from kit.emulator import START_LIMIT
from kit.image import find_file
from kit.picture import Picture
from kit.screen import (
    CRASH_STRONG,
    CRASH_TEXT,
    EMPTY_ROW,
    MARK,
    QUIET,
    TYPED,
    differences,
    line,
    prompt,
    read,
)

OPENING = [
    line(("minos", TYPED)),
    line("Type ", ("help", TYPED), " and press Enter to see every command."),
    EMPTY_ROW,
]
"""The opening screen above its prompt, as in the chosen picture `opening.png`."""

HELP = [
    [
        ("clear", "Clear the screen"),
        ("echo", "Print the words typed after it"),
        ("help", "List every command"),
        ("history", "List the commands typed so far"),
    ],
    [
        ("cpu", "Show the processor's maker and model"),
        ("date", "Show the date and time"),
        ("devices", "List the devices inside this PC"),
        ("memory", "Show total, used and free memory"),
        ("uptime", "Show how long minos has been running"),
    ],
    [
        ("reboot", "Restart this PC"),
        ("shutdown", "Switch this PC off"),
    ],
]
"""What `help` lists, in its three groups."""

HELP_ANSWER = [
    row
    for group in HELP
    for row in [line((f"{name:<10}", TYPED), purpose) for name, purpose in group] + [EMPTY_ROW]
] + [line("The up and down arrows bring back earlier commands.")]
"""The whole answer to `help`, as in the chosen picture `answer-help.png`."""

POWER_BUTTON = line("If nothing happens, hold the power button until it switches off.")
LAST_WORDS = {
    "reboot": [line("Restarting this PC."), POWER_BUTTON, line("Then switch it on again.")],
    "shutdown": [line("Switching this PC off."), POWER_BUTTON],
}
"""What the two commands say before they ask the PC."""


@check("first-run", "S1", "the opening screen, the prompt and one typed echo")
def first_run(run, evidence):
    """Presses no key until the opening screen stands there whole. Then types one command."""
    with run.start(evidence) as pc:
        pc.wait_for_prompt(1, START_LIMIT)
        pc.expect("opening", OPENING + [prompt(1)])
        pc.type("echo Hello, World!")
        pc.expect("typed", OPENING + [prompt(1, "echo Hello, World!")])
        pc.press("ret")
        answered = [prompt(1, "echo Hello, World!", cursor=""), line("Hello, World!"), EMPTY_ROW]
        pc.expect("answered", OPENING + answered + [prompt(2)])


@check("every-command", "S1", "`help` lists eleven commands, and each listed name gives its answer")
def every_command(run, evidence):
    """Types each name that `help` shows, on an empty screen, and reads the whole answer. The two
    that end the session have a check of their own, `last-words`."""
    with run.start(evidence) as pc:
        pc.wait_for_prompt(1, START_LIMIT)
        pc.run("help")
        after_help = [prompt(1, "help", cursor=""), *HELP_ANSWER, EMPTY_ROW, prompt(2)]
        pc.expect("help", OPENING + after_help)
        # From here on the names come from the screen, as a person would take them.
        listed = [
            row.words.split()[0]
            for row in pc.wait_for_prompt(2).rows[len(OPENING) + 1 :]
            if row.colours.startswith(" " * 8 + TYPED)
        ]
        expect_equal("How many names the help list has", 11, len(listed))

        typed = ["help"]
        for name in listed:
            if name not in LAST_WORDS:
                answer = answer_on_empty_screen(pc, typed, name)
                pc.save_look(name)
                check_answer(name, answer, typed)


def answer_on_empty_screen(pc, typed, command):
    """Clears the screen, runs a command, and gives the rows of its answer. `typed` holds every
    line typed so far, and grows."""
    pc.run("clear")
    typed.append("clear")
    number = len(typed) + 1
    pc.expect(f"empty-before-{command}", [prompt(number)])
    pc.run(command)
    typed.append(command)
    if command == "clear":
        pc.expect("clear-again", [prompt(number + 1)])
        return []
    rows = pc.wait_for_prompt(number + 1).rows
    around = [prompt(number, command, cursor=""), EMPTY_ROW, prompt(number + 1)]
    if [rows[0], *rows[-2:]] != around:
        raise Failure(f"Around the answer to {command}:\n{differences(around, rows)}")
    return rows[1:-2]


def check_answer(name, answer, typed):
    """Compares an answer with the words and colours in `screens.md`. What changes from PC to PC or
    from moment to moment is compared by its form; the scenarios S3 and S4 check the values."""
    exact = {
        "clear": [],
        "echo": [EMPTY_ROW],
        "help": HELP_ANSWER,
        "history": [
            line((f"{number:>5}", MARK), "   " + words, column=0)
            for number, words in enumerate(typed, 1)
        ],
        "cpu": [
            line(("Maker  ", QUIET), "AMD"),
            line(("Model  ", QUIET), "QEMU Virtual CPU version 2.5+"),
        ],
    }
    if name in exact:
        if answer != exact[name]:
            raise Failure(f"The answer to {name}:\n{differences(exact[name], answer)}")
        return

    # A row is quiet as far as the group reaches, and in the text colour after it.
    device_count = len(answer) - 2
    device = r"()[0-9a-f]{2}:[01][0-9a-f]\.[0-7]   [0-9a-f]{4}   [0-9a-f]{4}    \S.*"
    forms = {
        "date": [r"()\d{4}-\d\d-\d\d \d\d:\d\d:\d\d"],
        "uptime": [r"()\d+ hours?, \d+ minutes?, \d+ seconds?"],
        "memory": [r"(Total) [ \d]{5} MB", r"(Used ) [ \d]{5} MB", r"(Free ) [ \d]{5} MB"],
        "devices": [r"(Position  Maker  Device  Kind)"]
        + [device] * device_count
        + [rf"({device_count} devices)"],
    }[name]
    seen = "\n".join(row.words for row in answer)
    found = [re.fullmatch(" " * 8 + form, row.words) for form, row in zip(forms, answer)]
    if len(answer) != len(forms) or None in found:
        raise Failure(f"The answer to {name} does not have its form:\n{seen}")
    for row, match in zip(answer, found):
        label = match.group(1)
        expect_equal(
            f"The colours of the row {row.words!r}",
            line((label, QUIET), row.words[8 + len(label) :]),
            row,
        )


@check("last-words", "S1", "what reboot and shutdown say before the PC goes")
def last_words(run, evidence):
    """The emulator is told to stand still when minos asks for a restart or to be switched off, so
    that the last words can be read without haste."""
    for command, words in LAST_WORDS.items():
        with run.start(evidence, "-action", "reboot=shutdown,shutdown=pause") as pc:
            pc.wait_for_prompt(1, START_LIMIT)
            pc.run_last(command)
            pc.expect(command, OPENING + [prompt(1, command, cursor="")] + words)


@check("disks-unchanged", "S1", "after all eleven commands both disks are byte for byte the same")
def disks_unchanged(run, evidence):
    """A whole session, with a restart in the middle and the switching off at its end."""
    stick, second = run.copy_of_image(), run.new_folder() / "second.img"
    second.write_bytes(os.urandom(1024 * 1024))
    before = [checksum(stick), checksum(second)]
    second_disk = ["-drive", f"if=none,id=second,format=raw,file={second}"]
    second_disk += ["-device", "usb-storage,drive=second"]
    with run.start(evidence, *second_disk, image=stick) as pc:
        # A disk that cannot be written would stay the same whatever minos did.
        disks = [drive["inserted"] for drive in pc.ask("query-block") if "inserted" in drive]
        writable = [disk["file"] for disk in disks if not disk["ro"]]
        expect_equal("The disks that can be written", {str(stick), str(second)}, set(writable))
        pc.wait_for_prompt(1, START_LIMIT)
        for number, command in enumerate(["help", "echo a", "cpu", "devices", "history"], 1):
            pc.run(command)
            pc.wait_for_prompt(number + 1)
        pc.run("reboot")
        pc.expect("back-after-reboot", OPENING + [prompt(1)], START_LIMIT)
        for number, command in enumerate(["memory", "date", "uptime"], 1):
            pc.run(command)
            pc.wait_for_prompt(number + 1)
        pc.save_look("before-clear")
        pc.run("clear")
        pc.expect("cleared", [prompt(5)])
        pc.run_last("shutdown")
        expect_equal("The emulator's exit code", 0, pc.wait_for_end(START_LIMIT))
    after = [checksum(stick), checksum(second)]
    evidence.note("checksums before", before)
    evidence.note("checksums after", after)
    expect_equal("The checksums of the stick and the second disk", before, after)


def checksum(path):
    """The SHA-256 of a file."""
    return hashlib.sha256(path.read_bytes()).hexdigest()


REBUILD = [
    "Build the image again, then start from it.",
    "On a USB stick, write the new image to the stick first.",
]
"""What to do about a kernel file that is not right."""

KERNEL = b"KERNEL  ELF"
"""The kernel's name in the image's first folder."""


def change_image(image, place, contents):
    """Overwrites a few bytes of an image."""
    with open(image, "r+b") as file:
        file.seek(place)
        file.write(contents)


def cannot_start_message(reason, advice):
    """The whole screen when minos cannot start."""
    return [
        line(("minos cannot start.", CRASH_STRONG)),
        EMPTY_ROW,
        line((reason, CRASH_TEXT)),
        EMPTY_ROW,
        *(line((words, CRASH_TEXT)) for words in advice),
    ]


def expect_cannot_start(run, evidence, name, image, reason):
    """Starts a broken image and reads the message. It must still stand there after typing."""
    message = cannot_start_message(reason, REBUILD)
    with run.start(evidence, image=image) as pc:
        pc.expect(name, message, START_LIMIT)
        pc.run("help")
        pc.expect(f"{name}-after-typing", message)


@check("kernel-missing", "S1", "an image without the kernel file says so")
def kernel_missing(run, evidence):
    """Takes the kernel off a copy of the image, by marking its name as deleted."""
    image = run.copy_of_image()
    change_image(image, find_file(image, KERNEL).entry_offset, b"\xe5")
    reason = "The kernel file is missing from the minos image."
    expect_cannot_start(run, evidence, "missing", image, reason)


@check("kernel-cut-short", "S1", "a kernel file cut to nothing, a few bytes, half, or by 100 bytes")
def kernel_cut_short(run, evidence):
    """Cuts the kernel of four copies, by writing a smaller length into its folder entry."""
    cuts = {
        "empty": lambda length: 0,
        "a-few-bytes": lambda length: 5,
        "half": lambda length: length // 2,
        "100-bytes-short": lambda length: length - 100,
    }
    for name, cut in cuts.items():
        image = run.copy_of_image()
        kernel = find_file(image, KERNEL)
        new_length = cut(kernel.length)
        change_image(image, kernel.entry_offset + 28, struct.pack("<I", new_length))
        evidence.note(name, f"{new_length} of {kernel.length} bytes")
        reason = "The kernel file in the minos image is cut short."
        expect_cannot_start(run, evidence, name, image, reason)


@check("kernel-damaged", "S1", "a kernel file whose first bytes are wrong is called damaged")
def kernel_damaged(run, evidence):
    """Changes the first bytes of the kernel on a copy of the image."""
    image = run.copy_of_image()
    change_image(image, find_file(image, KERNEL).first_sector * 512, b"spoilt!!")
    reason = "The kernel file in the minos image is damaged."
    expect_cannot_start(run, evidence, "damaged", image, reason)


@check("no-display", "S1", "without a screen, the firmware's own text says what is wrong")
def no_display(run, evidence):
    """The firmware sends its text to the serial port when there is no display. The emulator prints
    what comes out of that port."""
    expected = [
        "minos cannot start.",
        "",
        "minos found no screen it can draw on.",
        "",
        "Start minos on another PC.",
    ]
    with run.start(evidence, "-vga", "none", "-serial", "stdio") as pc:
        printed = pc.wait_for_printed(expected[-1], START_LIMIT)
    evidence.save("serial-port.txt", printed.encode())
    clear_screen = "\x1b[2J"
    after_clearing = printed.rpartition(clear_screen)[2]
    words = re.sub(r"\x1b\[[0-9;?]*[A-Za-z]", "", after_clearing)
    seen = [row.rstrip() for row in words.strip().splitlines()]
    expect_equal("The firmware's text after the screen was cleared", expected, seen)


PROCESSORS = {"the README's": [], "an Intel": ["-cpu", "Haswell"], "every feature": ["-cpu", "max"]}
"""Processors whose memory tables and timers minos meets in different forms."""


def start_on_each_processor(run, evidence, memory):
    """Starts minos with this much memory on each processor, and asks for one answer."""
    for name, words in PROCESSORS.items():
        evidence.note("processor", name)
        with run.start(evidence, "-m", memory, *words) as pc:
            pc.wait_for_prompt(1, START_LIMIT)
            pc.expect("opening", OPENING + [prompt(1)])
            pc.run("echo here")
            answered = [prompt(1, "echo here", cursor=""), line("here"), EMPTY_ROW, prompt(2)]
            pc.expect("answered", OPENING + answered)


@check("starts-with-256-mb", "S1", "minos starts with 256 MB on three processors")
def starts_with_256_mb(run, evidence):
    """The smallest PC minos promises to run on."""
    start_on_each_processor(run, evidence, "256M")


@check("starts-with-6-gb", "S1", "minos starts with 6 GB on three processors")
def starts_with_6_gb(run, evidence):
    """Enough memory that some of it lies above the first 4 GB."""
    start_on_each_processor(run, evidence, "6G")


SCREENS = {
    "8x16": (640, 480),
    "12x24": (1280, 800),
    "16x32": (1920, 1080),
    "32x64": (3200, 1900),
}
"""A screen for each letter size."""


@check("all-letters", "S1", "all 95 characters at each of the four letter sizes")
def all_letters(run, evidence):
    """Types every character and has `echo` print it. The pictures are for a reviewer to look at."""
    characters = "".join(map(chr, range(ord("!"), ord("~") + 1))) + " ."
    typed = "echo " + characters
    for name, (width, height) in SCREENS.items():
        size = []
        for setting in (f"xres={width}", f"yres={height}", "vgamem_mb=64"):
            size += ["-global", f"VGA.{setting}"]
        with run.start(evidence, *size) as pc:
            columns = pc.wait_for_prompt(1, START_LIMIT).text_columns
            pc.run(typed)
            rows = [
                prompt(1, typed[:columns], cursor=""),
                line((typed[columns:], TYPED)),
                line(characters[:columns]),
                line(characters[columns:]),
                EMPTY_ROW,
                prompt(2),
            ]
            pc.expect(name, OPENING + rows)
            picture = pc.picture()
            expect_equal("The screen's size", (width, height), (picture.width, picture.height))


@check(
    "messages-drawn-on-the-mac",
    "S1",
    "the two messages the emulator cannot bring about",
    stage=Stage.ON_THE_MAC,
    reached_by=PROGRAMS + ("proof/shared-library-tests/",),
)
def messages_drawn_on_the_mac(run, evidence):
    """The shared library draws them into a picture on the Mac. That they appear at the right moment
    is for the reviewer to read in the bootloader's code."""
    messages = {
        "too-little-memory": (
            "This PC does not have enough memory for minos.",
            ["Start minos on a PC with more memory."],
        ),
        "firmware-refuses": (
            "This PC's firmware did not let minos start.",
            ["Switch this PC off and on again."],
        ),
    }
    draw = ["cargo", "run", "-q", "-p", "shared-library-tests", "--bin", "draw-message"]
    for name, (reason, advice) in messages.items():
        file = run.new_folder() / "picture.ppm"
        result = run.command(draw + [name, str(file)])
        if result.returncode != 0:
            raise Failure(f"The message could not be drawn.\n{result.stdout}")
        picture = Picture.from_ppm(file.read_bytes())
        evidence.save(f"{name}.png", picture.to_png())
        rows, expected = read(picture).rows, cannot_start_message(reason, advice)
        if rows != expected:
            raise Failure(f"The message {name}:\n{differences(expected, rows)}")


FONT_LICENCES = ("shared/src/letters/spleen-LICENSE", "proof/font/spleen-LICENSE")
"""The font's licence, beside each copy of its letters."""
FONT_LICENCE_SUM = "f33fe8679d5b2abecc4f1313ce6c6bfa58262964de5f7bca146596a7318047af"
"""The SHA-256 sum of that licence, whole and unchanged."""


@check(
    "readme",
    "S1",
    "the README's tools, stick guide, command list and font, and the font's licence files",
    stage=Stage.ON_THE_MAC,
    reached_by=("README.md", *FONT_LICENCES),
)
def readme(run, evidence):
    """Looks for what S1 asks the README to say. Whether it reads well is for the reviewer."""
    text = (run.project / "README.md").read_text()

    def section(heading):
        """The text under a heading."""
        return text.partition(f"\n## {heading}\n")[2].partition("\n## ")[0]

    tools, _, only_for_checks = section("Install the tools").partition("Only the checks")
    phrases_in_order = {
        "the tools to build and start minos": (
            tools,
            [
                "rustup.rs",
                "rustup target add x86_64-unknown-uefi x86_64-unknown-none",
                "brew install qemu",
            ],
        ),
        "the tools only the checks need": (
            only_for_checks,
            ["Python 3", "Git", "Clippy", "rustfmt"],
        ),
        "the stick guide": (
            section("Put it on a USB stick"),
            [
                "This erases everything on the stick",
                "diskutil list external",
                "image/minos.img",
                "BitLocker recovery key",
                "Turn **Secure Boot** off",
                "turn Secure Boot back on",
            ],
        ),
    }
    for name, (words, phrases) in phrases_in_order.items():
        words, place = " ".join(words.split()), 0
        for phrase in phrases:
            place = words.find(phrase, place)
            if place < 0:
                raise Failure(f'In {name}, the README lacks "{phrase}", or has it too early.')

    table = re.findall(r"^\| `(\w+)` \| (.+) \|$", section("Commands"), re.MULTILINE)
    expect_equal("The README's commands", [entry for group in HELP for entry in group], table)
    font = " ".join(section("The font").split())
    for phrase in ["Spleen", "Frederic Cambus", "https://github.com/fcambus/spleen"]:
        if phrase not in font:
            raise Failure(f'About the font, the README lacks "{phrase}".')
    for name in FONT_LICENCES:
        file = run.project / name
        if not file.is_file():
            raise Failure(f"The font's licence is missing: {name}")
        found = hashlib.sha256(file.read_bytes()).hexdigest()
        expect_equal(f"The sum of the font's licence, {name}", FONT_LICENCE_SUM, found)


LARGEST_MOVING_PICTURE = 2_000_000
"""Bytes the README's moving picture may have, so that it is there as soon as the page is."""


@check(
    "readme-picture",
    "S1",
    "the README opens with a moving picture that plays by itself",
    stage=Stage.ON_THE_MAC,
    reached_by=("README.md", "pictures/", "proof/kit/gif.py"),
)
def readme_picture(run, evidence):
    """Looks for the picture above the first heading, and through its file. What it shows is for the
    reviewer to look at; `proof/record.py` makes it."""
    top = (run.project / "README.md").read_text().partition("\n## ")[0]
    link = re.search(r"<img\b[^>]*>", top)
    if link is None:
        raise Failure("There is no picture above the README's first heading.")
    settings = dict(re.findall(r'(\w+)="([^"]*)"', link[0]))
    if not settings.get("alt"):
        raise Failure("The README's picture has no words for those who cannot see it.")
    source = settings.get("src", "")
    if ":" in source or source.startswith("/"):
        raise Failure(f"The README's picture is not linked by a relative path: {source}")
    file = run.project / source
    if not file.is_file():
        raise Failure(f"The README's picture is not in the project: {source}")
    contents = file.read_bytes()
    found = gif.look_through(contents)
    evidence.note("size in bytes", len(contents))
    evidence.note("pictures", len(found.seconds))
    evidence.note("seconds", round(sum(found.seconds), 2))
    if len(found.seconds) < 2 or not all(found.seconds):
        raise Failure("The README's picture does not move.")
    if not found.plays_again:
        raise Failure("The README's picture does not begin again after its end.")
    if len(contents) > LARGEST_MOVING_PICTURE:
        raise Failure(f"The README's picture has {len(contents)} bytes, which is too many.")


LICENCE_SUM = "fe2a9817987f862eaced948f0468c7f51d2fedfc48c5c505b246a49a3870e9a5"
"""The SHA-256 sum of the MIT licence's standard words, all after the line that names the owner,
with single spaces between words."""


@check(
    "licence",
    "S1",
    "minos's own licence is there whole, and the README links to it",
    stage=Stage.ON_THE_MAC,
    reached_by=("README.md", "LICENSE"),
)
def licence(run, evidence):
    """The MIT licence is one title, one line that names the owner, and the standard words."""
    file = run.project / "LICENSE"
    if not file.is_file():
        raise Failure("The project has no file LICENSE.")
    title, owner, words = file.read_text().split("\n\n", 2)
    expect_equal("The licence's title", "MIT License", title)
    if not re.fullmatch(r"Copyright \(c\) \d{4} \S.*", owner):
        raise Failure(f"The licence does not name its year and owner: {owner}")
    found = hashlib.sha256(" ".join(words.split()).encode()).hexdigest()
    expect_equal("The sum of the licence's words", LICENCE_SUM, found)
    if "](LICENSE)" not in (run.project / "README.md").read_text():
        raise Failure("The README does not link to LICENSE.")
