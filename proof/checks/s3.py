"""S3: what this PC is made of. What `cpu`, `memory` and `devices` say is compared with what the
emulator itself says about the PC it imitates, asked through its control channel."""

import re

from checks.s1 import OPENING
from kit.checks import PROGRAMS, Failure, check, expect_equal
from kit.emulator import START_LIMIT
from kit.screen import EMPTY_ROW, QUIET, line, prompt

REACHED_BY = PROGRAMS + ("README.md", "proof/checks/s1.py")
"""Files whose change can turn a check of this file. S1's says what the opening screen shows."""

SHORT_MAKERS = {"GenuineIntel": "Intel", "AuthenticAMD": "AMD"}
"""The makers minos calls by their usual names. Any other stands as the processor spells it."""

PROCESSORS = {
    "start-settings": [],
    "intel": ["-cpu", "Haswell"],
    "amd": ["-cpu", "EPYC"],
    "another-maker": ["-cpu", "Dhyana"],
    "no-name": ["-cpu", "qemu64,+pdpe1gb,model-id="],
}
"""The processors to try, each as extra words for the emulator. The first is the README's own, the last
one that gives no name."""

KINDS = {
    0x0200: "Network, Ethernet",
    0x0300: "Display, VGA",
    0x0600: "Host bridge",
    0x0601: "ISA bridge",
    0x0604: "PCI bridge",
    0x0780: "Communication controller",
    0x0C03: "USB controller",
    0x0C05: "SMBus controller",
}
"""The plain words for every known kind of device these checks put into the PC, by the number the PCI
standards group gave that kind."""
UNKNOWN_CLASS = 0x00
"""The class of devices made before there were classes, or that fit none: it says nothing."""

NETWORK_CARD = ["-device", "e1000"]
BEHIND_BRIDGES = [
    *("-device", "pcie-root-port,id=first,chassis=1"),
    *("-device", "pcie-pci-bridge,id=second,bus=first"),
    *("-device", "e1000,bus=second,addr=3"),
]
"""A bridge, behind it another, and behind that a network card."""
UNKNOWN_DEVICE = ["-device", "edu"]
MANY_DEVICES = ["-device", "virtio-serial-pci", "-device", "pci-testdev"] * 13
"""More devices than the screen has rows, of a known and an unknown kind in turn."""


def expect_answer(pc, name, command, answer):
    """Runs the first command after startup, and compares the whole screen. When it holds more than
    fits, the first rows have scrolled off."""
    row_count = pc.wait_for_prompt(1, START_LIMIT).row_count
    pc.run(command)
    rows = [*OPENING, prompt(1, command, cursor=""), *answer, EMPTY_ROW, prompt(2)]
    pc.expect(name, rows[-row_count:])


@check(
    "processors",
    "S3",
    "`cpu` names maker and model of five processors",
    reached_by=REACHED_BY,
)
def processors(run, evidence):
    """The emulator is asked which processor it imitates, and `cpu` must say the same."""
    answers = set()
    for name, words in PROCESSORS.items():
        with run.start(evidence, *words) as pc:
            place = pc.ask("query-cpus-fast")[0]["qom-path"]
            maker = pc.ask("qom-get", path=place, property="vendor")
            model = pc.ask("qom-get", path=place, property="model-id").strip()
            evidence.note(name, [maker, model])
            answer = (SHORT_MAKERS.get(maker, maker), model or "not given by this PC")
            answers.add(answer)
            labels = [("Maker  ", QUIET), ("Model  ", QUIET)]
            rows = [line(label, value) for label, value in zip(labels, answer)]
            expect_answer(pc, name, "cpu", rows)
    # Were they all the same processor, a fixed answer would do.
    expect_equal("How many different answers there were", len(PROCESSORS), len(answers))


@check(
    "memory-amounts",
    "S3",
    "`memory` adds up and is right at 256 MB and at 6 GB",
    reached_by=REACHED_BY,
)
def memory_amounts(run, evidence):
    """The total may be a little less than the PC has, since the firmware keeps some for itself."""
    for given in (256, 6 * 1024):
        with run.start(evidence, "-m", f"{given}M") as pc:
            pc.wait_for_prompt(1, START_LIMIT)
            pc.run("memory")
            seen = pc.wait_for_prompt(2).rows[len(OPENING) + 1 : -2]
            pc.save_look(f"{given}-mb")
        amounts = [int(number) for row in seen for number in re.findall(r"(\d+) MB$", row.words)]
        if len(amounts) != 3:
            raise Failure("The answer to memory:\n" + "\n".join(row.words for row in seen))
        labels = ["Total", "Used ", "Free "]
        rows = [
            line((label, QUIET), f"{amount:>6} MB") for label, amount in zip(labels, amounts)
        ]
        expect_equal("The rows of the answer", rows, seen)
        total, used, free = amounts
        evidence.note(f"with {given} MB", amounts)
        if used <= 0 or used + free != total:
            raise Failure(f"With {given} MB, {used} used and {free} free do not make {total}.")
        if abs(total - given) > given / 10:
            raise Failure(f"The PC has {given} MB, but the total is {total} MB.")


