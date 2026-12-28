//! Starts an image in the emulator, QEMU. The start settings are here and nowhere else.

use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::Command;

use crate::Edition;

/// The emulator's program, as Homebrew installs it.
const EMULATOR: &str = "qemu-system-x86_64";

/// The settings that make the emulated PC, except the image itself.
const SETTINGS: &[&str] = &[
    // A modern PC. Without its unused disk controller the firmware does not wait on empty ports.
    "-machine",
    "q35,sata=off",
    // A plain 64-bit processor that also knows memory pages of 1 GB, which spares the firmware
    // building a large memory table.
    "-cpu",
    "qemu64,+pdpe1gb",
    // The smallest PC minos promises to run on.
    "-m",
    "256M",
    // No network card, CD drive or serial port that nobody asked for: fewer things for the
    // firmware to try. The standard display is then asked for by name.
    "-nodefaults",
    "-vga",
    "std",
    // The PC's clock shows the Mac's local time.
    "-rtc",
    "base=localtime",
    // The UEFI firmware. QEMU brings the file and finds it by name.
    "-bios",
    "edk2-x86_64-code.fd",
    // A USB 3 controller with the stick in it, named as the first thing to start from.
    "-device",
    "qemu-xhci",
    "-device",
    "usb-storage,drive=stick,bootindex=0",
];

/// Turns this program into the emulator, so that whoever started it holds the emulator itself and
/// sees its exit code. `words` go to the emulator after minos's own settings, where a later setting
/// wins over an earlier one. Comes back only if the emulator could not be started.
pub fn start(project: &Path, edition: Edition, words: &[String]) -> Result<(), String> {
    let image = project.join(edition.image_file());
    if !image.exists() {
        return Err("There is no image yet. Build it first: cargo run build".to_string());
    }
    // QEMU ends a setting at a comma, unless the comma is doubled.
    let image_name = image.display().to_string().replace(',', ",,");
    let problem = Command::new(EMULATOR)
        .args(SETTINGS)
        .arg("-drive")
        .arg(format!("if=none,id=stick,format=raw,file={image_name}"))
        .args(words)
        .exec();
    Err(format!(
        "The emulator could not be started: {problem}.\nInstall it with: brew install qemu"
    ))
}
