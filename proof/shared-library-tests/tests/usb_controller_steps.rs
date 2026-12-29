//! The steps of a USB controller, against played ones: from the firmware's hands to running, the
//! order in which devices are tried, when the prompt may come, and controllers that are slow,
//! silent or broken. The times are those of the design, "Time limits".

mod played_usb;

use played_usb::{Controller, Device, Pc, Port, Ps2, Wrong, legion, report};
use shared::usb::{Message, Order};

/// The PS/2 keyboard of a PC that has one.
const PS2: Ps2 = Ps2::Answers(1);

/// Types `a` on the keyboard in a port, and says what came.
fn type_a(pc: &mut Pc, port: u8) -> String {
    pc.typed.clear();
    pc.controller().send(port, &report(0, &[4]));
    pc.run_for(20);
    pc.controller().send(port, &report(0, &[]));
    pc.run_for(20);
    pc.typed.clone()
}

#[test]
fn a_pc_like_the_legion_types_from_the_first_prompt_on() {
    let mut pc = Pc::new(vec![legion()], Ps2::Silent);
    let prompt = pc.run_to_prompt();
    assert!(prompt < 2000, "the prompt came after {prompt} ms");
    assert_eq!(pc.minos.opening_message(), None);
    assert_eq!(type_a(&mut pc, 6), "a");
    assert_eq!(type_a(&mut pc, 1), "a");

    let first_steps = [
        "Controller 1: asking the firmware to let go",
        "Controller 1: waiting until it is ready",
        "Controller 1: stopping it",
        "Memory guard: switching it off",
        "PS/2: asking the keyboard",
        "Controller 1: resetting it",
        "Controller 1: waiting until it is ready",
        "Controller 1: starting it",
        "Controller 1: waiting for its ports",
        "Port 1-1: resetting the port",
        "Port 1-1: asking for a device number",
        "Port 1-1: giving it an address",
        "Port 1-1: asking for its message size",
        "Port 1-1: setting its message size",
        "Port 1-1: asking what it is",
        "Port 1-1: asking for its parts",
        "Port 1-1: opening its key channel",
        "Port 1-1: choosing its setup",
        "Port 1-1: asking for the simple form",
        "Port 1-1: asking for changes only",
        "Port 1-1: setting its lights",
    ];
    assert_eq!(pc.step_words()[..first_steps.len()], first_steps);
}
