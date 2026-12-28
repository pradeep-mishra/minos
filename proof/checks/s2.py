"""S2: typing at the prompt. Every step is compared with the whole screen, not with one line. How
soon a key shows has a file of its own, `key_timing.py`."""

import time

from checks.s1 import OPENING, SCREENS
from kit.checks import PROGRAMS, check
from kit.emulator import KEY_PAUSE, START_LIMIT, key_for
from kit.screen import (
    EMPTY_ROW,
    FULL_CURSOR,
    HOLLOW_CURSOR,
    MARK,
    TEXT,
    TYPED,
    line,
    prompt,
)

REACHED_BY = PROGRAMS + ("README.md", "proof/checks/s1.py")
"""Files whose change can turn a check of this file. S1's says what the opening screen shows."""

LONGEST_LINE = 200
"""Characters a line may have. Keys typed after that are ignored."""
LINES_KEPT = 100
"""Commands the history keeps."""

CHARACTERS = "".join(map(chr, range(ord(" "), ord("~") + 1)))
"""The 95 characters of a US keyboard."""

LONG_LINE = (
    "echo The quick brown fox jumps over the lazy dog, then the whole pack of 12 wizards boxes"
    " back: {[(<~!@#$%^&*_+-=|;:'?/.,>)]} and it still has to wrap where the line ends, not where"
    " a word ends, up to"
)
"""A line of exactly 200 characters, the one in the chosen pictures."""
assert len(LONG_LINE) == LONGEST_LINE


def s2_check(name, covers):
    """Marks a function as a check of S2."""
    return check(name, "S2", covers, reached_by=REACHED_BY)


def wrapped(words, columns, colour):
    """The expected rows of text that wraps at the last cell, wherever that falls in a word. No text
    at all still takes a row."""
    pieces = [words[start : start + columns] for start in range(0, len(words), columns)]
    return [line((piece, colour)) for piece in pieces or [""]]


def typed_rows(number, typed, columns, cursor):
    """The expected rows of a prompt and the line typed at it. No cursor: the line has been run."""
    pieces = [typed[start : start + columns] for start in range(0, len(typed), columns)] or [""]
    if cursor and len(pieces[-1]) == columns:
        pieces.append("")  # The line fills its row, so the cursor stands on the next.
    pieces[-1] += cursor
    first, *others = pieces
    return [prompt(number, first, cursor=""), *(line((piece, TYPED)) for piece in others)]


