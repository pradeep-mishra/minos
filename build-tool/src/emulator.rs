//! Starts an image in the emulator, QEMU. The start settings are here and nowhere else.

use std::env;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Edition;

/// The emulator's program, as Homebrew installs it.
const EMULATOR: &str = "qemu-system-x86_64";

/// The UEFI firmware that comes with the emulator, seen from the folder its program is in. It is
/// the open one called "EDK II"; its build for emulators is also known as "OVMF".
const FIRMWARE_FILE: &str = "../share/qemu/edk2-x86_64-code.fd";

/// The settings that make the emulated PC, except its two files: the firmware and the image.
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
    // A USB 3 controller ("xHCI") with the stick in it, named as the first thing to start from.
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
    let firmware = firmware_file().ok_or(NO_EMULATOR)?;
    let problem = Command::new(EMULATOR)
        .args(SETTINGS)
        .arg("-drive")
        .arg(format!(
            "if=pflash,format=raw,readonly=on,{}",
            file_setting(&firmware)
        ))
        .arg("-drive")
        .arg(format!(
            "if=none,id=stick,format=raw,{}",
            file_setting(&image)
        ))
        .args(words)
        .exec();
    Err(format!("The emulator could not be started: {problem}."))
}

/// What to say when the emulator or its firmware is missing.
const NO_EMULATOR: &str = "The emulator is not installed. Install it with: brew install qemu";

/// Finds the firmware beside the emulator's program, wherever that is installed.
fn firmware_file() -> Option<PathBuf> {
    env::split_paths(&env::var_os("PATH")?)
        .filter(|folder| folder.join(EMULATOR).exists())
        .map(|folder| folder.join(FIRMWARE_FILE))
        .find(|file| file.exists())
}

/// Names a file the way QEMU wants it. A comma ends a setting there, unless it is doubled.
fn file_setting(file: &Path) -> String {
    format!("file={}", file.display().to_string().replace(',', ",,"))
}
