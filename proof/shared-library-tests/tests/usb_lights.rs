//! The light for Caps Lock on USB keyboards, against played ones. The bytes are those of HID 1.11,
//! section 7.2.2 and appendix B.1: one byte with a bit for each light, bit 1 for Caps Lock.

mod played_usb;

use played_usb::{
    Controller, Device, KEYBOARD, Pc, Port, Ps2, TABLET, Wrong, controller_with, is_request, report,
};
use shared::key_meeting::KeyCodes;
use shared::usb::{Moment, Order, Speed};

/// The keys, by their numbers in a report.
const A: u8 = 4;
const CAPS_LOCK: u8 = 0x39;
/// What a keyboard is told.
const OFF: u8 = 0;
const ON: u8 = 2;
/// More than any keyboard needs to be told.
const SOON: Moment = 50;

/// A PC with these devices, once its prompt is there.
fn pc_with(devices: &[(u8, Device)]) -> Pc {
    let mut pc = Pc::new(vec![controller_with(devices)], Ps2::Answers(1));
    pc.run_to_prompt();
    pc
}

/// Presses and lets go of a key on the keyboard behind these ports.
fn press(pc: &mut Pc, path: &[u8], key: u8) {
    pc.controller().send_behind(path, &report(0, &[key]));
    pc.run_for(5);
    pc.controller().send_behind(path, &report(0, &[]));
    pc.run_for(SOON);
}

/// What the light of the keyboard behind these ports was told so far.
fn lights(pc: &mut Pc, path: &[u8]) -> Vec<u8> {
    pc.controller().device_behind(path).lights.clone()
}

#[test]
fn every_keyboard_shows_it_whichever_one_switched_it() {
    let hub = Device::hub(Speed::High, vec![None, Some(Device::slow_keyboard())]);
    let mut pc = pc_with(&[
        (1, Device::legion_keyboard()),
        (2, hub),
        (6, Device::legion_keyboard()),
        (9, Device::mouse()),
    ]);
    let all = [&[1][..], &[2, 2], &[6]];
    let mut expected = vec![OFF];
    for path in all {
        assert_eq!(lights(&mut pc, path), expected);
    }
    for path in all {
        for state in [ON, OFF] {
            press(&mut pc, path, CAPS_LOCK);
            expected.push(state);
            for path in all {
                assert_eq!(lights(&mut pc, path), expected);
            }
        }
    }
    // The same key on a PS/2 keyboard, which has the number 3a there.
    for state in [ON, OFF] {
        pc.send_ps2(KeyCodes::plain(0x3a));
        pc.send_ps2(KeyCodes::plain(0xba));
        pc.run_for(SOON);
        expected.push(state);
        for path in all {
            assert_eq!(lights(&mut pc, path), expected);
        }
    }
    let to_mouse = pc.controller().device_behind(&[9]).lights.clone();
    assert_eq!(to_mouse, []);
}

#[test]
fn the_request_names_the_part_that_is_the_keyboard() {
    let device = Device::new(Speed::Full, (1, 2), 8, &[TABLET, KEYBOARD]);
    let mut pc = pc_with(&[(1, device)]);
    press(&mut pc, &[1], CAPS_LOCK);
    let told = &pc.controller().device_behind(&[1]).told;
    assert_eq!(told.last(), Some(&[0x21, 9, 0, 2, 1, 0, 1, 0]));
}

#[test]
fn a_keyboard_that_comes_later_shows_it_too() {
    let mut pc = pc_with(&[(1, Device::legion_keyboard())]);
    press(&mut pc, &[1], CAPS_LOCK);
    let now = pc.now;
    pc.controller().plug_in(3, &Device::slow_keyboard(), now);
    pc.run_for(2000);
    assert_eq!(lights(&mut pc, &[3]), [ON]);
    // The only one is pulled out and plugged in again: Caps Lock is still on.
    let keyboard = pc.controller().pull_out(1);
    pc.controller().pull_out(3);
    pc.run_for(100);
    let now = pc.now;
    pc.controller().plug_in(1, &keyboard, now);
    pc.run_for(2000);
    assert_eq!(lights(&mut pc, &[1]), [ON]);
    pc.typed.clear();
    press(&mut pc, &[1], A);
    assert_eq!(pc.typed, "A");
}

#[test]
fn a_keyboard_on_another_controller_shows_it_too() {
    let one = || Controller::new(vec![Port::with(Device::legion_keyboard())]);
    let mut pc = Pc::new(vec![one(), one()], Ps2::Silent);
    pc.run_to_prompt();
    press(&mut pc, &[1], CAPS_LOCK);
    for controller in &mut pc.controllers {
        assert_eq!(controller.device_behind(&[1]).lights, [OFF, ON]);
    }
}

#[test]
fn it_ends_right_when_the_key_is_pressed_faster_than_a_keyboard_can_be_told() {
    let mut pc = pc_with(&[
        (1, Device::legion_keyboard()),
        (6, Device::legion_keyboard()),
    ]);
    for presses in [1, 2, 3, 6] {
        let was_on = lights(&mut pc, &[6]).last() == Some(&ON);
        for _ in 0..presses {
            pc.controller().send(1, &report(0, &[CAPS_LOCK]));
            pc.controller().send(1, &report(0, &[]));
        }
        pc.run_for(SOON);
        let is_on = was_on != (presses % 2 == 1);
        for path in [[1], [6]] {
            let last = lights(&mut pc, &path).last().copied();
            assert_eq!(last, Some(if is_on { ON } else { OFF }), "{presses} times");
        }
    }
}

/// Whether an order sets a light.
fn sets_light(order: &Order) -> bool {
    is_request(order, 9)
}

#[test]
fn a_keyboard_that_refuses_its_light_still_types() {
    // From the start, or only later; a refusal, or something that went wrong on the wire.
    for code in [6, 4] {
        for skipped in [0, 1] {
            let mut controller = controller_with(&[(1, Device::legion_keyboard())]);
            let count = std::cell::Cell::new(0);
            controller.goes_wrong(usize::MAX, Wrong::Code(code), move |order| {
                count.set(count.get() + usize::from(sets_light(order)));
                sets_light(order) && count.get() > skipped
            });
            let mut pc = Pc::new(vec![controller], Ps2::Silent);
            pc.run_to_prompt();
            press(&mut pc, &[1], A);
            press(&mut pc, &[1], CAPS_LOCK);
            press(&mut pc, &[1], A);
            press(&mut pc, &[1], CAPS_LOCK);
            press(&mut pc, &[1], A);
            assert_eq!(pc.typed, "aAa");
            // Once for each change, and not again and again.
            assert_eq!(pc.controller().orders_like(sets_light).len(), 3);
        }
    }
}

#[test]
fn a_keyboard_that_is_silent_about_its_light_still_types_and_is_not_asked_again() {
    for skipped in [0, 1] {
        let mut controller = controller_with(&[(1, Device::legion_keyboard())]);
        let count = std::cell::Cell::new(0);
        controller.goes_wrong(usize::MAX, Wrong::Silence, move |order| {
            count.set(count.get() + usize::from(sets_light(order)));
            sets_light(order) && count.get() > skipped
        });
        let mut pc = Pc::new(vec![controller], Ps2::Silent);
        pc.run_to_prompt();
        for _ in 0..4 {
            press(&mut pc, &[1], CAPS_LOCK);
            pc.run_for(1000);
        }
        press(&mut pc, &[1], A);
        assert_eq!(pc.typed, "a");
        assert_eq!(pc.controller().orders_like(sets_light).len(), skipped + 1);
    }
}