class Session:
    """A person at the prompt who knows what the whole screen must show after each step.

    It keeps every row since the screen was last empty. The screen shows the last of them, and what
    has once moved off its top never comes back.
    """

    def __init__(self, pc):
        """Waits for the opening screen, from which it learns only how much fits on the screen."""
        screen = pc.wait_for_prompt(1, START_LIMIT)
        self.pc = pc
        self.columns, self.row_count = screen.text_columns, screen.row_count
        self.above = list(OPENING)
        self.first_row_shown = 0
        self.number = 1
        self.typed = ""

    def rows(self):
        """What the screen must show now."""
        cursor = HOLLOW_CURSOR if len(self.typed) == LONGEST_LINE else FULL_CURSOR
        rows = self.above + typed_rows(self.number, self.typed, self.columns, cursor)
        self.first_row_shown = max(self.first_row_shown, len(rows) - self.row_count)
        return rows[self.first_row_shown :]

    def look(self):
        """Waits until the whole screen is as it must be. For the many small steps, of which no
        picture is kept."""
        rows, seen = self.rows(), []

        def is_there(screen):
            """Compares, and remembers what was seen."""
            seen[:] = [screen.rows]
            return screen.rows == rows

        try:
            self.pc.wait_for(f"{self.typed!r} at prompt {self.number}", is_there)
        except Exception:
            self.keep("not-as-expected")  # Fails too, and says which rows differ.
            raise

    def keep(self, name):
        """Waits until the whole screen is as it must be, and keeps its picture."""
        self.pc.expect(name, self.rows())

    def line_becomes(self, typed):
        """Notes what the line must be now."""
        self.typed = typed
        self.rows()  # A line that grows may move the screen up.

    def type(self, words):
        """Types at the end of the line. What goes beyond its limit must be ignored."""
        self.pc.type(words)
        self.line_becomes((self.typed + words)[:LONGEST_LINE])

    def backspace(self, times=1):
        """Takes characters away."""
        for _ in range(times):
            self.pc.press("backspace")
        self.line_becomes(self.typed[: max(0, len(self.typed) - times)])

    def arrow(self, key, brings):
        """Presses the up or the down arrow, which must bring this line."""
        self.pc.press(key)
        self.line_becomes(brings)
        self.look()

    def expect_nothing_changed(self):
        """A key that must change nothing gives nothing to wait for. So one more character is typed:
        once it shows, minos has dealt with the key before it."""
        self.type("x")
        self.look()
        self.backspace()
        self.look()

    def enter(self, *answer):
        """Presses Enter, which must give these rows as the answer."""
        self.pc.press("ret")
        self.line_was_run(*answer)

    def line_was_run(self, *answer):
        """Notes that Enter was pressed, with these rows as the answer. A line without words gives
        none, and its number is used again."""
        self.above += typed_rows(self.number, self.typed, self.columns, cursor="")
        if self.typed.strip():
            self.above += [*answer, EMPTY_ROW]
            self.number += 1
        self.line_becomes("")

    def run(self, words, *answer):
        """Types a line and runs it."""
        self.type(words)
        self.enter(*answer)

    def echo(self, words):
        """Has `echo` print some words."""
        self.run(f"echo {words}", *wrapped(words, self.columns, TEXT))

    def clear(self):
        """Clears the screen, after which only a prompt is left, at the top."""
        self.run("clear")
        self.start_again_at_the_top()

    def run_unseen(self, *commands):
        """Runs commands whose answers another check compares, then clears the screen."""
        for command in commands:
            self.pc.run(command)
            self.number += 1
            self.pc.wait_for_prompt(self.number)
        self.clear()

    def start_again_at_the_top(self):
        """Forgets all rows: the screen has been cleared."""
        self.above = []
        self.first_row_shown = 0
        self.rows()


def unknown(name):
    """The expected answer to an unknown word that is short and in lower case."""
    return line(
        f'There is no command called "{name}". Type ', ("help", TYPED), " to see every command."
    )


def history_rows(lines, first_number, columns):
    """The expected answer to `history`: each line with its number in the margin."""
    rows = []
    for number, typed in enumerate(lines, first_number):
        first, *others = wrapped(typed, columns, TEXT)
        numbered = line((f"{number:>5}", MARK), "   " + typed[:columns], column=0)
        rows += [numbered, *others]
    return rows


@s2_check("every-character", "each of the 95 characters, typed once, shows at the cursor")
def every_character(run, evidence):
    """Types them one by one on one line, and looks at the whole screen after each."""
    with run.start(evidence) as pc:
        session = Session(pc)
        for character in CHARACTERS:
            session.type(character)
            session.look()
        session.keep("all-95")