def devices_of(pc):
    """The devices the emulator says are in its PC, in order of their places: the place, the numbers
    of maker and device, and the number of the kind. The firmware numbers what is behind a bridge,
    so this is asked once minos runs."""
    found = []

    def add(devices):
        """Adds these devices, and those behind each bridge among them."""
        for one in devices:
            place = (one["bus"], one["slot"], one["function"])
            numbers = (one["id"]["vendor"], one["id"]["device"], one["class_info"]["class"])
            found.append((*place, *numbers))
            add(one.get("pci_bridge", {}).get("devices", []))

    for bus in pc.ask("query-pci"):
        add(bus["devices"])
    return sorted(found)


def kind_in_words(kind):
    """What minos must call a kind of device."""
    if kind >> 8 == UNKNOWN_CLASS:
        return f"Unknown kind (class {UNKNOWN_CLASS:02x})"
    return KINDS[kind]


def expect_devices(run, evidence, name, words):
    """Starts a PC with these extra words, compares `devices` with the emulator's own list, and
    gives that list."""
    with run.start(evidence, *words) as pc:
        pc.wait_for_prompt(1, START_LIMIT)
        devices = devices_of(pc)
        evidence.note(f"the emulator's list, {name}", devices)
        rows = [
            line(
                f"{bus:02x}:{slot:02x}.{function}   {maker:04x}   {device:04x}    "
                + kind_in_words(kind)
            )
            for bus, slot, function, maker, device, kind in devices
        ]
        head = line(("Position  Maker  Device  Kind", QUIET))
        count = line((f"{len(devices)} devices", QUIET))
        expect_answer(pc, name, "devices", [head, *rows, count])
    return devices


@check(
    "devices-listed",
    "S3",
    "`devices` is the emulator's own list; one more card, one more line",
    reached_by=REACHED_BY,
)
def devices_listed(run, evidence):
    """First the PC of the README, then the same with a network card."""
    before = expect_devices(run, evidence, "the-start-settings", [])
    after = expect_devices(run, evidence, "one-more-card", NETWORK_CARD)
    expect_equal("The devices that were there before", before, [one for one in after if one in before])
    expect_equal("How many devices the card adds", 1, len(after) - len(before))


@check(
    "devices-behind-bridges",
    "S3",
    "a card behind two bridges is listed, and both bridges",
    reached_by=REACHED_BY,
)
def devices_behind_bridges(run, evidence):
    """The card must really be on a bus of its own, or this would show nothing."""
    devices = expect_devices(run, evidence, "behind-bridges", BEHIND_BRIDGES)
    kinds = [(bus > 0, KINDS.get(kind)) for bus, *_, kind in devices]
    for expected in [(False, "PCI bridge"), (True, "PCI bridge"), (True, "Network, Ethernet")]:
        if expected not in kinds:
            raise Failure(f"The PC was not put together as meant: {devices}")


@check(
    "devices-of-unknown-kind",
    "S3",
    "a device of a kind minos does not know is listed as such",
    reached_by=REACHED_BY,
)
def devices_of_unknown_kind(run, evidence):
    """The emulator's device for teaching has no class."""
    devices = expect_devices(run, evidence, "unknown-kind", UNKNOWN_DEVICE)
    unknown = [one for one in devices if one[-1] >> 8 == UNKNOWN_CLASS]
    expect_equal("How many devices have no known kind", 1, len(unknown))


@check(
    "devices-long-list",
    "S3",
    "of more devices than rows, the last ones and the count stay",
    reached_by=REACHED_BY,
)
def devices_long_list(run, evidence):
    """Fills nearly every place on the first bus."""
    devices = expect_devices(run, evidence, "a-long-list", MANY_DEVICES)
    if len(devices) < 30:
        raise Failure(f"Only {len(devices)} devices, too few to fill the screen.")
