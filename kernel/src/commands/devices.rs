//! The `devices` command: lists the devices on the PCI bus.

use super::{Command, ExtraWords, Group};
use shared::text_screen::Ink;

use crate::pci::{self, Device};
use crate::system::System;

/// The command's entry in the list.
pub const COMMAND: Command = Command {
    name: "devices",
    purpose: "List the devices inside this PC",
    group: Group::ThisPc,
    extra_words: ExtraWords::Refused,
    run,
};

/// Prints a row for each device, then how many there are.
fn run(system: &mut System, _words: &str) {
    system
        .screen
        .print(Ink::Quiet, "Position  Maker  Device  Kind");
    system.screen.end_line();
    let mut count = 0;
    for Device {
        bus,
        slot,
        function,
        maker,
        device,
        kind,
    } in pci::devices()
    {
        system.screen.print(
            Ink::Text,
            format_args!("{bus:02x}:{slot:02x}.{function}   {maker:04x}   {device:04x}    {kind}"),
        );
        system.screen.end_line();
        count += 1;
    }
    let noun = if count == 1 { "device" } else { "devices" };
    system
        .screen
        .print(Ink::Quiet, format_args!("{count} {noun}"));
    system.screen.end_line();
}