@s2_check("capitals", "capitals by either Shift and by Caps Lock, which leaves the rest alone")
def capitals(run, evidence):
    """Presses the same keys with the left Shift, the right one, Caps Lock, and both together."""
    plain = "`1234567890-=qwertyuiop[]\\asdfghjkl;'zxcvbnm,./ "
    shifted = '~!@#$%^&*()_+QWERTYUIOP{}|ASDFGHJKL:"ZXCVBNM<>? '
    caps_lock = plain.upper()
    both = "".join(one if one.isalpha() else other for one, other in zip(plain, shifted))

    def type_all(session, shift, expected):
        """Presses every key that types something, with a Shift held or none."""
        if shift:
            session.pc.send_key(shift, True)
        for character in plain:
            session.pc.press(key_for(character)[0])
        if shift:
            session.pc.send_key(shift, False)
        session.line_becomes(expected)

    with run.start(evidence) as pc:
        session = Session(pc)
        for name, shift, expected in [
            ("none", None, plain),
            ("left-shift", "shift", shifted),
            ("right-shift", "shift_r", shifted),
        ]:
            type_all(session, shift, expected)
            session.keep(name)
            session.backspace(len(plain))
        pc.press("caps_lock")
        for name, shift, expected in [
            ("caps-lock", None, caps_lock),
            ("caps-lock-and-left-shift", "shift", both),
            ("caps-lock-and-right-shift", "shift_r", both),
        ]:
            type_all(session, shift, expected)
            session.keep(name)
            session.backspace(len(plain))
        pc.press("caps_lock")
        type_all(session, None, plain)
        session.keep("caps-lock-off-again")


def hold(pc, key, times):
    """Holds a key down. The emulated keyboard does not repeat by itself, so its code is sent again
    and again, 30 times a second, as the emulator's window on the Mac does."""
    pc.evidence.note("held", f"{key}, {times} times")
    for _ in range(times):
        pc.send_key(key, True)
        time.sleep(1 / 30 - KEY_PAUSE)
    pc.send_key(key, False)


@s2_check("held-keys", "a held key repeats until released; Backspace stops at the prompt")
def held_keys(run, evidence):
    """Holds a letter, then Backspace for longer than there is anything to take away."""
    with run.start(evidence) as pc:
        session = Session(pc)
        hold(pc, "m", 90)
        session.line_becomes("m" * 90)
        session.keep("held-letter")
        session.type("n")  # Any repeat after the release would stand before it.
        session.keep("released")
        hold(pc, "backspace", 50)
        session.line_becomes("m" * 41)
        session.keep("held-backspace")
        hold(pc, "backspace", 60)
        session.line_becomes("")
        session.keep("stopped-at-the-prompt")
        session.echo("still here")
        session.keep("typing-goes-on")


@s2_check("held-arrows", "a held arrow walks on, one line for each repeat")
def held_arrows(run, evidence):
    """Holds each arrow for a few lines, then for longer than there are lines."""
    lines = ["echo one", "echo two", "echo three", "echo four", "echo five"]
    with run.start(evidence) as pc:
        session = Session(pc)
        for typed in lines:
            session.echo(typed[len("echo ") :])
        for key, times, brings in [
            ("up", 3, lines[-3]),
            ("up", 30, lines[0]),
            ("down", 2, lines[2]),
            ("down", 30, ""),
        ]:
            hold(pc, key, times)
            session.line_becomes(brings)
            session.keep(f"{key}-{times}-times")
            session.expect_nothing_changed()  # No repeat comes after the release.


@s2_check("held-enter", "held Enter runs a line once, then gives one empty prompt a repeat")
def held_enter(run, evidence):
    """The empty prompts keep their number, and none of them is in the history."""
    with run.start(evidence) as pc:
        session = Session(pc)
        session.type("echo one")
        hold(pc, "ret", 10)
        session.line_was_run(line("one"))
        for _ in range(9):
            session.line_was_run()
        session.keep("ten-times")
        session.run("history", *history_rows(["echo one", "history"], 1, session.columns))
        session.keep("run-once")


@s2_check("echo", "echo prints its words, keeps the spaces between them, and wraps")
def echo(run, evidence):
    """The first part is the chosen picture `answer-echo.png`."""
    with run.start(evidence) as pc:
        session = Session(pc)
        session.run_unseen("cpu", "cpu", "cpu")
        session.echo("Hello, World!")
        session.run("echo", EMPTY_ROW)
        session.echo(LONG_LINE[len("echo ") :])
        session.keep("answer-echo")
        session.echo("a   b")
        session.keep("spaces-kept")


