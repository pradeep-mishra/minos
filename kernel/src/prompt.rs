//! The prompt: shows the opening screen, then reads a line, runs its command, and starts again.

use crate::system::System;

/// Runs the prompt for as long as minos runs.
///
/// Key codes come from [`crate::keyboard::wait_for_code`], which lets the processor sleep between
/// keys; `shared::key_decoding` turns them into keys. Commands come from
/// [`crate::commands::find`].
pub fn run(_system: System) -> ! {
    let _ = (crate::keyboard::wait_for_code, crate::commands::find);
    todo!("part B")
}
