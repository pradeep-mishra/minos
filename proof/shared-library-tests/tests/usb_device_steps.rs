//! The steps that make a USB device ready, against played devices: what is asked in which order,
//! by the numbers of the standards, and what becomes of a device that refuses, is silent, answers
//! wrongly or is pulled out, at every step.

mod played_usb;

use played_usb::{
    Controller, Device, KEYBOARD, MOUSE, Pc, Port, Ps2, STICK, TABLET, Wrong, is_request, report,
};
use shared::usb::{Message, Order, Speed};

/// A PC with one device, plugged into port 1, and a silent PS/2 part.
fn pc_with(device: Device) -> Pc {
    Pc::new(vec![Controller::new(vec![Port::with(device)])], Ps2::Silent)
}

/// The same with something going wrong, as a test copy that has finished. Gives the rows about the
/// device, from its result on.
fn result_with(device: Device, times: usize, wrong: Wrong, which: fn(&Order) -> bool) -> Outcome {
    let mut pc = pc_with(device).with_screen(1280, 800);
    pc.controller().goes_wrong(times, wrong, which);
    pc.run_to_finish();
    let words = pc.read().words;
    let row = words
        .iter()
        .position(|row| row.get(8..).is_some_and(|row| row.starts_with("1-1 ")))
        .expect("the device is listed");
    Outcome {
        result: words[row].get(54..).unwrap_or_default().to_owned(),
        reason: words[row + 1].trim_start().to_owned(),
        message: pc.minos.opening_message(),
        pc,
    }
}

/// What became of a device.
struct Outcome {
    result: String,
    reason: String,
    message: Option<Message>,
    pc: Pc,
}

/// Types `a` on the keyboard in port 1.
fn types(pc: &mut Pc) -> bool {
    pc.typed.clear();
    pc.controller().send(1, &report(0, &[4]));
    pc.controller().send(1, &report(0, &[]));
    pc.run_for(10);
    pc.typed == "a"
}

#[test]
fn a_keyboard_is_asked_what_the_standards_lay_down_in_their_order() {
    // The Legion's second keyboard, with its keys on the second of its parts and channel 0x82.
    let device = Device::new(Speed::Full, (0x048d, 0xc995), 64, &[TABLET, KEYBOARD]);
    let mut pc = pc_with(device);
    pc.run_to_prompt();
    assert!(types(&mut pc));
    let place = shared::usb::Place(0);
    let length = pc.controllers[0].device(1).parts.len() as u8;
    let ask = |kind, length| Order::Ask {
        place,
        request: [0x80, 6, 0, kind, 0, 0, length, 0],
    };
    let tell = |request, byte| Order::Tell {
        place,
        request,
        byte,
    };
    let expected = [
        Order::ResetPort { port: 1 },
        Order::AskForDeviceNumber { port: 1 },
        Order::GiveAddress {
            place,
            device: 1,
            port: 1,
            speed: Speed::Full,
            message_size: 8,
        },
        ask(1, 8),
        Order::SetMessageSize { place, size: 64 },
        ask(1, 18),
        ask(2, 9),
        ask(2, length),
        Order::OpenKeyChannel {
            place,
            channel: 0x82,
            size: 64,
            burst: 0,
            interval: 4,
            speed: Speed::Full,
        },
        tell([0x00, 9, 1, 0, 0, 0, 0, 0], None),
        tell([0x21, 0x0b, 0, 0, 1, 0, 0, 0], None),
        tell([0x21, 0x0a, 0, 0, 1, 0, 0, 0], None),
        tell([0x21, 0x09, 0, 2, 1, 0, 1, 0], Some(0)),
        Order::HandOverReports { place },
    ];
    let given: Vec<Order> = pc.controllers[0]
        .orders
        .iter()
        .map(|(_, order)| *order)
        .skip_while(|order| !matches!(order, Order::ResetPort { .. }))
        .filter(|order| !matches!(order, Order::ClearPortNews { .. }))
        .collect();
    assert_eq!(given, expected);
}

