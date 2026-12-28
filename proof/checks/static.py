"""Static checks: what can be seen in the code, the list of libraries and the image, without starting
minos."""

import ast
import json
import re
import shutil
from pathlib import Path

from kit.checks import PROGRAMS, Failure, Stage, check, expect_equal

SOURCES = PROGRAMS + ("proof/",)
"""Whatever holds code."""

WAITING = {"crash_message": "plan 4 shows crashes with it"}
"""Files of the shared library that no program uses yet, and what they wait for. Plan 4 removes the
last one."""

PC_KERNEL = ["--package", "kernel", "--target", "x86_64-unknown-none"]
PC_BOOTLOADER = ["--package", "bootloader", "--target", "x86_64-unknown-uefi"]
MAC_PACKAGES = ["shared", "build-tool", "shared-library-tests"]

LIBRARIES = {
    "bit_field": "0.10.4",
    "bitflags": "2.13.2",
    "const_fn": "0.4.12",
    "rustversion": "1.0.23",
    "uefi-raw": "0.18.0",
    "uguid": "2.2.1",
    "volatile": "0.4.6",
    "x86_64": "0.15.5",
}
"""Every library that may be downloaded, as the design lists them."""
MAY_USE = {
    "bootloader": {"shared", "uefi-raw", "x86_64"},
    "kernel": {"shared", "uefi-raw", "x86_64"},
    "shared": set(),
    "build-tool": set(),
    "shared-library-tests": {"shared"},
}
"""What each of minos's own packages may use directly. The shared library touches no hardware, so it
uses nothing."""

LARGEST_IMAGE = 64 * 1024 * 1024

LOOK_FILE = "shared/src/look.rs"
"""The one file with raw colours and sizes."""
DRAWING_FILES = ["picture", "grid", "letters", "text_screen", "light_screen"]
"""The shared library's files that draw."""


def source_files(run, *endings):
    """The project's own files with these endings, with their names inside the project."""
    for path in sorted(run.project.rglob("*")):
        name = path.relative_to(run.project)
        if path.suffix in endings and name.parts[0] not in ("target", "image"):
            yield str(name), path.read_text()


def without_comments_and_words(code):
    """Rust code with its comments and the texts in quotes taken out, line for line."""
    code = re.sub(r'"(?:\\.|[^"\\])*"', '""', code)
    return re.sub(r"//.*", "", code)


def fail_if_any(what, places):
    """Fails with the list of places, if there are any."""
    if places:
        raise Failure(f"{what}\n" + "\n".join(f"  {place}" for place in places))


def cargo(run, *words):
    """Runs Cargo in the fresh copy. Any warning counts as a failure."""
    result = run.command(["cargo", *words])
    if result.returncode != 0 or re.search(r"^(warning|error)", result.stdout, re.MULTILINE):
        raise Failure(f"cargo {' '.join(words)}\n{result.stdout}")


@check("formatting", "S1", "Rust's own formatting", Stage.ON_THE_MAC, SOURCES)
def formatting(run, evidence):
    """Asks Rust's formatter whether it would change anything."""
    cargo(run, "fmt", "--all", "--check")


@check("warnings", "S1", "no compiler or Clippy warning in any program", Stage.ON_THE_MAC, SOURCES)
def warnings(run, evidence):
    """Runs Clippy, which includes the compiler's own warnings, on every program for the PC it is
    built for, and on the rest for the Mac."""
    clippy = ["clippy", "--locked"]
    strict = ["--", "--deny", "warnings"]
    cargo(run, *clippy, *PC_BOOTLOADER, *strict)
    cargo(run, *clippy, *PC_KERNEL, *strict)
    cargo(run, *clippy, *PC_KERNEL, "--features", "crash-test", *strict)
    on_the_mac = [word for package in MAC_PACKAGES for word in ("--package", package)]
    cargo(run, *clippy, *on_the_mac, "--all-targets", *strict)


@check(
    "unused-code",
    "S1",
    "nothing public in the shared library is unused",
    Stage.ON_THE_MAC,
    SOURCES,
)
def unused_code(run, evidence):
    """The compiler finds unused code inside a program, but not what a library offers and nobody
    takes. So in a copy the shared library is made a part of each program, and the compiler is asked
    there. What it finds unused in every program is used by none.

    What only the tests use, or only other unused code, counts as unused. A file that waits for a
    later plan counts as used, and so does what it uses."""
    crash_test = [*PC_KERNEL, "--features", "crash-test"]
    unused = set.intersection(
        unused_when_built_in(run, "bootloader", PC_BOOTLOADER),
        unused_when_built_in(run, "kernel", PC_KERNEL),
        unused_when_built_in(run, "kernel", crash_test),
    )
    evidence.note("counted as used, though no program uses it yet", WAITING)
    fail_if_any("Offered by the shared library, used by no program:", sorted(unused))


