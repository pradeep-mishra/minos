//! Hubs, against played ones that are as strict as the standard ("USB 2.0", chapter 11, and "xHCI
//! 1.2" for what the controller must know of them). The emulator's hubs are of the slowest kind and
//! forgive much, so what a fast one needs is only shown here.

mod played_usb;

use played_usb::{Controller, Device, Pc, Port, Ps2, Wrong, controller_with, is_request, report};
use shared::usb::entries::{HubsBetween, Translator};
use shared::usb::{Moment, Order, Speed};

/// How long a keyboard may take from being plugged in until it types (S8).
const LIMIT: Moment = 2000;

/// The letters a and b, by their numbers in a report.
const A: u8 = 4;
const B: u8 = 5;

/// A PC with this in port 2, and a keyboard straight on it in port 6.
fn pc_with(device: Device) -> Pc {
    pc_of(controller_with(&[
        (2, device),
        (6, Device::legion_keyboard()),
    ]))
}

fn pc_of(controller: Controller) -> Pc {
    Pc::new(vec![controller], Ps2::Silent)
}

/// A hub with four ports and a keyboard in the first.
fn hub_with(device: Device) -> Device {
    Device::hub(Speed::High, vec![Some(device), None, None, None])
}

/// This many hubs, one behind the other, each in the first port of the one before, and a keyboard in
/// the last.
fn hubs_in_a_row(count: usize) -> Device {
    (0..count).fold(Device::slow_keyboard(), |device, _| {
        Device::hub(Speed::High, vec![Some(device), None])
    })
}

/// Presses and lets go of a key on the keyboard behind these ports, and expects what it types.
#[track_caller]
fn assert_types(pc: &mut Pc, path: &[u8], key: u8, letter: &str) {
    pc.typed.clear();
    pc.controller().send_behind(path, &report(0, &[key]));
    pc.run_for(5);
    pc.controller().send_behind(path, &report(0, &[]));
    pc.run_for(5);
    assert_eq!(pc.typed, letter);
}

/// The orders that give a device behind port 2 its address, by what they say of the hubs.
fn hubs_told(pc: &mut Pc) -> Vec<HubsBetween> {
    let given = pc
        .controller()
        .orders_like(|order| matches!(order, Order::GiveAddress { port: 2, .. }));
    let hubs = given.iter().map(|(_, order)| match order {
        Order::GiveAddress { hubs, .. } => *hubs,
        _ => unreachable!(),
    });
    hubs.collect()
}

#[test]
fn a_hub_is_asked_and_told_what_the_standard_says() {
    let mut pc = pc_with(hub_with(Device::legion_keyboard()));
    pc.run_to_prompt();
    let place = match pc
        .controller()
        .orders_like(|order| matches!(order, Order::SayItIsHub { .. }))[..]
    {
        [(_, order @ Order::SayItIsHub { place, .. })] => {
            // 4 ports, and table 11-13's bits 5 and 6 are 0: 8 bit times to think.
            let expected = Order::SayItIsHub {
                place,
                port_count: 4,
                think_time: 0,
            };
            assert_eq!(order, expected);
            place
        }
        ref other => panic!("told {} times", other.len()),
    };
    let asked = pc.controller().orders_like(|order| {
        matches!(order, Order::Ask { place: of, request } | Order::Tell { place: of, request, .. }
            if *of == place && request[0] & 0x20 != 0)
    });
    let requests: Vec<[u8; 8]> = asked
        .iter()
        .map(|(_, order)| match order {
            Order::Ask { request, .. } | Order::Tell { request, .. } => *request,
            _ => unreachable!(),
        })
        .collect();
    // Its description (11.24.2.5), then power for each port (11.24.2.13, feature 8).
    assert_eq!(requests[0], [0xa0, 6, 0, 0x29, 0, 0, 71, 0]);
    for port in 1..=4 {
        assert_eq!(requests[usize::from(port)], [0x23, 3, 8, 0, port, 0, 0, 0]);
    }
    // Then the first port: its state (11.24.2.7), "the device has changed" is known (feature 16),
    // a reset (feature 4), and "the reset has ended" is known (feature 20).
    let of_first: Vec<[u8; 8]> = requests[5..]
        .iter()
        .copied()
        .filter(|request| request[4] == 1 && request[0] != 0xa3)
        .collect();
    assert_eq!(
        of_first,
        [
            [0x23, 1, 16, 0, 1, 0, 0, 0],
            [0x23, 3, 4, 0, 1, 0, 0, 0],
            [0x23, 1, 20, 0, 1, 0, 0, 0],
        ]
    );
    assert!(requests.contains(&[0xa3, 0, 0, 0, 1, 0, 4, 0]));
}

