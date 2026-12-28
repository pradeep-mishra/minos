"""Looks at the kit itself: whether its tools answer, and whether it can start minos, type at it and
read what it says."""

from kit.checks import Failure
from kit.command import run_command
from kit.emulator import START_LIMIT
from kit.evidence import Evidence
from kit.font import CHECKSUMS
from kit.project import PROJECT, Run
from kit.screen import line, prompt

TOOLS = ["rustc", "cargo-clippy", "rustfmt", "qemu-system-x86_64", "python3", "git"]
"""The tools the checks need. Each prints its version when asked."""


def examine(checks):
    """Looks at one thing after another and prints each. Gives 0 if all is well."""
    for tool in TOOLS:
        try:
            answer = run_command([tool, "--version"])
        except (OSError, Failure) as problem:
            print(f"{tool} does not answer: {problem}")
            return 1
        if answer.returncode != 0:
            print(f"{tool} does not answer: {answer.stdout}")
            return 1
        print(answer.stdout.splitlines()[0])
    # `verify.py` compares them before it does anything else.
    print(f"{len(CHECKSUMS)} font files are the font maker's")
    print(f"{len(checks)} checks found")
    if not checks:
        return 1

    run = Run()
    evidence = Evidence(PROJECT / "target" / "evidence" / "doctor")
    try:
        run.image()
        print("The image builds")
        with run.start(evidence) as pc:
            pc.wait_for_prompt(1, START_LIMIT)
            print("minos starts and shows its prompt")
            pc.type("echo doctor")
            pc.press("ret")
            screen = pc.wait_for_prompt(2)
            if screen.rows[3:5] != [prompt(1, "echo doctor", cursor=""), line("doctor")]:
                raise Failure(f"The answer reads:\n{screen.words()}")
            print("A typed echo is read back")
    except Failure as problem:
        print(problem)
        return 1
    finally:
        evidence.close()
        run.close()
    print("All is well")
    return 0
