"""S4: time and date, and uptime, compared with the Mac's own clock.

These checks run one after the other, since a Mac that is too busy makes them fail: what minos shows
is compared with the moment the picture of it was taken, and the time that typing and answering took
in between counts against it. Hours and days are tested in the shared library, without waiting."""

import re
import time
from datetime import datetime, timedelta

from kit.checks import Failure, Stage, check
from kit.emulator import ANSWER_LIMIT, START_LIMIT
from kit.screen import EMPTY_ROW, Unreadable, prompt, read

ALLOWED = 2
"""Seconds minos may differ from the Mac's clock."""
MINUTE = 60

BEFORE_MIDNIGHT = 15
"""Seconds from the start of the emulator to midnight on the chosen clocks. minos must be up by then,
so that both `date` and `uptime` cross it."""
MIDNIGHTS = {
    "an ordinary day": (datetime(2026, 6, 16), "2026-06-15", "2026-06-16"),
    "the end of a month": (datetime(2026, 5, 1), "2026-04-30", "2026-05-01"),
    "28 February, leap year": (datetime(2028, 2, 29), "2028-02-28", "2028-02-29"),
    "28 February, normal year": (datetime(2027, 3, 1), "2027-02-28", "2027-03-01"),
    "the end of a year": (datetime(2027, 1, 1), "2026-12-31", "2027-01-01"),
}
"""The midnights to cross, with the day before and the day after as `date` must show them."""


def ask(pc, evidence, command, number):
    """Runs a command at the prompt with this number. Gives its one row of answer, and the moment
    the picture that shows it was taken, by the clock that never jumps."""
    pc.run(command)
    sent = time.monotonic()
    around = [prompt(number, command, cursor=""), EMPTY_ROW, prompt(number + 1)]
    while True:
        picture = pc.picture()
        taken = time.monotonic()
        try:
            rows = read(picture).rows[-4:]
        except Unreadable:
            rows = []  # minos was still drawing.
        if len(rows) == 4 and [rows[0], *rows[2:]] == around:
            clock_chip = emulated_clock(pc) if command == "date" else None
            break
        if taken > sent + ANSWER_LIMIT:
            pc.save_look(f"no-answer-to-{command}")
            raise Failure(f"No answer to {command} in {ANSWER_LIMIT} seconds.")
    answer = rows[1].words.strip()
    evidence.save(f"{number:02}-{command}.png", picture.to_png())
    evidence.note(f"{command}, seconds from Enter to the picture", round(taken - sent, 3))
    evidence.note(command, answer)
    if clock_chip is not None:
        evidence.note("the emulator's own clock right after, for comparison only", clock_chip)
    return answer, taken


def emulated_clock(pc):
    """What the emulated clock chip holds now, as the emulator itself says. It is only written to the
    log and decides nothing: beside a `date` that is too far off, it tells whether minos read the
    clock wrongly or the clock itself was behind."""
    parts = pc.ask("qom-get", path="/machine", property="rtc-time")
    # The emulator counts years from 1900 and months from 0, as programs in C do.
    year, month = parts["tm_year"] + 1900, parts["tm_mon"] + 1
    day, hour, minute, second = (parts[f"tm_{name}"] for name in ("mday", "hour", "min", "sec"))
    return f"{year}-{month:02}-{day:02} {hour:02}:{minute:02}:{second:02}"


def date_in(answer):
    """The moment an answer to `date` stands for."""
    if not re.fullmatch(r"\d{4}-\d\d-\d\d \d\d:\d\d:\d\d", answer):
        raise Failure(f"The answer to date reads: {answer}")
    return datetime.strptime(answer, "%Y-%m-%d %H:%M:%S")


def uptime_in(answer):
    """The seconds an answer to `uptime` stands for."""
    found = re.fullmatch(r"(\d+) hours?, (\d+) minutes?, (\d+) seconds?", answer)
    if not found:
        raise Failure(f"The answer to uptime reads: {answer}")
    hours, minutes, seconds = map(int, found.groups())
    return (hours * 60 + minutes) * 60 + seconds


def expect_close(evidence, what, difference):
    """Fails if minos is further off than allowed."""
    evidence.note(f"{what}: seconds minos differs", round(difference, 3))
    if abs(difference) > ALLOWED:
        raise Failure(f"{what}: minos differs by {difference:.1f} s, more than {ALLOWED}.")


def wait_until(moment):
    """Sleeps until a moment on the clock that never jumps."""
    time.sleep(max(0, moment - time.monotonic()))


@check(
    "clock-crosses-midnight",
    "S4",
    "`date` and `uptime` on five chosen clocks, before and after midnight",
    stage=Stage.CLOCK,
)
def clock_crosses_midnight(run, evidence):
    """Starts each clock shortly before midnight. The emulator sets it going just before it first
    replies, so the time since then is what must have been added to the chosen time.

    minos nearly always seems a little behind, for two reasons that are not its own. While the PC
    starts, before minos runs, the firmware sets the clock back by up to about a second. And the
    clock counts whole seconds, so it leaves out the part of a second that has already passed."""
    for name, (midnight, day_before, day_after) in MIDNIGHTS.items():
        evidence.note("clock", name)
        chosen = midnight - timedelta(seconds=BEFORE_MIDNIGHT)
        with run.start(evidence, "-rtc", f"base={chosen:%Y-%m-%dT%H:%M:%S}") as pc:
            replied = time.monotonic()
            pc.wait_for_prompt(1, START_LIMIT)
            minos_started = time.monotonic()

            def expect_date(number, day):
                """Asks for the date, which must be on this day and right."""
                answer, taken = ask(pc, evidence, "date", number)
                shown = (date_in(answer) - chosen).total_seconds()
                expect_close(evidence, f"date, {name}", shown - (taken - replied))
                if not answer.startswith(day):
                    raise Failure(f"date shows {answer}, not {day}, {name}.")

            expect_date(1, day_before)
            wait_until(replied + BEFORE_MIDNIGHT + ALLOWED)
            expect_date(2, day_after)
            answer, taken = ask(pc, evidence, "uptime", 3)
            difference = uptime_in(answer) - (taken - minos_started)
            expect_close(evidence, f"uptime, {name}", difference)


@check(
    "clock-keeps-time",
    "S4",
    "`date` is the Mac's local time; a minute later both commands show a minute more",
    stage=Stage.CLOCK,
)
def clock_keeps_time(run, evidence):
    """Uses the README's own command, with no word about the clock."""
    with run.start(evidence) as pc:
        pc.wait_for_prompt(1, START_LIMIT)
        minos_started = time.monotonic()
        read_answer = {"date": date_in, "uptime": uptime_in}
        first = {}
        for number, command in enumerate(read_answer, 1):
            answer, taken = ask(pc, evidence, command, number)
            first[command] = (read_answer[command](answer), taken)
            if command == "date":
                mac = datetime.now() - timedelta(seconds=time.monotonic() - taken)
                difference = (first["date"][0] - mac).total_seconds()
                expect_close(evidence, "date against the Mac's clock", difference)
            else:
                difference = first["uptime"][0] - (taken - minos_started)
                expect_close(evidence, "uptime since the prompt was seen", difference)

        for number, (command, (before, taken_before)) in enumerate(first.items(), 3):
            wait_until(taken_before + MINUTE)
            answer, taken = ask(pc, evidence, command, number)
            passed = taken - taken_before
            expect_close(evidence, "the Mac's own minute", passed - MINUTE)
            more = read_answer[command](answer) - before
            grown = more.total_seconds() if isinstance(more, timedelta) else more
            expect_close(evidence, f"{command}, a minute later", grown - MINUTE)
