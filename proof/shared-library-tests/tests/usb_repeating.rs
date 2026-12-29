//! A key that is held down on a USB keyboard: when it types again, how often, and when it must stop.

mod played_usb;

use played_usb::{Controller, Device, Pc, Port, Ps2, report};

/// The number of `a`, and of Enter.
const A: u8 = 4;
const ENTER: u8 = 0x28;

/// A PC with two keyboards at its prompt.
fn pc() -> Pc {
    let ports = vec![Port::with(Device::legion_keyboard()); 2];
    let mut pc = Pc::new(vec![Controller::new(ports)], Ps2::Silent);
    pc.run_to_prompt();
    pc
}

/// Holds these keys on the keyboard in port 1 for some time, and gives what was typed meanwhile.
fn hold(pc: &mut Pc, modifiers: u8, keys: &[u8], time: u64) -> String {
    pc.typed.clear();
    pc.typed_at.clear();
    pc.controller().send(1, &report(modifiers, keys));
    pc.run_for(time);
    std::mem::take(&mut pc.typed)
}

#[test]
fn a_held_key_waits_half_a_second_and_then_types_25_times_a_second() {
    let mut pc = pc();
    let began = pc.now;
    assert_eq!(hold(&mut pc, 0, &[A], 499), "a");
    pc.run_for(2001);
    let times: Vec<u64> = pc.typed_at.iter().map(|time| time - began).collect();
    // The second one 500 ms after the first, then one every 40 ms.
    assert!((500..=502).contains(&(times[1] - times[0])), "{times:?}");
    for pair in times[1..].windows(2) {
        assert!((40..=41).contains(&(pair[1] - pair[0])), "{times:?}");
    }
    assert!((49..=52).contains(&times.len()), "{} times", times.len());
    assert_eq!(hold(&mut pc, 0, &[], 3000), "", "nothing once it is let go");
}

#[test]
fn enter_and_backspace_repeat_too_but_shift_does_not() {
    let mut pc = pc();
    assert!(hold(&mut pc, 0, &[ENTER], 1000).len() > 10);
    hold(&mut pc, 0, &[], 10);
    assert!(hold(&mut pc, 0, &[0x2a], 1000).chars().count() > 10);
    hold(&mut pc, 0, &[], 10);
    assert_eq!(hold(&mut pc, 2, &[], 10), "");
    for _ in 0..100 {
        pc.now += 20;
        assert_eq!(
            pc.minos.next_key_codes(pc.now),
            None,
            "Shift goes down once"
        );
    }
    // Shift that is held together with a letter types capitals.
    let words = hold(&mut pc, 2, &[A], 1000);
    assert!(words.len() > 10 && words.chars().all(|letter| letter == 'A'));
}

#[test]
fn the_last_key_pressed_repeats() {
    let mut pc = pc();
    hold(&mut pc, 0, &[A], 700);
    let words = hold(&mut pc, 0, &[A, 5], 1000);
    assert!(words.starts_with("bb") && !words.contains('a'), "{words}");
    // Letting go of the first changes nothing. Letting go of the last ends it, as on a PS/2 one.
    assert!(hold(&mut pc, 0, &[5], 200).starts_with("bb"));
    hold(&mut pc, 0, &[5, A], 10);
    assert_eq!(hold(&mut pc, 0, &[5], 2000), "");

    // On another keyboard it takes over too.
    hold(&mut pc, 0, &[], 10);
    hold(&mut pc, 0, &[A], 700);
    pc.typed.clear();
    pc.controller().send(2, &report(0, &[5]));
    pc.run_for(1000);
    assert!(pc.typed.starts_with("bb") && !pc.typed.contains('a'));
    // The same key on the other one coming up ends nothing here.
    pc.controller().send(2, &report(0, &[5, A]));
    pc.run_for(700);
    pc.typed.clear();
    pc.controller().send(1, &report(0, &[]));
    pc.run_for(200);
    assert!(pc.typed.starts_with("aa"));
}

#[test]
fn a_pause_never_types_a_key_that_may_have_been_let_go() {
    let mut pc = pc();
    hold(&mut pc, 0, &[A], 700);
    // minos did not look for 3 seconds. Nothing is made up for, and the wait begins anew.
    pc.now += 3000;
    pc.typed.clear();
    pc.look();
    pc.run_for(495);
    assert_eq!(pc.typed, "");
    pc.run_for(200);
    assert!(pc.typed.len() > 2);

    // A key let go meanwhile types nothing more at all.
    pc.controller().send(1, &report(0, &[]));
    pc.now += 3000;
    pc.typed.clear();
    pc.run_for(2000);
    assert_eq!(pc.typed, "");

    // A short pause, such as a screen that scrolls, does not hold the row up, nor doubles a key.
    hold(&mut pc, 0, &[A], 700);
    pc.now += 90;
    pc.typed.clear();
    pc.look();
    assert_eq!(pc.typed, "a");
    pc.run_for(39);
    assert_eq!(pc.typed, "a");
}

#[test]
fn a_held_key_stops_repeating_when_reading_begins_anew() {
    let mut pc = pc();
    hold(&mut pc, 0, &[A], 700);
    // The connection breaks, and in that moment the key is let go: that report never comes.
    pc.controller().stop_reading(1, 4);
    pc.typed.clear();
    pc.run_for(3000);
    assert_eq!(pc.typed, "");
    // Reading goes on. A key that is still down types nothing by itself, a new one does.
    assert_eq!(hold(&mut pc, 0, &[A], 1000), "");
    assert_eq!(hold(&mut pc, 0, &[A, 5], 100), "b");
    hold(&mut pc, 0, &[], 10);
    assert_eq!(hold(&mut pc, 0, &[A], 100), "a");

    // The same when the key went down in the very moment before.
    hold(&mut pc, 0, &[], 10);
    pc.typed.clear();
    pc.controller().send(1, &report(0, &[A]));
    pc.controller().stop_reading(1, 4);
    pc.run_for(3000);
    assert_eq!(pc.typed, "a");

    // A key held on another keyboard goes on.
    hold(&mut pc, 0, &[], 10);
    pc.controller().send(2, &report(0, &[5]));
    pc.run_for(700);
    pc.controller().stop_reading(1, 4);
    pc.typed.clear();
    pc.run_for(1000);
    assert!(pc.typed.starts_with("bb"));
}