#[test]
fn every_message_size_at_every_speed() {
    // 12 Mb/s devices have one of four sizes. The played one sends messages of its own size, and
    // the controller calls them too long if it was not told.
    for size in [8, 16, 32, 64] {
        let mut pc = pc_with(Device::new(Speed::Full, (1, 2), size, &[KEYBOARD]));
        pc.run_to_prompt();
        assert!(types(&mut pc), "size {size}");
        let corrections: Vec<u16> = pc.controllers[0]
            .orders
            .iter()
            .filter_map(|(_, order)| match order {
                Order::SetMessageSize { size, .. } => Some(*size),
                _ => None,
            })
            .collect();
        let expected: &[u16] = if size == 8 { &[] } else { &[size.into()] };
        assert_eq!(corrections, expected);
    }
    for (speed, size) in [(Speed::Low, 8), (Speed::High, 64), (Speed::Super, 9)] {
        let mut pc = pc_with(Device::new(speed, (1, 2), size, &[KEYBOARD]));
        pc.run_to_prompt();
        assert!(types(&mut pc), "{speed:?}");
        let corrections =
            pc.controllers[0].orders_like(|order| matches!(order, Order::SetMessageSize { .. }));
        assert_eq!(corrections, []);
    }
    for (speed, size) in [(Speed::Full, 0), (Speed::Full, 9), (Speed::Low, 64)] {
        let device = Device::new(speed, (1, 2), size, &[KEYBOARD]);
        let outcome = result_with(device, 0, Wrong::Silence, |_| false);
        assert_eq!(
            outcome.reason, "asking for its message size: an answer that makes no sense.",
            "{speed:?} with {size}"
        );
    }
}

#[test]
fn each_kind_of_device_has_its_result() {
    for (kinds, result, message) in [
        (&[KEYBOARD, TABLET][..], "Ready as a keyboard", None),
        (&[MOUSE, KEYBOARD], "Ready as a keyboard", None),
        (&[TABLET], "May be a keyboard", Some(Message::NoKeyboard)),
        (
            &[MOUSE, TABLET],
            "May be a keyboard",
            Some(Message::NoKeyboard),
        ),
        (&[[3, 0, 1]], "May be a keyboard", Some(Message::NoKeyboard)),
        (&[MOUSE], "No keyboard", Some(Message::NoKeyboard)),
        (&[STICK], "No keyboard", Some(Message::NoKeyboard)),
        (&[[1, 1, 1]], "No keyboard", Some(Message::NoKeyboard)),
    ] {
        let device = Device::new(Speed::Full, (1, 2), 8, kinds);
        let outcome = result_with(device, 0, Wrong::Silence, |_| false);
        assert_eq!(outcome.result, result, "{kinds:?}");
        assert_eq!(outcome.message, message, "{kinds:?}");
        // Whatever is no keyboard is asked nothing more once it has said what it is.
        if result != "Ready as a keyboard" {
            assert_eq!(outcome.pc.controllers[0].device(1).told, [[0; 8]; 0]);
        }
    }
}