def unused_when_built_in(run, program, words):
    """What the compiler calls unused in the shared library, once it is a part of this program."""
    copy = run.new_folder() / "minos"
    shutil.copytree(run.project, copy, ignore=shutil.ignore_patterns("target", "image"))
    sources = copy / program / "src"
    library = sources / "shared"
    shutil.move(str(copy / "shared" / "src"), str(library))
    (copy / "shared" / "src").mkdir()
    (copy / "shared" / "src" / "lib.rs").write_text("#![no_std]\n")

    # Inside a program, the library's own paths and the program's paths to it start elsewhere.
    for path in library.rglob("*.rs"):
        path.write_text(path.read_text().replace("crate::", "crate::shared::"))
    for path in sources.rglob("*.rs"):
        if library not in path.parents:
            text = re.sub(r"(?<![\w:])shared::", "crate::shared::", path.read_text())
            path.write_text(text)
    library_start = (library / "lib.rs").read_text().replace("#![no_std]\n", "")
    for name in WAITING:
        if f"pub mod {name};" not in library_start:
            raise Failure(f"The shared library has no file {name} that could wait for a plan.")
        waiting = f"#[allow(dead_code)]\npub mod {name};"
        library_start = library_start.replace(f"pub mod {name};", waiting)
    (library / "mod.rs").write_text(library_start)
    (library / "lib.rs").unlink()
    main = sources / "main.rs"
    main.write_text(main.read_text().replace("\nmod ", "\nmod shared;\nmod ", 1))

    # One build folder for all copies, so that the downloaded libraries are compiled once.
    words = ["cargo", "check", "--locked", *words, "--message-format", "json"]
    words += ["--target-dir", str(run.project / "target" / "unused-code")]
    result = run.command(words, folder=copy)
    if result.returncode != 0:
        raise Failure(f"The {program} does not build in the copy.\n{result.stdout}")
    unused = set()
    for line in result.stdout.splitlines():
        message = json.loads(line).get("message") if line.startswith("{") else None
        if not message or (message["code"] or {}).get("code") != "dead_code":
            continue
        for place in message["spans"]:
            _, inside, file = place["file_name"].partition(f"{program}/src/shared/")
            if place["is_primary"] and inside:
                code = place["text"][0]["text"].strip()
                unused.add(f"shared/src/{file}, line {place['line_start']}: {code}")
    return unused


@check(
    "comments",
    "S1",
    "every file, public item and unsafe code is explained",
    Stage.ON_THE_MAC,
    SOURCES,
)
def comments(run, evidence):
    """Clippy checks that Rust's items and unsafe blocks are explained, once it is told to. So this
    checks that it is told to, everywhere, and looks itself where Clippy does not."""
    missing = []
    settings = (run.project / "Cargo.toml").read_text()
    for rule in ("missing_docs", "missing_docs_in_private_items", "undocumented_unsafe_blocks"):
        if not re.search(rf'^{rule} = "(warn|deny)"$', settings, re.MULTILINE):
            missing.append(f"Cargo.toml: the rule {rule} is not on")
    for package in MAY_USE:
        folder = "proof/shared-library-tests" if package == "shared-library-tests" else package
        if "[lints]\nworkspace = true\n" not in (run.project / folder / "Cargo.toml").read_text():
            missing.append(f"{folder}/Cargo.toml: does not take the project's rules")

    for name, text in source_files(run, ".rs"):
        missing += [f"{name}: {what}" for what in unexplained_in_rust(text)]
    for name, text in source_files(run, ".py"):
        missing += [f"{name}: {what}" for what in unexplained_in_python(text)]
    for name, text in source_files(run, ".ld"):
        if not text.startswith("/*"):
            missing.append(f"{name}: does not open by saying what it is for")
    fail_if_any("Not explained:", missing)


