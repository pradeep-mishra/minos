"""S4: time and date, and uptime.

There are two clocks here. The PC's own is the clock chip the emulator imitates; the other is the
Mac's. minos can only know the first, so `date` is compared with that one. The first is then
compared with the Mac's, more loosely: while the PC starts, before minos runs, it falls behind by a
second or two, which is not minos's doing. How time passes is compared with the Mac's directly.

These checks run one after the other, since a Mac that is too busy makes them fail: what minos shows
is compared with the moment the picture of it was taken, and the time that answering took in between
counts against it. Hours and days are tested in the shared library, without waiting."""

import re
import time
from datetime import datetime, timedelta
from typing import NamedTuple

from kit.checks import Failure, Stage, check
from kit.emulator import ANSWER_LIMIT, START_LIMIT
from kit.screen import EMPTY_ROW, Unreadable, prompt, read

DATE_LIMIT = 1
"""Seconds `date` may differ from the PC's own clock at the moment of the picture. Both are whole
seconds, so this is one tick: minos reads the clock a little before the picture is taken."""
CLOCK_LIMIT = 5
"""Seconds the PC's own clock may differ from what it should be by the Mac's clock."""
PASSED_LIMIT = 2
"""Seconds that may be missing or too many when time has passed: in one minute, and in `uptime`
since the prompt was seen."""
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


class Answer(NamedTuple):
    """An answer minos gave, and when the picture that shows it was taken."""

    words: str
    taken: float
    """The moment of the picture, by the Mac's clock that never jumps."""
    clock: datetime
    """What the PC's own clock showed at that moment."""


def ask(pc, evidence, command, number):
    """Runs a command at the prompt with this number, and gives its one row of answer.

    The PC's clock cannot be read at the very moment of the picture, only just before and just
    after. When both readings are the same, that is what it showed in between too. When they are
    not, the clock ticked meanwhile, and nobody can say on which side the picture was. Such a
    picture is passed over, whatever it shows, and the next one counts."""
    pc.run(command)
    sent = time.monotonic()
    around = [prompt(number, command, cursor=""), EMPTY_ROW, prompt(number + 1)]
    while True:
        clock_before = clock_of_pc(pc)
        picture = pc.picture()
        taken = time.monotonic()
        clock = clock_of_pc(pc)
        try:
            rows = read(picture).rows[-4:]
        except Unreadable:
            rows = []  # minos was still drawing.
        if len(rows) == 4 and [rows[0], *rows[2:]] == around:
            if clock == clock_before:
                break
            evidence.note("passed over", "a picture during which the PC's clock ticked")
        if taken > sent + ANSWER_LIMIT:
            pc.save_look(f"no-answer-to-{command}")
            raise Failure(f"No answer to {command} in {ANSWER_LIMIT} seconds.")
    words = rows[1].words.strip()
    evidence.save(f"{number:02}-{command}.png", picture.to_png())
    evidence.note(f"{command}, seconds from Enter to the picture", round(taken - sent, 3))
    evidence.note(command, words)
    evidence.note("the PC's own clock then", clock)
    return Answer(words, taken, clock)


def clock_of_pc(pc):
    """What the PC's own clock shows now, in whole seconds, as the emulator itself says."""
    parts = pc.ask("qom-get", path="/machine", property="rtc-time")
    # The emulator counts years from 1900 and months from 0, as programs in C do.
    year, month = parts["tm_year"] + 1900, parts["tm_mon"] + 1
    return datetime(
        year, month, parts["tm_mday"], parts["tm_hour"], parts["tm_min"], parts["tm_sec"]
    )


def next_tick(pc):
    """Waits until the PC's own clock goes on to the next second. Gives what it then shows, and that
    moment by the Mac's clock that never jumps.

    A clock that shows whole seconds hides up to one more. Only right after a tick it hides nothing,
    so there it can be compared with the Mac's to a few thousandths of a second."""
    deadline = time.monotonic() + ANSWER_LIMIT
    before = clock_of_pc(pc)
    while True:
        time.sleep(0.002)
        clock = clock_of_pc(pc)
        moment = time.monotonic()
        if clock != before:
            return clock, moment
        if moment > deadline:
            raise Failure(f"The PC's own clock stood still at {clock} for {ANSWER_LIMIT} seconds.")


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


def expect_close(evidence, what, difference, limit):
    """Fails if something is further off than its limit, too early or too late."""
    evidence.note(f"{what}: seconds off, of {limit} allowed", round(difference, 3))
    if abs(difference) > limit:
        raise Failure(f"{what}: {difference:.3f} s off, more than {limit}.")