@s2_check("history-list", "history lists every line since startup, numbered as its prompt was")
def history_list(run, evidence):
    """The chosen picture `answer-history.png`, with an unknown command and repeats in the list."""
    lines = ["date", "hello", LONG_LINE, "echo Hello, World!", "memory", "date", "date"]
    with run.start(evidence) as pc:
        session = Session(pc)
        session.run_unseen(*lines)
        lines += ["clear", "history"]
        session.run("history", *history_rows(lines, 1, session.columns))
        session.keep("answer-history")


@s2_check("history-of-100", "only the latest 100 lines remain, and the numbers carry on")
def history_of_100(run, evidence):
    """Types 111 lines, one of them long, as in the chosen picture `answer-history-100-lines.png`.
    Then walks back with the up arrow to the oldest that is left."""
    letters = "abcdefghijklmnopqrstuvwxyz"
    with run.start(evidence) as pc:
        session = Session(pc)
        lines = []
        while len(lines) < 110:
            if len(lines) == 104:
                session.echo(LONG_LINE[len("echo ") :])
                lines.append(LONG_LINE)
            else:
                word = letters[len(lines) % len(letters)]
                session.run(word, unknown(word))
                lines.append(word)
            session.look()
        lines.append("history")
        first_number = len(lines) - LINES_KEPT + 1
        kept = lines[-LINES_KEPT:]
        session.run("history", *history_rows(kept, first_number, session.columns))
        session.keep("answer-history-100-lines")
        for typed in reversed(kept):
            session.arrow("up", typed)
        session.keep("the-oldest-left")
        session.arrow("up", kept[0])
        session.expect_nothing_changed()


@s2_check("arrows", "up and down walk through the earlier lines; one can be changed and run")
def arrows(run, evidence):
    """Walks to both ends and past them, from an empty and from a half-typed line."""
    with run.start(evidence) as pc:
        session = Session(pc)
        session.type("ab")
        for key in ("up", "down"):  # There is nothing to bring back yet.
            pc.press(key)
            session.expect_nothing_changed()
        session.backspace(2)

        session.echo("one")
        session.run("hello", unknown("hello"))
        session.echo("two")
        for brings in ("echo two", "hello", "echo one"):
            session.arrow("up", brings)
        session.keep("the-oldest")
        pc.press("up")
        session.expect_nothing_changed()
        for brings in ("hello", "echo two", ""):
            session.arrow("down", brings)
        session.keep("past-the-newest")
        pc.press("down")
        session.expect_nothing_changed()

        session.type("dat")
        pc.press("down")
        session.expect_nothing_changed()
        session.keep("half-typed")
        session.arrow("up", "echo two")
        session.arrow("down", "")

        for brings in ("echo two", "hello", "echo one"):
            session.arrow("up", brings)
        session.backspace(3)
        session.type("three")
        session.keep("changed")
        session.enter(line("three"))
        session.keep("changed-and-run")
        # Both the changed line and the one it was made from are in the history now.
        for brings in ("echo three", "echo two", "hello", "echo one"):
            session.arrow("up", brings)
        session.keep("the-original-is-unchanged")
        for brings in ("hello", "echo two"):
            session.arrow("down", brings)
        session.enter(line("two"))
        session.keep("run-as-it-was")


@s2_check("scrolling", "clear leaves a prompt at the top; past the bottom the screen moves up")
def scrolling(run, evidence):
    """Clears a used screen, then fills it far past its last row."""
    with run.start(evidence) as pc:
        session = Session(pc)
        # The seventh prompt at the top is the chosen picture `prompt-after-clear.png`.
        session.run_unseen("help", "devices", "hello", "help", "help")
        session.keep("prompt-after-clear")
        for number in range(1, 21):
            session.echo(f"line {number}")
            session.look()
        session.keep("scrolled")
        session.clear()
        session.keep("cleared-again")
        session.echo("top")
        session.keep("typing-goes-on")