def unexplained_in_rust(text):
    """What Clippy lets pass: a file without an opening, a rule switched off, and unsafe functions
    and marks without a reason."""
    if not text.startswith("//! "):
        yield "does not open by saying what it is for"
    lines = text.splitlines()
    for number, line in enumerate(lines):
        code = without_comments_and_words(line)
        if re.search(r"\b(allow|expect)\(.*(missing_docs|undocumented_unsafe)", code):
            yield f"line {number + 1} switches a rule about comments off"
        is_function = re.search(r"\bunsafe (extern \"\" )?fn \w", code)
        is_mark = "#[unsafe(" in code
        if is_function or is_mark:
            above = comment_above(lines, number)
            if not re.search("# Safety" if is_function else "SAFETY:", above):
                yield f"line {number + 1} does not say why it is safe, or when"


def comment_above(lines, number):
    """The comments and marks right above a line."""
    above = []
    while number > 0 and re.match(r"\s*(//|#\[)", lines[number - 1]):
        number -= 1
        above.append(lines[number])
    return "\n".join(above)


def unexplained_in_python(text):
    """Files, classes and functions without an explanation. Names in double underscores have a
    meaning Python gives them."""
    tree = ast.parse(text)
    if ast.get_docstring(tree) is None:
        yield "does not open by saying what it is for"
    for node in ast.walk(tree):
        if isinstance(node, (ast.FunctionDef, ast.ClassDef)):
            is_pythons_own = node.name.startswith("__") and node.name != "__init__"
            if ast.get_docstring(node) is None and not is_pythons_own:
                yield f"line {node.lineno}: {node.name}"


@check(
    "libraries",
    "S1",
    "only the libraries the design lists, used where it says",
    Stage.ON_THE_MAC,
    SOURCES,
)
def libraries(run, evidence):
    """Reads Cargo's own account of all packages and what each uses."""
    result = run.command(["cargo", "metadata", "--format-version", "1", "--locked", "--quiet"])
    if result.returncode != 0:
        raise Failure(f"Cargo gives no list of packages.\n{result.stdout}")
    packages = json.loads(result.stdout[result.stdout.index("{") :])["packages"]
    downloaded = {one["name"]: one["version"] for one in packages if one["source"]}
    evidence.note("downloaded", downloaded)
    expect_equal("The libraries that are downloaded", LIBRARIES, downloaded)
    uses = {
        one["name"]: {used["name"] for used in one["dependencies"]}
        for one in packages
        if not one["source"]
    }
    expect_equal("What minos's own packages use directly", MAY_USE, uses)


@check(
    "image-contents",
    "S1",
    "the image is 64 MB or smaller and names no folder of its builder",
    Stage.ON_THE_MAC,
)
def image_contents(run, evidence):
    """Looks for the home folder and the project's folder in every byte of the image, also written
    with two bytes a character, as UEFI programs do."""
    image = run.image().read_bytes()
    evidence.note("image size in bytes", len(image))
    if len(image) > LARGEST_IMAGE:
        raise Failure(f"The image has {len(image)} bytes, more than {LARGEST_IMAGE}.")
    found = []
    for folder in (Path.home(), run.folder, run.folder.resolve()):
        for coding in ("utf-8", "utf-16-le"):
            if str(folder).encode(coding) in image:
                found.append(f"{folder} ({coding})")
    fail_if_any("The image names a folder of whoever built it:", found)


@check(
    "colours-and-sizes",
    "S1",
    "raw colours and sizes stand in one file only",
    Stage.ON_THE_MAC,
    SOURCES,
)
def colours_and_sizes(run, evidence):
    """Looks for raw colours in all of minos's code, and for raw sizes in the files that draw."""
    drawing = [f"shared/src/{name}.rs" for name in DRAWING_FILES]
    found = []
    for name, text in source_files(run, ".rs"):
        if name == LOOK_FILE or name.startswith(("proof/", "build-tool/", "shared/src/letters/")):
            continue
        for number, line in enumerate(text.splitlines(), 1):
            code = without_comments_and_words(line)
            # The highest bit of a letter's row is its leftmost pixel, which is no size.
            numbers = re.findall(r"\b\d+\b", code.replace("1 << 31", ""))
            is_colour = re.search(r"\b0x[0-9a-fA-F]{6}\b|\bColour \{ *\w+: *\d|from_hex", code)
            is_size = name in drawing and any(int(one) > 3 for one in numbers)
            if is_colour or is_size:
                found.append(f"{name}, line {number}: {line.strip()}")
    fail_if_any(f"A raw colour or size outside {LOOK_FILE}:", found)