#[test]
fn a_hubs_time_to_think_and_time_for_power_are_heard() {
    let mut hub = hub_with(Device::legion_keyboard());
    let description = &mut hub.hub.as_mut().expect("a hub").description;
    description[3] |= 0b10 << 5;
    description[5] = 200;
    let mut pc = pc_with(hub);
    pc.run_to_prompt();
    let told = |order: &Order| matches!(order, Order::SayItIsHub { think_time: 2, .. });
    assert_eq!(pc.controller().orders_like(told).len(), 1);
    // The state of a port means nothing before its power is good: 200 times 2 ms (11.11).
    let power = pc.controller().orders_like(|order| {
        matches!(
            order,
            Order::Tell {
                request: [0x23, 3, 8, ..],
                ..
            }
        )
    });
    let looks = pc.controller().orders_like(|order| {
        matches!(
            order,
            Order::Ask {
                request: [0xa3, ..],
                ..
            }
        )
    });
    assert!(looks[0].0 > power[3].0 + 400, "{looks:?}");
    assert_types(&mut pc, &[2, 1], A, "a");

    // A hub of 12 Mb/s translates nothing, so it has no such time (xHCI, 6.2.2).
    let mut slow = Device::hub(Speed::Full, vec![Some(Device::slow_keyboard())]);
    slow.hub.as_mut().expect("a hub").description[3] |= 0b10 << 5;
    let mut pc = pc_with(slow);
    pc.run_to_prompt();
    let told = |order: &Order| matches!(order, Order::SayItIsHub { think_time: 0, .. });
    assert_eq!(pc.controller().orders_like(told).len(), 1);
    assert_types(&mut pc, &[2, 1], A, "a");
}

#[test]
fn the_address_of_a_device_names_the_hubs_and_the_one_that_translates() {
    // Port 3 of a fast hub: a hub of 12 Mb/s, with a slow keyboard in its port 2.
    let old_hub = Device::hub(Speed::Full, vec![None, Some(Device::slow_keyboard())]);
    let mut devices = vec![None; 20];
    devices[0] = Some(Device::legion_keyboard());
    devices[1] = Some(Device::new(Speed::High, (1, 2), 64, &[played_usb::STICK]));
    devices[2] = Some(old_hub);
    devices[19] = Some(Device::legion_keyboard());
    let mut pc = pc_with(Device::hub(Speed::High, devices));
    pc.run_to_finish();
    let hub = pc.controller().device_behind(&[2]);
    assert!(hub.told.contains(&[0x23, 3, 8, 0, 20, 0, 0, 0]));

    let told = hubs_told(&mut pc);
    let number = |route: u32| {
        let translator = told.iter().find(|hubs| hubs.route == route);
        translator
            .unwrap_or_else(|| panic!("nothing behind {route:x}"))
            .translator
    };
    let fast_hub = number(1).expect("it is slower than its hub").device;
    let through = |port| {
        Some(Translator {
            device: fast_hub,
            port,
        })
    };
    assert_eq!(number(0), None);
    assert_eq!(number(1), through(1));
    assert_eq!(number(2), None, "a fast device needs no translator");
    assert_eq!(number(3), through(3));
    // Behind both hubs the fast one translates, at its port, and the nearer hub is the lower digit.
    assert_eq!(number(0x23), through(3));
    // There is no digit above 15 for a port, but the translator is told the real one.
    assert_eq!(number(0xf), through(20));
    for path in [&[2, 1][..], &[2, 3, 2], &[2, 20]] {
        assert_types(&mut pc, path, A, "a");
    }
}