def size_words(width, height):
    """Words for the emulator that give the PC a screen of this size."""
    settings = (f"xres={width}", f"yres={height}", "vgamem_mb=64")
    return [word for setting in settings for word in ("-global", f"VGA.{setting}")]


def line_over_rows(run, evidence, letter_size):
    """Types a line over several rows: first at the top of the screen, then on its last row."""
    with run.start(evidence, *size_words(*SCREENS[letter_size])) as pc:
        session = Session(pc)
        session.run_unseen(*["cpu"] * 5)
        columns = session.columns
        for place in ("at-the-top", "on-the-last-row"):
            full_row, rest = LONG_LINE[:columns], LONG_LINE[columns:]
            session.type(full_row[:-1])
            session.keep(f"{place}-one-cell-left")
            session.type(full_row[-1])
            session.keep(f"{place}-fills-its-row")
            session.type(rest[0])
            session.keep(f"{place}-one-on-the-next")
            session.backspace()
            session.look()
            session.backspace()
            session.look()
            session.type(full_row[-1])
            session.look()
            session.enter(*wrapped(full_row[len("echo ") :], columns, TEXT))
            session.keep(f"{place}-answered")

            session.type(LONG_LINE[:-1])
            session.keep(f"{place}-one-short-of-200")
            session.type(LONG_LINE[-1] + "yz")
            session.keep(f"{place}-full-at-200")
            session.backspace()
            session.keep(f"{place}-room-again")
            session.type("o")
            session.look()
            session.enter(*wrapped(LONG_LINE[len("echo ") :], columns, TEXT))
            session.keep(f"{place}-200-answered")

            # From several rows to a short line and back: nothing may be left behind.
            session.run("hello", unknown("hello"))
            session.look()
            session.arrow("up", "hello")
            session.arrow("up", LONG_LINE)
            session.arrow("down", "hello")
            session.keep(f"{place}-short-after-long")
            session.arrow("down", "")
            while len(session.above) < session.row_count:
                session.echo("more")
            session.look()


@s2_check("line-over-rows-8x16", "a line over several rows, up to 200 characters, at 640x480")
def line_over_rows_8x16(run, evidence):
    """The smallest screen, where a row is only 71 cells wide."""
    line_over_rows(run, evidence, "8x16")


@s2_check("line-over-rows-12x24", "the same at 1280x800")
def line_over_rows_12x24(run, evidence):
    """The emulator's usual screen."""
    line_over_rows(run, evidence, "12x24")


@s2_check("line-over-rows-16x32", "the same at 1920x1080")
def line_over_rows_16x32(run, evidence):
    """A common laptop screen."""
    line_over_rows(run, evidence, "16x32")


@s2_check("line-over-rows-32x64", "the same at 3200x1900")
def line_over_rows_32x64(run, evidence):
    """A large screen, where drawing takes longest."""
    line_over_rows(run, evidence, "32x64")


TAKE_NO_WORDS = (
    "help",
    "clear",
    "history",
    "cpu",
    "memory",
    "date",
    "uptime",
    "devices",
    "reboot",
    "shutdown",
)
"""The ten commands that take no extra words."""


def takes_no_words(name):
    """The expected answer to one of them with a word after it."""
    return line((name, TYPED), " takes no extra words. Type ", (name, TYPED), " on its own.")


