//! Starts an image in the emulator. The start settings are here and nowhere else.

use std::path::Path;

use crate::Edition;

/// Starts the image and waits until the emulator ends. `words` go to the emulator after minos's own
/// settings, where a later setting wins over an earlier one.
pub fn start(project: &Path, edition: Edition, _words: &[String]) -> Result<(), String> {
    let image = project.join(edition.image_file());
    if !image.exists() {
        return Err("There is no image yet. Build it first: cargo run build".to_string());
    }
    Err("Starting the emulator is part A's next step.".to_string())
}
