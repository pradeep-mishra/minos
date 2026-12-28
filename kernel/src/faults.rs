//! The processor's fault handlers: what the processor calls when an instruction cannot go on, such
//! as one that uses memory it must not touch.

use shared::handover::Handover;

/// Tells the processor which handler to call for which fault. Called at startup, right after the
/// failure hook is ready.
pub fn prepare(_handover: &'static Handover) {}