#[test]
fn five_hubs_in_a_row_work_and_a_sixth_is_left_alone() {
    let mut pc = pc_with(hubs_in_a_row(5));
    pc.run_to_finish();
    assert_types(&mut pc, &[2, 1, 1, 1, 1, 1], A, "a");

    let mut pc = pc_with(hubs_in_a_row(6)).with_screen(1280, 800);
    pc.run_to_finish();
    let sixth = pc.controller().device_behind(&[2, 1, 1, 1, 1, 1]);
    assert!(sixth.told.is_empty(), "{:?}", sixth.told);
    let words = pc.read().words.join("\n");
    let row = words
        .lines()
        .skip_while(|row| row.trim() != "1-2.1.1.1.1.1")
        .nth(1);
    let row = row.expect("its name has a row of its own");
    assert!(row.ends_with("9.0.0               No keyboard"), "{row}");
    assert_types(&mut pc, &[6], B, "b");
}

#[test]
fn a_hub_with_no_ports_and_one_with_255() {
    let mut pc = pc_with(Device::hub(Speed::High, vec![])).with_screen(1280, 800);
    pc.run_to_finish();
    let words = pc.read().words.join("\n");
    assert!(words.contains("A hub with 0 ports"), "{words}");
    assert_types(&mut pc, &[6], B, "b");

    let mut devices = vec![None; 255];
    devices[254] = Some(Device::slow_keyboard());
    let mut pc = pc_with(Device::hub(Speed::High, devices));
    pc.run_to_finish();
    assert_types(&mut pc, &[2, 255], A, "a");
    let now = pc.now;
    let another = Device::legion_keyboard();
    pc.controller().plug_into_hub(&[2, 128], &another, now);
    pc.run_for(LIMIT);
    assert_types(&mut pc, &[2, 128], B, "b");
}

#[test]
fn a_hub_and_what_is_behind_it_come_and_go_while_minos_runs() {
    let mut pc = pc_with(hub_with(Device::legion_keyboard()));
    // The slowest a hub may tell its news (table 11-12).
    pc.controller().hub_behind(&[2]).reports_every = 255;
    pc.run_to_prompt();
    assert_types(&mut pc, &[2, 1], A, "a");
    let first = pc.controller().numbers_held().len();
    for port in [1, 4, 3, 1] {
        let keyboard = pc.controller().pull_out_of_hub(&[2, 1]);
        pc.run_for(300);
        assert_types(&mut pc, &[6], B, "b");
        assert_eq!(pc.controller().numbers_held().len(), first - 1);
        let now = pc.now;
        pc.controller().plug_into_hub(&[2, port], &keyboard, now);
        pc.run_for(LIMIT);
        assert_types(&mut pc, &[2, port], A, "a");
        if port != 1 {
            let keyboard = pc.controller().pull_out_of_hub(&[2, port]);
            let now = pc.now;
            pc.controller().plug_into_hub(&[2, 1], &keyboard, now);
            pc.run_for(LIMIT);
        }
    }
    let hub = pc.controller().pull_out(2);
    pc.run_for(100);
    assert_eq!(pc.controller().numbers_held().len(), first - 2);
    assert_types(&mut pc, &[6], B, "b");
    let now = pc.now;
    pc.controller().plug_in(5, &hub, now);
    pc.run_for(LIMIT);
    assert_types(&mut pc, &[5, 1], A, "a");
}