@s2_check("mistakes", "unknown commands and extra words are named, and nothing runs")
def mistakes(run, evidence):
    """The first part is the chosen picture `answer-mistakes.png`. Then each of the ten commands
    that take no words is given one."""
    small, large = "m" * LONGEST_LINE, "M" * LONGEST_LINE
    with run.start(evidence) as pc:
        session = Session(pc)
        session.clear()
        session.run("hello", unknown("hello"))
        session.run(
            "HELP",
            line(
                'There is no command called "HELP". Commands are lower case. Type ',
                ("help", TYPED),
                " to see",
            ),
            line("every command."),
        )
        session.run("date x", takes_no_words("date"))
        session.run(
            small,
            line("There is no command called"),
            line('"' + small[:79]),
            line(small[:80]),
            line(small[:41] + '". Type ', ("help", TYPED), " to see every command."),
        )
        session.keep("answer-mistakes")
        session.clear()
        session.run(
            large,
            line("There is no command called"),
            line('"' + large[:79]),
            line(large[:80]),
            line(large[:41] + '". Commands are lower case. Type ', ("help", TYPED)),
            line("to see every command."),
        )
        session.keep("200-capitals")
        session.clear()
        for name in TAKE_NO_WORDS:
            session.run(f"{name} x", takes_no_words(name))
            session.keep(f"{name}-x")
        # A PC that was restarting or switching off would answer no more.
        session.echo("still here")
        session.keep("still-here")


@s2_check("spaces-and-empty-lines", "spaces around a command and empty lines change nothing")
def spaces_and_empty_lines(run, evidence):
    """An empty line, or one of only spaces, keeps its number and adds nothing to the history."""
    with run.start(evidence) as pc:
        session = Session(pc)
        session.enter()
        session.keep("empty")
        session.run("   ")
        session.keep("only-spaces")
        session.run(" " * session.columns)
        session.keep("a-whole-row-of-spaces")
        session.echo("one")
        session.enter()
        session.run("history", *history_rows(["echo one", "history"], 1, session.columns))
        session.keep("not-in-the-history")
        session.arrow("up", "history")
        session.arrow("up", "echo one")
        session.arrow("down", "history")
        session.arrow("down", "")
        session.run("   echo two  ", line("two"))
        session.run("  date   x ", takes_no_words("date"))
        session.run("  hello ", unknown("hello"))
        session.keep("spaces-around")
        session.type("  clear  ")
        session.enter()
        session.start_again_at_the_top()
        session.keep("spaces-around-clear")


NUMBER_PAD = [f"kp_{digit}" for digit in range(10)]
NUMBER_PAD += ["kp_add", "kp_subtract", "kp_multiply", "kp_divide", "kp_decimal", "kp_enter"]
"""Every key of the number pad."""

KEYS_WITHOUT_MEANING = [
    [key]
    for key in ["left", "right", "delete", "tab", "esc", "home", "end", "pgup", "pgdn", "insert"]
    + [f"f{number}" for number in range(1, 13)]
    + ["print", "scroll_lock", "pause", "menu", "meta_l", "meta_r"]
    + ["shift", "shift_r", "ctrl", "ctrl_r", "alt", "alt_r"]
    + NUMBER_PAD
    + ["num_lock"]  # Now the number pad again, with Num Lock the other way round.
    + NUMBER_PAD
    + ["num_lock"]
]
KEYS_WITHOUT_MEANING += [["ctrl", key] for key in "abcdefghijklmnopqrstuvwxyz1"]
KEYS_WITHOUT_MEANING += [
    [held, key]
    for held in ("ctrl", "ctrl_r", "alt", "alt_r")
    for key in ("c", "spc", "up", "down", "backspace", "ret", "tab")
]
"""Keys, and keys held together, that must change nothing."""


@s2_check("other-keys", "every other key and all Ctrl combinations change nothing")
def other_keys(run, evidence):
    """Presses each on a line that has something to lose, with an earlier command to bring back.
    After each, one character is typed: once it shows alone, the key before it did nothing."""
    with run.start(evidence) as pc:
        session = Session(pc)
        session.echo("one")
        session.type("ab")
        session.look()
        for keys in KEYS_WITHOUT_MEANING:
            pc.press(*keys)
            session.type("c")
            session.look()
        session.keep("nothing-changed")
        session.arrow("up", "echo one")
        session.enter(line("one"))
        session.keep("typing-goes-on")
