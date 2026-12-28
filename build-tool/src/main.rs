//! The build tool: builds the minos USB image and starts it in the emulator. It runs on the Mac,
//! from any folder inside the project:
//!
//! ```text
//! cargo run build          builds image/minos.img
//! cargo run start          starts that image in the emulator
//! cargo run crash-test     builds image/minos-crash-test.img and starts it
//! ```
//!
//! Any further words after `start` and `crash-test` go to the emulator, after minos's own settings;
//! there a later setting wins over an earlier one.

mod compile;
mod emulator;
mod image;

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

/// Which of the two copies of minos is meant.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Edition {
    /// minos as it goes on a stick.
    Normal,
    /// The same with the `crash` command added.
    CrashTest,
}

impl Edition {
    /// Where its image is, inside the project folder.
    fn image_file(self) -> &'static str {
        match self {
            Edition::Normal => "image/minos.img",
            Edition::CrashTest => "image/minos-crash-test.img",
        }
    }
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

/// Does what the first word after `cargo run` asks for.
fn run() -> Result<(), String> {
    let project = project_folder()?;
    let mut words = env::args().skip(1);
    let task = words.next().unwrap_or_default();
    let emulator_words: Vec<String> = words.collect();
    match task.as_str() {
        "build" if emulator_words.is_empty() => compile::build_image(&project, Edition::Normal),
        "start" => emulator::start(&project, Edition::Normal, &emulator_words),
        "crash-test" => {
            compile::build_image(&project, Edition::CrashTest)?;
            emulator::start(&project, Edition::CrashTest, &emulator_words)
        }
        _ => Err(
            "Use one of these:\n  cargo run build\n  cargo run start\n  cargo run crash-test"
                .to_string(),
        ),
    }
}

/// The project's own folder. Cargo says where the build tool's source is, so this is right in any
/// copy of the project and from any folder.
fn project_folder() -> Result<PathBuf, String> {
    let own_folder = env::var_os("CARGO_MANIFEST_DIR")
        .ok_or("Start this with `cargo run`, so that it can find the project.")?;
    let mut project = PathBuf::from(own_folder);
    project.pop();
    Ok(project)
}