#[test]
fn keys_held_behind_a_hub_come_up_when_it_is_pulled_out() {
    for pulled in [&[2][..], &[2, 1], &[2, 1, 1]] {
        let inner = hub_with(Device::legion_keyboard());
        let mut pc = pc_with(hub_with(inner));
        pc.run_to_prompt();
        // Shift and the a key.
        let held = report(2, &[A]);
        pc.controller().send_behind(&[2, 1, 1], &held);
        pc.run_for(1000);
        assert!(pc.typed.len() > 5, "{:?} did not repeat", pc.typed);
        if pulled.len() == 1 {
            pc.controller().pull_out(2);
        } else {
            pc.controller().pull_out_of_hub(pulled);
        }
        // The news of the outer hub may take a moment.
        pc.run_for(100);
        pc.typed.clear();
        pc.run_for(1000);
        assert_eq!(pc.typed, "");
        assert_types(&mut pc, &[6], B, "b");
    }
}

#[test]
fn a_hundred_times_in_and_out_need_no_more_places() {
    let mut pc = pc_with(hub_with(hub_with(Device::legion_keyboard())));
    pc.run_to_prompt();
    let mut highest = 0;
    for round in 0..100 {
        let now = pc.now;
        if round % 2 == 0 {
            let hub = pc.controller().pull_out(2);
            pc.controller().plug_in(2, &hub, now + 50);
        } else {
            let hub = pc.controller().pull_out_of_hub(&[2, 1]);
            pc.run_for(100);
            pc.controller().plug_into_hub(&[2, 1], &hub, now + 100);
        }
        pc.run_for(LIMIT);
        assert_types(&mut pc, &[2, 1, 1], A, "a");
        assert_eq!(pc.controller().numbers_held().len(), 4);
        for (_, order) in &pc.controller().orders {
            if let Order::GiveAddress { place, .. } = order {
                highest = highest.max(place.0);
            }
        }
    }
    // Two hubs and two keyboards, and at most as many again that have not been let go of yet.
    assert!(highest < 8, "place {highest} was used");
}

#[test]
fn a_device_or_a_hub_pulled_out_at_every_single_step() {
    // Two hubs in a row with a slow keyboard behind them, and a keyboard straight on the PC.
    let build = || {
        let hubs = hub_with(hub_with(Device::slow_keyboard()));
        let ports = vec![Port::with(Device::legion_keyboard()), Port::with(hubs)];
        pc_of(Controller::new(ports))
    };
    let mut whole = build();
    whole.run_to_prompt();
    whole.run_for(500);
    let steps = whole.controller().orders.len();
    let is_first = |order: &Order| matches!(order, Order::GiveAddress { port: 2, .. });
    let first = whole.controller().orders_like(is_first)[0].1;
    let orders = &whole.controller().orders;
    let begin = orders.iter().position(|(_, order)| *order == first);
    let begin = begin.expect("it was given") - 5;
    assert!(steps - begin > 60, "only {steps} orders, the first {begin}");

    for pulled in [&[2][..], &[2, 1], &[2, 1, 1]] {
        for step in begin..=steps {
            let mut pc = build();
            while pc.controller().orders.len() < step {
                pc.look();
            }
            // Behind a hub nothing can be pulled out before the hub is there, but it can be missing.
            let device = if pulled.len() == 1 {
                pc.controller().pull_out(2)
            } else {
                pc.controller().pull_out_of_hub(pulled)
            };
            // From here on in bigger steps, for this runs some hundred times.
            pc.round = 5;
            pc.run_for(1000);
            pc.typed.clear();
            pc.controller().send(1, &report(0, &[B]));
            pc.run_for(20);
            pc.controller().send(1, &report(0, &[]));
            pc.run_for(20);
            assert_eq!(pc.typed, "b", "{pulled:?} pulled out at step {step}");

            let now = pc.now;
            if pulled.len() == 1 {
                pc.controller().plug_in(2, &device, now);
            } else {
                pc.controller().plug_into_hub(pulled, &device, now);
            }
            pc.run_for(LIMIT);
            let numbers = pc.controller().numbers_held().len();
            assert_eq!(numbers, 4, "{pulled:?} pulled out at step {step}");
            assert_types(&mut pc, &[2, 1, 1], A, "a");
        }
    }
}