def date_shown(evidence, answer):
    """The moment an answer to `date` stands for, which must be what the PC's own clock showed."""
    shown = date_in(answer.words)
    difference = (shown - answer.clock).total_seconds()
    expect_close(evidence, "date against the PC's own clock", difference, DATE_LIMIT)
    return shown


def expect_macs_time(pc, evidence):
    """Fails unless the PC's own clock shows the Mac's local time."""
    clock, moment = next_tick(pc)
    mac = datetime.now() - timedelta(seconds=time.monotonic() - moment)
    difference = (clock - mac).total_seconds()
    expect_close(evidence, "the PC's own clock against the Mac's", difference, CLOCK_LIMIT)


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
    """Starts each clock shortly before midnight, and asks on both sides of it."""
    for name, (midnight, day_before, day_after) in MIDNIGHTS.items():
        evidence.note("clock", name)
        chosen = midnight - timedelta(seconds=BEFORE_MIDNIGHT)
        with run.start(evidence, "-rtc", f"base={chosen:%Y-%m-%dT%H:%M:%S}") as pc:
            replied = time.monotonic()
            pc.wait_for_prompt(1, START_LIMIT)
            minos_started = time.monotonic()

            def expect_date(number, day):
                """Asks for the date, which must be on this day and right. The PC's own clock must
                be right too: the chosen time, plus the time since the emulator started.

                It started at some moment between the command and its first reply. The clock must be
                right by both, and then it is right by every moment in between."""
                answer = ask(pc, evidence, "date", number)
                date_shown(evidence, answer)
                clock, moment = next_tick(pc)
                for start_name, start in (("command", pc.started), ("first reply", replied)):
                    difference = (clock - chosen).total_seconds() - (moment - start)
                    what = f"the PC's own clock, counted from the {start_name}, {name}"
                    expect_close(evidence, what, difference, CLOCK_LIMIT)
                if not answer.words.startswith(day):
                    raise Failure(f"date shows {answer.words}, not {day}, {name}.")

            expect_date(1, day_before)
            # The PC's own clock may be behind by its whole limit, and must be past midnight too.
            wait_until(replied + BEFORE_MIDNIGHT + CLOCK_LIMIT)
            expect_date(2, day_after)
            answer = ask(pc, evidence, "uptime", 3)
            difference = uptime_in(answer.words) - (answer.taken - minos_started)
            expect_close(evidence, f"uptime, {name}", difference, PASSED_LIMIT)


@check(
    "clock-keeps-time",
    "S4",
    "`date` is the PC's clock, on the Mac's local time; a minute later both show a minute more",
    stage=Stage.CLOCK,
)
def clock_keeps_time(run, evidence):
    """Uses the README's own command, with no word about the clock."""
    with run.start(evidence) as pc:
        pc.wait_for_prompt(1, START_LIMIT)
        minos_started = time.monotonic()

        first_date = ask(pc, evidence, "date", 1)
        date_before = date_shown(evidence, first_date)
        expect_macs_time(pc, evidence)
        first_uptime = ask(pc, evidence, "uptime", 2)
        uptime_before = uptime_in(first_uptime.words)
        difference = uptime_before - (first_uptime.taken - minos_started)
        expect_close(evidence, "uptime since the prompt was seen", difference, PASSED_LIMIT)

        second_date = ask_a_minute_later(pc, evidence, "date", 3, first_date)
        grown = (date_shown(evidence, second_date) - date_before).total_seconds()
        expect_close(evidence, "date, a minute later", grown - MINUTE, PASSED_LIMIT)
        second_uptime = ask_a_minute_later(pc, evidence, "uptime", 4, first_uptime)
        grown = uptime_in(second_uptime.words) - uptime_before
        expect_close(evidence, "uptime, a minute later", grown - MINUTE, PASSED_LIMIT)
        expect_macs_time(pc, evidence)


def ask_a_minute_later(pc, evidence, command, number, first):
    """Asks the same again one minute after the first answer, by the Mac's clock. A Mac so busy that
    its own minute came out wrong fails here."""
    wait_until(first.taken + MINUTE)
    answer = ask(pc, evidence, command, number)
    passed = answer.taken - first.taken
    expect_close(evidence, "the Mac's own minute", passed - MINUTE, PASSED_LIMIT)
    return answer