/// Each step that can fail: the order, the step in words, and whether the device has said by then
/// that it is a keyboard.
type FailingStep = (fn(&Order) -> bool, &'static str, bool);

/// Whether an order asks for this much of a description.
fn asks(order: &Order, kind: u8, is_wanted: fn(u8) -> bool) -> bool {
    matches!(order, Order::Ask { request, .. } if request[3] == kind && is_wanted(request[6]))
}

const FAILING_STEPS: [FailingStep; 11] = [
    (
        |order| matches!(order, Order::AskForDeviceNumber { .. }),
        "asking for a device number",
        false,
    ),
    (
        |order| matches!(order, Order::GiveAddress { .. }),
        "giving it an address",
        false,
    ),
    (
        |order| asks(order, 1, |length| length == 8),
        "asking for its message size",
        false,
    ),
    (
        |order| matches!(order, Order::SetMessageSize { .. }),
        "setting its message size",
        false,
    ),
    (
        |order| asks(order, 1, |length| length == 18),
        "asking what it is",
        false,
    ),
    (
        |order| asks(order, 2, |length| length == 9),
        "asking for its parts",
        false,
    ),
    (
        |order| asks(order, 2, |length| length > 9),
        "asking for its parts",
        false,
    ),
    (
        |order| matches!(order, Order::OpenKeyChannel { .. }),
        "opening its key channel",
        true,
    ),
    (
        |order| {
            matches!(
                order,
                Order::Tell {
                    request: [0, 9, ..],
                    ..
                }
            )
        },
        "choosing its setup",
        true,
    ),
    (
        |order| is_request(order, 0x0b),
        "asking for the simple form",
        true,
    ),
    (
        |order| matches!(order, Order::HandOverReports { .. }),
        "setting its lights",
        true,
    ),
];

#[test]
fn every_failing_step_is_named_with_its_reason() {
    for (which, step, is_keyboard) in FAILING_STEPS {
        // The controller's numbers are those of table 6-90; the words those of the design.
        for (wrong, code, reason) in [
            (Wrong::Silence, "", "no answer in time"),
            (Wrong::Code(3), " 3", "more came than fits"),
            (Wrong::Code(4), " 4", "the connection broke"),
            (Wrong::Code(6), " 6", "the device refused"),
            (Wrong::Code(5), " 5", "the controller refused"),
            (Wrong::Code(192), " 192", "the controller refused"),
        ] {
            let outcome = result_with(Device::legion_keyboard(), usize::MAX, wrong, which);
            // Late is what is known only once the prompt is there: after 500 ms without an answer,
            // or after the 2 ms the played controller needs for one.
            let (last, _) = *outcome.pc.controllers[0]
                .orders_like(which)
                .last()
                .expect("it was asked");
            let waited = if code.is_empty() { 500 } else { 2 };
            let late = if last + waited >= 2000 { ", late" } else { "" };
            assert_eq!(outcome.reason, format!("{step}: {reason}{late}."));
            assert_eq!(outcome.result, format!("Failed{code}, port 00000603"));
            let message = if is_keyboard {
                Message::KeyboardFailed
            } else {
                Message::DeviceFailed
            };
            assert_eq!(outcome.message, Some(message), "{step}");
        }
    }
}

#[test]
fn three_tries_and_the_later_ones_are_slower() {
    for (which, step, _) in FAILING_STEPS {
        for failures in 0..=3 {
            let mut pc = pc_with(Device::legion_keyboard());
            pc.controller().goes_wrong(failures, Wrong::Code(4), which);
            pc.run_for(3000);
            let is_ready = pc.minos.opening_message().is_none();
            assert_eq!(is_ready, failures < 3, "{step} fails {failures} times");
            if is_ready {
                assert!(types(&mut pc));
            }
        }
    }

    // 100 ms before a later try, 50 ms after the reset, 10 ms after the address. For the first try
    // the standard's 10 and 2 ms. minos counts whole ms, and what counts as the same one may have
    // come almost 1 ms later, so it rests for one more.
    let mut pc = pc_with(Device::legion_keyboard());
    pc.controller().goes_wrong(1, Wrong::Code(4), |order| {
        asks(order, 1, |length| length == 8)
    });
    pc.run_to_prompt();
    let times = |which: fn(&Order) -> bool| -> Vec<u64> {
        pc.controllers[0]
            .orders_like(which)
            .iter()
            .map(|(time, _)| *time)
            .collect()
    };
    let resets = times(|order| matches!(order, Order::ResetPort { .. }));
    let numbers = times(|order| matches!(order, Order::AskForDeviceNumber { .. }));
    let addresses = times(|order| matches!(order, Order::GiveAddress { .. }));
    let questions = times(|order| asks(order, 1, |length| length == 8));
    // The played port needs 50 ms for its reset, the controller 2 ms for each order.
    assert_eq!(numbers[0] - resets[0], 50 + 11);
    assert_eq!(numbers[1] - resets[1], 50 + 51);
    assert_eq!(questions[0] - addresses[0], 2 + 3);
    assert_eq!(questions[1] - addresses[1], 2 + 11);
    assert_eq!(resets[1] - questions[0], 2 + 100);
}

#[test]
fn a_device_that_failed_gives_its_number_back() {
    let outcome = result_with(
        Device::legion_keyboard(),
        usize::MAX,
        Wrong::Code(6),
        |order| is_request(order, 0x0b),
    );
    let given_back: Vec<Order> = outcome.pc.controllers[0]
        .orders_like(|order| matches!(order, Order::GiveBack { .. }))
        .iter()
        .map(|(_, order)| *order)
        .collect();
    let expected = (0..3).map(|number| Order::GiveBack {
        place: Some(shared::usb::Place(number)),
        device: number + 1,
    });
    assert_eq!(given_back, expected.collect::<Vec<_>>());
}

#[test]
fn a_keyboard_that_does_not_want_two_of_the_requests_still_types() {
    for request in [0x0a, 0x09] {
        for wrong in [
            Wrong::Code(6),
            Wrong::Code(4),
            Wrong::Code(3),
            Wrong::Silence,
            Wrong::Late(400),
        ] {
            // After a refusal the played device takes nothing more until that is cleared. After
            // silence it stops the test at any further request.
            let is_silent = matches!(wrong, Wrong::Silence);
            let mut pc = pc_with(Device::legion_keyboard());
            pc.controller()
                .goes_wrong(1, wrong.clone(), move |order| is_request(order, request));
            pc.run_to_prompt();
            assert_eq!(pc.minos.opening_message(), None, "{request:#x}: {wrong:?}");
            assert!(types(&mut pc), "{request:#x}: {wrong:?}");
            let lights = pc.controllers[0].orders_like(|order| is_request(order, 0x09));
            let expected = usize::from(!(is_silent && request == 0x0a));
            assert_eq!(lights.len(), expected, "{request:#x}: {wrong:?}");
            // A refusal stops the control channel, so that is cleared at once (4.6.8).
            let cleared =
                pc.controllers[0].orders_like(|order| matches!(order, Order::ClearRefusal { .. }));
            let expected = usize::from(matches!(wrong, Wrong::Code(_)));
            assert_eq!(cleared.len(), expected, "{request:#x}: {wrong:?}");
        }
    }
}

#[test]
fn a_port_whose_reset_goes_wrong() {
    let reset_row = |change: fn(&mut Port)| {
        let mut port = Port::with(Device::legion_keyboard());
        change(&mut port);
        let mut pc = Pc::new(vec![Controller::new(vec![port])], Ps2::Silent).with_screen(1280, 800);
        pc.run_to_finish();
        (pc.read().words.join("\n"), pc)
    };
    let (words, pc) = reset_row(|port| port.reset_takes = None);
    assert!(words.contains("resetting the port: no answer in time."));
    assert_eq!(pc.minos.opening_message(), Some(Message::DeviceFailed));
    let resets = pc.controllers[0].orders_like(|order| matches!(order, Order::ResetPort { .. }));
    // 200 ms for the reset, then 100 ms of rest.
    assert_eq!(resets[1].0 - resets[0].0, 300);

    let (words, _) = reset_row(|port| port.drops_off_at_reset = true);
    assert!(words.contains("resetting the port: the port did not come back."));
}

#[test]
fn a_device_pulled_out_at_any_step_fails_no_message() {
    let mut pc = pc_with(Device::legion_keyboard());
    let prompt = pc.run_to_prompt();
    for time in (60..prompt).step_by(3) {
        let mut pc = pc_with(Device::legion_keyboard());
        pc.run_for(time);
        let resets =
            pc.controllers[0].orders_like(|order| matches!(order, Order::ResetPort { .. }));
        // While its port is reset, one that is pulled out looks like one that did not survive the
        // reset. That one is worth a message. The played port needs 50 ms.
        let is_being_reset = resets.last().is_some_and(|(began, _)| pc.now < began + 50);
        let message = if is_being_reset {
            Message::DeviceFailed
        } else {
            Message::NoKeyboard
        };
        pc.controller().pull_out(1);
        // Its questions stay without an answer from now on.
        pc.controller()
            .goes_wrong(usize::MAX, Wrong::Code(4), |order| {
                matches!(
                    order,
                    Order::GiveAddress { .. } | Order::Ask { .. } | Order::Tell { .. }
                )
            });
        pc.run_for(3000);
        assert_eq!(
            pc.minos.opening_message(),
            Some(message),
            "pulled out after {time} ms"
        );

        // Plugged in again it types, though it was tried before.
        pc.controller().wrong.clear();
        let now = pc.now;
        pc.controller().plug_in(1, &Device::legion_keyboard(), now);
        pc.run_for(1000);
        assert!(types(&mut pc), "pulled out after {time} ms");
    }
}

#[test]
fn reading_that_stops_is_begun_anew_three_times_in_a_row() {
    for code in [4, 6, 3] {
        let mut pc = pc_with(Device::legion_keyboard()).with_screen(1280, 800);
        pc.run_to_finish();
        // A report that came through ends the row, so it may go on for ever that way.
        for _ in 0..5 {
            for _ in 0..3 {
                pc.controller().stop_reading(1, code);
                pc.run_for(200);
            }
            assert!(types(&mut pc));
        }
        pc.controller().send(1, &report(0, &[4]));
        for _ in 0..3 {
            pc.controller().stop_reading(1, code);
            pc.run_for(200);
        }
        assert!(!pc.read().words.join("\n").contains("Reading failed"));
        pc.controller().stop_reading(1, code);
        pc.typed.clear();
        pc.run_for(2000);
        assert_eq!(pc.typed, "", "its held key came up");
        let reason = match code {
            4 => "the connection broke",
            6 => "the device refused",
            _ => "more came than fits",
        };
        let words = pc.read().words.join("\n");
        assert!(
            words.contains(&format!("Reading failed: {reason}.")),
            "{words}"
        );
    }
}

#[test]
fn a_keyboard_with_a_silent_control_channel_is_read_on_without_asking_it() {
    // The played device stops the test at any request after a silent one.
    let mut pc = pc_with(Device::legion_keyboard());
    pc.controller()
        .goes_wrong(1, Wrong::Silence, |order| is_request(order, 0x0a));
    pc.run_to_prompt();
    pc.controller().stop_reading(1, 4);
    pc.run_for(300);
    assert!(types(&mut pc));

    // Silent only when it is told to begin anew.
    let mut pc = pc_with(Device::legion_keyboard());
    pc.run_to_prompt();
    pc.controller().goes_wrong(1, Wrong::Silence, |order| {
        matches!(order, Order::Tell { .. })
    });
    pc.controller().stop_reading(1, 6);
    pc.run_for(1000);
    pc.controller().stop_reading(1, 6);
    pc.run_for(1000);
    assert!(types(&mut pc));
}

#[test]
fn a_keyboard_pulled_out_lets_go_of_its_keys() {
    let mut keyboards = vec![Port::with(Device::legion_keyboard()); 2];
    keyboards[1] = Port::with(Device::legion_lights());
    let mut pc = Pc::new(vec![Controller::new(keyboards)], Ps2::Silent);
    pc.run_to_prompt();
    // Shift and `a` are held while it is pulled out.
    pc.controller().send(1, &report(2, &[4]));
    pc.run_for(20);
    pc.controller().pull_out(1);
    pc.run_for(1000);
    pc.controller().send(2, &report(0, &[5]));
    pc.controller().send(2, &report(0, &[]));
    pc.run_for(20);
    assert_eq!(pc.typed, "Ab");
}

#[test]
fn a_silent_device_does_not_hold_the_others_up() {
    let mut controller = Controller::new(vec![
        Port::with(Device::legion_lights()),
        Port::with(Device::legion_keyboard()),
    ]);
    // Port 1 is silent at its description, at every try. It gets the places 0, 2 and 3.
    controller.goes_wrong(
        usize::MAX,
        Wrong::Silence,
        |order| matches!(order, Order::Ask { place, .. } if place.0 != 1),
    );
    let mut pc = Pc::new(vec![controller], Ps2::Silent);
    assert!(pc.run_to_prompt() <= 2000);
    assert_eq!(pc.minos.opening_message(), Some(Message::DeviceFailed));
    pc.controller().send(2, &report(0, &[4]));
    pc.run_for(10);
    assert_eq!(pc.typed, "a");
}
