"""S1: first run, from the README to every command."""

from kit.checks import check
from kit.emulator import START_LIMIT
from kit.screen import EMPTY_ROW, TYPED, line, prompt

OPENING = [
    line(("minos", TYPED)),
    line("Type ", ("help", TYPED), " and press Enter to see every command."),
    EMPTY_ROW,
]
"""The opening screen above its prompt, as in the chosen picture `opening.png`."""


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