#[test]
fn a_device_that_fails_behind_a_hub_does_not_disturb_the_others_there() {
    // Two at once, and one of them breaks off at each of its steps in turn. The played PC stops the
    // test if two of them ever listen to the same address.
    let hub = || {
        let mouse = Device::mouse();
        Device::hub(
            Speed::High,
            vec![Some(mouse), Some(Device::slow_keyboard())],
        )
    };
    for step in 0..6 {
        let mut controller = controller_with(&[(2, hub()), (6, Device::legion_keyboard())]);
        let first = std::cell::Cell::new(None);
        let count = std::cell::Cell::new(0);
        controller.goes_wrong(usize::MAX, Wrong::Code(4), move |order| {
            match order {
                Order::GiveAddress { place, hubs, .. } => {
                    let is_first = hubs.route == 1;
                    if is_first || first.get() == Some(*place) {
                        first.set(is_first.then_some(*place));
                    }
                    count.set(0);
                }
                Order::Ask { .. } | Order::SetMessageSize { .. } | Order::Tell { .. } => {}
                _ => return false,
            }
            let (Order::GiveAddress { place, .. }
            | Order::Ask { place, .. }
            | Order::SetMessageSize { place, .. }
            | Order::Tell { place, .. }) = order
            else {
                return false;
            };
            let is_it = first.get() == Some(*place) && count.get() == step;
            if first.get() == Some(*place) {
                count.set(count.get() + 1);
            }
            is_it
        });
        let mut pc = pc_of(controller);
        pc.run_to_finish();
        assert_types(&mut pc, &[2, 2], A, "a");
        assert_types(&mut pc, &[6], B, "b");
        let tries = hubs_told(&mut pc)
            .iter()
            .filter(|hubs| hubs.route == 1)
            .count();
        assert_eq!(tries, if step < 5 { 3 } else { 1 }, "step {step}");
    }
}

#[test]
fn a_message_that_broke_on_the_way_is_forgotten_by_the_hub_too() {
    let mut controller = controller_with(&[(2, hub_with(Device::slow_keyboard()))]);
    controller.goes_wrong(
        1,
        Wrong::Code(4),
        |order| matches!(order, Order::GiveAddress { hubs, .. } if hubs.route != 0),
    );
    // And one that breaks off when the lights are set, where the try goes on.
    controller.goes_wrong(1, Wrong::Code(4), |order| is_request(order, 9));
    let mut pc = pc_of(controller);
    pc.run_to_prompt();
    pc.run_for(500);
    assert_types(&mut pc, &[2, 1], A, "a");
    let told: Vec<bool> = pc
        .controller()
        .orders_like(|order| matches!(order, Order::ForgetMessage { .. }))
        .iter()
        .map(|(_, order)| {
            matches!(
                order,
                Order::ForgetMessage {
                    from_device: true,
                    ..
                }
            )
        })
        .collect();
    assert_eq!(
        told,
        [true, false, true, false],
        "both ways, each time (11.17.5)"
    );

    // A refusal is a message that came through whole.
    let mut controller = controller_with(&[(2, hub_with(Device::slow_keyboard()))]);
    controller.goes_wrong(1, Wrong::Code(6), |order| is_request(order, 9));
    let mut pc = pc_of(controller);
    pc.run_to_prompt();
    assert_types(&mut pc, &[2, 1], A, "a");
    let told = |order: &Order| matches!(order, Order::ForgetMessage { .. });
    assert_eq!(pc.controller().orders_like(told), []);
}

