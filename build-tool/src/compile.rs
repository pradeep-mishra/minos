//! Compiles the bootloader and the kernel, and packs them into the USB image.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::Edition;
use crate::image::image_with;

/// Separates compiler settings, so that a folder name with a space in it does no harm.
const SETTING_SEPARATOR: &str = "\u{1f}";

/// Compiles both programs and writes the image.
pub fn build_image(project: &Path, edition: Edition) -> Result<(), String> {
    let bootloader = compile(project, "bootloader", "x86_64-unknown-uefi", &[], &[])?;

    // The kernel runs at one fixed address, so it needs no code that works at any address
    // ("position-independent code"). The layout is a "linker script".
    let layout = project.join("kernel/memory-layout.ld");
    let kernel_settings = [
        "-Crelocation-model=static".to_string(),
        format!("-Clink-arg=-T{}", layout.display()),
    ];
    let features: &[&str] = match edition {
        Edition::Normal => &[],
        Edition::CrashTest => &["--features", "crash-test"],
        Edition::UsbTest => &["--features", "usb-test"],
    };
    let kernel = compile(
        project,
        "kernel",
        "x86_64-unknown-none",
        &kernel_settings,
        features,
    )?;

    let image_file = project.join(edition.image_file());
    let image = image_with(&read(&bootloader)?, &read(&kernel)?)?;
    let folder = image_file
        .parent()
        .ok_or("The image has no folder to go in.")?;
    fs::create_dir_all(folder)
        .and_then(|()| fs::write(&image_file, image))
        .map_err(|problem| format!("{} could not be written: {problem}.", image_file.display()))?;
    println!("The image is ready: {}", image_file.display());
    Ok(())
}

/// Reads a compiled program.
fn read(program: &Path) -> Result<Vec<u8>, String> {
    fs::read(program)
        .map_err(|problem| format!("{} could not be read: {problem}.", program.display()))
}

/// Compiles one program for the PC, and gives the path of the result.
fn compile(
    project: &Path,
    package: &str,
    target: &str,
    settings: &[String],
    features: &[&str],
) -> Result<PathBuf, String> {
    let output = project.join("target");
    let mut all_settings = hide_home_folder(project);
    all_settings.extend_from_slice(settings);
    let status = Command::new(env::var_os("CARGO").unwrap_or("cargo".into()))
        .current_dir(project)
        .args([
            "build",
            "--release",
            "--locked",
            "--package",
            package,
            "--target",
            target,
        ])
        .args(features)
        .arg("--target-dir")
        .arg(&output)
        .env(
            "CARGO_ENCODED_RUSTFLAGS",
            all_settings.join(SETTING_SEPARATOR),
        )
        .status()
        .map_err(|problem| format!("Cargo could not be started: {problem}."))?;
    if !status.success() {
        return Err(format!(
            "The {package} could not be built. Cargo's message above says why."
        ));
    }
    let extension = if package == "bootloader" { "efi" } else { "" };
    Ok(output
        .join(target)
        .join("release")
        .join(package)
        .with_extension(extension))
}

/// Compiler settings that keep the names of the builder's own folders out of the programs. Rust
/// puts source file names into them, for its failure messages.
fn hide_home_folder(project: &Path) -> Vec<String> {
    let mut settings = Vec::new();
    if let Some(home) = env::var_os("HOME") {
        settings.push(format!(
            "--remap-path-prefix={}=home",
            Path::new(&home).display()
        ));
    }
    settings.push(format!("--remap-path-prefix={}=minos", project.display()));
    settings
}
