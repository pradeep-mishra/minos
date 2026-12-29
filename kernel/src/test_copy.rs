//! What the USB test copy of minos does in place of the prompt: it shows on one screen what it found
//! on USB, step by step, for a photo, and then every key that comes. Everything on that screen is
//! decided and drawn in `shared::usb`.

use crate::keyboard;
use crate::system::System;

/// Looks and shows for as long as minos runs.
pub fn run(system: System) -> ! {
    let System {
        mut screen,
        mut memory,
        mut usb,
        mut keys,
        ..
    } = system;
    loop {
        usb.look(Some(&mut memory), &mut screen);
        // What a key means does not matter here: whoever draws has been told of it on the way.
        while keys.next(&mut usb).is_some() {}
        usb.show(&mut screen);
        // As long as it is still looking, it looks without pause, as minos does before its prompt.
        let now = usb.now();
        if usb.decisions().has_finished(now) {
            keyboard::sleep_until_next_look();
        }
    }
}