#[test]
fn descriptions_of_ports_that_make_no_sense() {
    let good = [9, 0x29, 4, 0x09, 0, 50, 100, 0, 0xff];
    let mut cases: Vec<Vec<u8>> = (0..7).map(|length| good[..length].to_vec()).collect();
    cases.push([&[9, 0x2a], &good[2..]].concat());
    cases.push([&[6], &good[1..]].concat());
    for bytes in cases {
        let mut controller = controller_with(&[
            (2, hub_with(Device::legion_keyboard())),
            (6, Device::legion_keyboard()),
        ]);
        let label = format!("{bytes:?}");
        controller.goes_wrong(
            usize::MAX,
            Wrong::Says(bytes),
            |order| matches!(order, Order::Ask { request, .. } if request[3] == 0x29),
        );
        let mut pc = pc_of(controller).with_screen(1280, 800);
        pc.run_to_finish();
        let words = pc.read().words.join("\n");
        let has_row = words.contains("asking for its ports: an answer that makes no sense.");
        assert!(has_row, "{label}: {words}");
        assert_types(&mut pc, &[6], B, "b");
    }
    // The lists behind the fixed part may be missing.
    let mut hub = hub_with(Device::legion_keyboard());
    hub.hub.as_mut().expect("a hub").description.truncate(7);
    let mut pc = pc_with(hub);
    pc.run_to_prompt();
    assert_types(&mut pc, &[2, 1], A, "a");
}

/// Whether an order asks a hub for the state of a port.
fn asks_for_state(order: &Order) -> bool {
    matches!(
        order,
        Order::Ask {
            request: [0xa3, ..],
            ..
        }
    )
}

#[test]
fn a_hub_that_goes_wrong_now_and_then_is_asked_again() {
    for wrong in [
        Wrong::Code(6),
        Wrong::Code(4),
        Wrong::Says(vec![1, 1]),
        Wrong::Says(vec![]),
    ] {
        let mut controller = controller_with(&[(2, hub_with(Device::legion_keyboard()))]);
        controller.goes_wrong(3, wrong, asks_for_state);
        let mut pc = pc_of(controller);
        pc.run_to_prompt();
        pc.run_for(500);
        assert_types(&mut pc, &[2, 1], A, "a");
        assert_eq!(hubs_told(&mut pc).len(), 2, "nothing was begun anew");
    }
}

#[test]
fn a_hub_that_only_goes_wrong_is_tried_three_times_and_holds_nobody_up() {
    for wrong in [
        Wrong::Code(6),
        Wrong::Code(4),
        Wrong::Silence,
        Wrong::Says(vec![1]),
    ] {
        let mut controller = controller_with(&[
            (2, hub_with(Device::legion_keyboard())),
            (6, Device::legion_keyboard()),
        ]);
        controller.goes_wrong(usize::MAX, wrong, asks_for_state);
        let mut pc = pc_of(controller);
        pc.run_to_finish();
        pc.run_for(5000);
        assert_types(&mut pc, &[6], B, "b");
        assert_eq!(hubs_told(&mut pc).len(), 3);
        assert_eq!(pc.controller().numbers_held().len(), 1);
        let asked = pc.controller().orders_like(asks_for_state).len();
        assert!(asked <= 3 * 4, "asked {asked} times");
    }
}

#[test]
fn a_hub_that_falls_silent_once_is_begun_anew() {
    let mut controller = controller_with(&[(2, hub_with(Device::legion_keyboard()))]);
    let count = std::cell::Cell::new(0);
    // While its keyboard is in use already.
    controller.goes_wrong(1, Wrong::Silence, move |order| {
        count.set(count.get() + usize::from(asks_for_state(order)));
        count.get() == 12
    });
    let mut pc = pc_of(controller);
    pc.run_to_prompt();
    assert_types(&mut pc, &[2, 1], A, "a");
    for port in [2, 3, 4, 2, 3, 4] {
        let now = pc.now;
        pc.controller()
            .plug_into_hub(&[2, port], &Device::mouse(), now);
        pc.run_for(300);
        if hubs_told(&mut pc)
            .iter()
            .filter(|hubs| hubs.route == 0)
            .count()
            == 2
        {
            break;
        }
        pc.controller().pull_out_of_hub(&[2, port]);
        pc.run_for(300);
    }
    pc.run_for(2 * LIMIT);
    let hubs = hubs_told(&mut pc);
    assert_eq!(hubs.iter().filter(|hubs| hubs.route == 0).count(), 2);
    assert_types(&mut pc, &[2, 1], A, "a");
}

#[test]
fn a_port_whose_reset_never_ends_holds_nobody_up() {
    let two = vec![Some(Device::slow_keyboard()), None];
    let mut pc = pc_with(Device::hub(Speed::High, two)).with_screen(1280, 800);
    pc.controller().hub_behind(&[2]).reset_takes = None;
    let ready = pc.run_to_prompt();
    assert!(ready <= LIMIT, "the prompt came after {ready} ms");
    pc.run_to_finish();
    assert_types(&mut pc, &[6], B, "b");
    let words = pc.read().words.join("\n");
    // Its state in the form of a controller's port: a device, being reset, with power, 1.5 Mb/s
    // (xHCI, table 5-27).
    assert!(words.contains("Failed, port 00000a11"), "{words}");
}

#[test]
fn a_port_the_hub_switches_off_by_itself_is_begun_anew() {
    let mut pc = pc_with(hub_with(Device::slow_keyboard()));
    pc.run_to_prompt();
    pc.controller().send_behind(&[2, 1], &report(0, &[A]));
    pc.run_for(1000);
    // Another device could not listen to the same address as before, so this one must be let go of.
    pc.controller().hub_behind(&[2]).switches_off(1);
    pc.run_for(100);
    pc.typed.clear();
    pc.run_for(LIMIT);
    assert_eq!(pc.typed, "");
    assert_types(&mut pc, &[2, 1], A, "a");

    pc.controller().hub_behind(&[2]).draws_too_much(1);
    pc.run_for(500);
    pc.controller().hub_behind(&[2]).draws_no_more(1);
    pc.run_for(LIMIT);
    assert_types(&mut pc, &[2, 1], A, "a");
}

#[test]
fn a_hub_whose_news_stopped_is_heard_again() {
    let mut pc = pc_with(hub_with(Device::legion_keyboard()));
    pc.run_to_prompt();
    pc.controller().stop_reading(2, 4);
    pc.run_for(100);
    let now = pc.now;
    let another = Device::slow_keyboard();
    pc.controller().plug_into_hub(&[2, 2], &another, now);
    pc.run_for(LIMIT);
    assert_types(&mut pc, &[2, 2], B, "b");
    assert_types(&mut pc, &[2, 1], A, "a");
}

#[test]
fn many_devices_behind_hubs_are_all_ready_in_time() {
    let four = |device: Device| Device::hub(Speed::High, vec![Some(device); 4]);
    let hubs = four(four(Device::slow_keyboard()));
    let mut pc = pc_of(Controller::new(vec![Port::with(hubs)]));
    pc.run_to_finish();
    for outer in 1..=4 {
        for inner in 1..=4 {
            assert_types(&mut pc, &[1, outer, inner], A, "a");
        }
    }
}

#[test]
fn the_steps_of_a_hub_have_words_of_their_own() {
    let mut pc = pc_of(controller_with(&[(
        2,
        Device::hub(Speed::High, vec![None]),
    )]));
    pc.run_to_finish();
    let words = pc.step_words();
    let of_hub: Vec<&str> = words
        .iter()
        .filter_map(|step| step.strip_prefix("Port 1-2: "))
        .collect();
    // From where a hub's steps are no longer those of a keyboard, in the words of screens.md.
    let parts = of_hub
        .iter()
        .position(|step| *step == "asking for its parts");
    assert_eq!(
        of_hub[parts.expect("it was asked for them") + 1..],
        [
            "choosing its setup",
            "asking for its ports",
            "switching its ports on"
        ]
    );
}

#[test]
fn what_is_no_keyboard_makes_room_before_a_hub_does() {
    let mut devices: Vec<(u8, Device)> = (1..=15)
        .map(|port| {
            (
                port,
                Device::new(Speed::High, (1, 2), 64, &[played_usb::STICK]),
            )
        })
        .collect();
    devices.push((16, Device::hub(Speed::High, vec![None])));
    let mut pc = pc_of(controller_with(&devices)).with_screen(1280, 800);
    pc.run_to_finish();
    let words = pc.read().words.join("\n");
    assert!(words.contains("more devices are left out."), "{words}");
    assert!(words.contains("A hub with 1 port"), "{words}");
}
