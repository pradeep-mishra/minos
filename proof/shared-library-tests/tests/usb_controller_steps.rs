//! The steps of a USB controller, against played ones: from the firmware's hands to running, the
//! order in which devices are tried, when the prompt may come, and controllers that are slow,
//! silent or broken. The times are those of the design, "Time limits".

mod played_usb;

use played_usb::{
    Controller, Device, KEYBOARD, Pc, Port, Ps2, Wrong, controller_with, is_request, legion, report,
};
use shared::usb::{Answer, Message, News, NotPossible, Order, Speed, entries::PortState};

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

/// A controller with one keyboard, like the Legion's typing one, in port 1.
fn with_keyboard() -> Controller {
    Controller::new(vec![Port::with(Device::legion_keyboard()), Port::empty()])
}

/// When an order was given first.
fn first_time(controller: &Controller, which: impl Fn(&Order) -> bool) -> Option<u64> {
    controller.orders_like(which).first().map(|(time, _)| *time)
}

/// The rows of the test copy about the first controller, once minos has finished, without the
/// empty cells before them.
fn rows_of_controller(controller: Controller) -> Vec<String> {
    let mut pc = Pc::new(vec![controller], PS2).with_screen(1280, 800);
    pc.run_to_finish();
    pc.read()
        .words
        .iter()
        .skip_while(|row| !row.contains("Controller 1"))
        .take_while(|row| !row.contains("Memory guard"))
        .map(|row| row.trim_start().to_owned())
        .collect()
}

/// What those rows say after the controller failed. The raw values are the played ones.
fn failed_rows(what: &str, raw: &str) -> [String; 3] {
    [
        "> Controller 1 00:14.0  8086:7a60  Failed".to_owned(),
        what.to_owned(),
        raw.to_owned(),
    ]
}

#[test]
fn the_firmware_is_asked_first_and_then_overruled() {
    // It never lets go: after 1 second minos takes the controller by force (4.22.1).
    let mut controller = with_keyboard();
    controller.lets_go_after = None;
    let mut pc = Pc::new(vec![controller], PS2);
    pc.run_for(3000);
    let asked = first_time(&pc.controllers[0], |order| {
        matches!(order, Order::AskFirmwareToLetGo)
    });
    let taken = first_time(&pc.controllers[0], |order| matches!(order, Order::Take));
    let time = taken.unwrap() - asked.unwrap();
    assert!((1000..1010).contains(&time), "taken after {time} ms");
    assert_eq!(type_a(&mut pc, 1), "a");

    // A controller the firmware does not hold is taken at once.
    let mut controller = with_keyboard();
    controller.lets_go_after = Some(0);
    let mut pc = Pc::new(vec![controller], PS2);
    pc.run_for(5);
    assert!(first_time(&pc.controllers[0], |order| matches!(order, Order::Take)).is_some());
}

#[test]
fn a_controller_is_left_alone_until_it_is_ready() {
    // The played controller stops the test at any order before it is ready (4.2).
    let mut slow = with_keyboard();
    slow.ready_after = Some(900);
    let mut pc = Pc::new(vec![slow], PS2);
    pc.run_for(3000);
    assert_eq!(type_a(&mut pc, 1), "a");

    let mut never = with_keyboard();
    never.ready_after = None;
    assert_eq!(
        rows_of_controller(never),
        failed_rows(
            "waiting until it is ready: no answer in time.",
            "command 00000001, status 00000800, PCI 0006 0010"
        )
    );

    let mut never_again = with_keyboard();
    never_again.ready_after_reset = None;
    assert_eq!(
        rows_of_controller(never_again),
        failed_rows(
            "waiting until it is ready: no answer in time.",
            "command 00000000, status 00000801, PCI 0006 0010"
        )
    );
}

#[test]
fn a_controller_that_does_not_stop_loses_its_way_to_memory() {
    let mut slow = with_keyboard();
    slow.stops_after = Some(90);
    let mut pc = Pc::new(vec![slow], PS2);
    pc.run_to_prompt();
    assert_eq!(type_a(&mut pc, 1), "a");

    // The played PC checks that all have stopped or are cut off before the guards are touched.
    let mut never = with_keyboard();
    never.stops_after = None;
    let mut pc = Pc::new(vec![never, with_keyboard()], Ps2::Silent);
    pc.run_to_prompt();
    let orders = &pc.controllers[0];
    let stop = first_time(orders, |order| matches!(order, Order::Stop)).unwrap();
    let cut_off = first_time(orders, |order| matches!(order, Order::CutOff)).unwrap();
    assert!((100..110).contains(&(cut_off - stop)));
    assert_eq!(pc.minos.opening_message(), Some(Message::ControllerFailed));
    pc.controllers[1].send(1, &report(0, &[4]));
    pc.run_for(10);
    assert_eq!(pc.typed, "a", "the other controller goes on");
}

#[test]
fn nothing_before_the_guards_takes_longer_than_the_two_seconds() {
    // Each step alone stays within its own limit, but all together do not.
    let mut slow = with_keyboard();
    slow.lets_go_after = None;
    slow.ready_after = Some(990);
    slow.stops_after = Some(90);
    let mut pc = Pc::new(vec![slow], PS2);
    pc.run_for(2005);
    assert!(pc.minos.all_have_stopped());
    let cut_off = first_time(&pc.controllers[0], |order| matches!(order, Order::CutOff));
    assert_eq!(cut_off, Some(2000));
}

#[test]
fn a_reset_that_ends_late_and_one_that_never_ends() {
    // The played controller stops the test if anything is written while the reset goes on (5.4.1).
    let mut late = with_keyboard();
    late.reset_takes = Some(4000);
    let mut pc = Pc::new(vec![late], Ps2::Silent);
    assert_eq!(pc.run_to_prompt(), 2000);
    assert_eq!(pc.minos.opening_message(), Some(Message::NoKeyboard));
    pc.run_for(3500);
    assert_eq!(type_a(&mut pc, 1), "a", "it types behind the prompt");

    // Both waits together have 5 seconds.
    let mut too_late = with_keyboard();
    too_late.reset_takes = Some(3000);
    too_late.ready_after_reset = Some(2500);
    assert_eq!(
        rows_of_controller(too_late)[1],
        "waiting until it is ready: no answer in time."
    );

    let mut never = with_keyboard();
    never.reset_takes = None;
    let mut pc = Pc::new(vec![never], PS2);
    pc.run_for(6000);
    let controller = &pc.controllers[0];
    let reset = first_time(controller, |order| matches!(order, Order::Reset)).unwrap();
    let cut_off = first_time(controller, |order| matches!(order, Order::CutOff)).unwrap();
    assert!((5000..5010).contains(&(cut_off - reset)));
    let stops = controller.orders_like(|order| matches!(order, Order::Stop));
    assert_eq!(stops.len(), 1, "it is not told to stop during its reset");
}

#[test]
fn a_controller_that_does_not_answer_or_cannot_be_started() {
    let mut silent = with_keyboard();
    silent.is_silent = true;
    let rows = rows_of_controller(silent);
    assert_eq!(rows[0], "> Controller 1 00:14.0  8086:7a60  Failed");
    assert_eq!(
        rows[1],
        "asking the firmware to let go: the controller does not answer."
    );
    assert_eq!(rows[2], "command ffffffff, status ffffffff, PCI 0006 0010");

    for (why, words) in [
        (NotPossible::Silent, "the controller does not answer"),
        (
            NotPossible::MemoryOutOfReach,
            "it cannot reach all of this PC's memory",
        ),
        (NotPossible::Senseless, "an answer that makes no sense"),
    ] {
        let mut controller = with_keyboard();
        controller.goes_wrong(1, Wrong::NotPossible(why), |order| {
            matches!(order, Order::SetUpAndStart)
        });
        assert_eq!(
            rows_of_controller(controller)[1],
            format!("starting it: {words}.")
        );
    }
}

#[test]
fn a_controller_that_breaks_later_is_stopped_and_its_keys_come_up() {
    let mut pc = Pc::new(vec![with_keyboard()], PS2).with_screen(1280, 800);
    pc.run_to_prompt();
    pc.controller().send(1, &report(0, &[4]));
    pc.run_for(20);
    pc.controller().break_down();
    pc.run_for(1000);
    assert_eq!(pc.typed, "a", "the held key does not repeat any more");
    assert_eq!(pc.minos.opening_message(), Some(Message::KeyboardFailed));
    let last: Vec<_> = pc.controllers[0].orders.iter().rev().take(2).collect();
    assert!(matches!(last[0].1, Order::CutOff) && matches!(last[1].1, Order::Stop));
    let words = pc.read().words.join("\n");
    assert!(words.contains("waiting for its ports: the controller says it is broken."));
    assert!(words.contains("Reading failed: the controller says it is broken."));
    assert!(words.contains("status 00001000"), "its state then: {words}");
}

#[test]
fn all_first_tries_come_before_any_second_and_usb_2_ports_first() {
    let mut stick = Port::with(Device::stick());
    stick.is_usb_3 = true;
    // Both mice are silent when asked what they are.
    let mouse = Device::mouse().that_answers_nothing();
    let controller = Controller::new(vec![
        stick,
        Port::with(mouse.clone()),
        Port::with(Device::legion_keyboard()),
        Port::with(mouse),
    ]);
    let mut pc = Pc::new(vec![controller], Ps2::Silent);
    pc.run_for(8000);
    let tried: Vec<u8> = pc.controllers[0]
        .orders
        .iter()
        .filter_map(|(_, order)| match order {
            Order::AskForDeviceNumber { port } => Some(*port),
            _ => None,
        })
        .collect();
    assert_eq!(tried, [2, 3, 4, 1, 2, 4, 2, 4]);
}

#[test]
fn the_prompt_waits_for_devices_to_come_back_but_not_for_ever() {
    // The only keyboard needs 400 ms after the reset of its controller.
    let mut slow = with_keyboard();
    slow.port(1).comes_back_after = Some(400);
    let mut pc = Pc::new(vec![slow], PS2);
    let prompt = pc.run_to_prompt();
    assert!((400..900).contains(&prompt), "the prompt came at {prompt}");
    assert_eq!(type_a(&mut pc, 1), "a");

    // It never comes back. With a PS/2 keyboard the prompt comes after the 500 ms.
    let mut never = with_keyboard();
    never.port(1).comes_back_after = None;
    let mut pc = Pc::new(vec![never], PS2);
    let prompt = pc.run_to_prompt();
    let started = pc
        .steps
        .iter()
        .find(|(_, step)| step == "Controller 1: waiting for its ports")
        .expect("it waits for its ports")
        .0;
    assert!((500..510).contains(&(prompt - started)));
    assert_eq!(pc.minos.opening_message(), None);
}

#[test]
fn without_a_keyboard_the_ports_must_be_quiet_first() {
    let nothing = || Controller::new(vec![Port::empty(); 4]);
    let mut pc = Pc::new(vec![nothing()], Ps2::Silent);
    let prompt = pc.run_to_prompt();
    let started = pc.steps.last().expect("there were steps").0;
    assert!((300..310).contains(&(prompt - started)));
    assert_eq!(pc.minos.opening_message(), Some(Message::NoKeyboard));

    // A keyboard that shows up in that time still counts.
    let mut pc = Pc::new(vec![nothing()], Ps2::Silent);
    pc.run_for(250);
    pc.controller().plug_in(2, &Device::legion_keyboard(), 250);
    pc.run_to_prompt();
    assert_eq!(pc.minos.opening_message(), None);
    assert_eq!(type_a(&mut pc, 2), "a");

    // A stick and a mouse are no keyboard, and no problem.
    let others = controller_with(&[(1, Device::mouse()), (17, Device::stick())]);
    let mut pc = Pc::new(vec![others], PS2);
    assert!(pc.run_to_prompt() < 1000);
    assert_eq!(pc.minos.opening_message(), None);
}

#[test]
fn a_ps2_keyboard_that_answers_at_once_late_or_never() {
    // Without any USB controller nothing waits.
    let mut pc = Pc::new(vec![], PS2);
    assert!(pc.run_to_prompt() < 5);
    assert_eq!(pc.minos.opening_message(), None);

    let mut pc = Pc::new(vec![], Ps2::Silent);
    let prompt = pc.run_to_prompt();
    assert!((100..110).contains(&prompt), "the prompt came at {prompt}");
    assert_eq!(pc.minos.opening_message(), Some(Message::NoKeyboard));

    // 200 ms is too late for the message. The kernel passes its keys on all the same.
    let mut pc = Pc::new(vec![], Ps2::Answers(200));
    pc.run_to_prompt();
    assert_eq!(pc.minos.opening_message(), Some(Message::NoKeyboard));

    // With a USB keyboard nobody waits for the PS/2 one.
    let mut fast = with_keyboard();
    (fast.reset_takes, fast.ready_after_reset) = (Some(1), Some(1));
    fast.port(1).comes_back_after = Some(1);
    fast.port(1).reset_takes = Some(10);
    let mut pc = Pc::new(vec![fast], Ps2::Silent);
    let prompt = pc.run_to_prompt();
    let asked = pc
        .steps
        .iter()
        .find(|(_, step)| step == "PS/2: asking the keyboard")
        .expect("it is asked")
        .0;
    assert!(prompt - asked < 100);
}

#[test]
fn a_device_that_comes_later_is_taken_once_it_is_steady() {
    let mut pc = Pc::new(vec![with_keyboard()], PS2);
    pc.run_for(5000);
    // While it is pushed in, it makes and loses contact.
    for _ in 0..5 {
        let now = pc.now;
        pc.controller().plug_in(2, &Device::legion_lights(), now);
        pc.run_for(30);
        pc.controller().pull_out(2);
        pc.run_for(10);
    }
    let plugged_in = pc.now;
    pc.controller()
        .plug_in(2, &Device::legion_lights(), plugged_in);
    pc.run_for(1000);
    let resets =
        pc.controllers[0].orders_like(|order| matches!(order, Order::ResetPort { port: 2 }));
    assert_eq!(resets.len(), 1, "it was tried before it was steady");
    assert!((100..110).contains(&(resets[0].0 - plugged_in)));
    assert_eq!(type_a(&mut pc, 2), "a");
    assert_eq!(type_a(&mut pc, 1), "a");
}

#[test]
fn an_order_that_hangs_is_taken_back() {
    // The controller needs 1 second to give it back, and goes on.
    let mut controller = controller_with(&[(1, Device::mouse()), (2, Device::legion_keyboard())]);
    controller.takes_back_after = Some(1000);
    controller.goes_wrong(1, Wrong::Silence, |order| {
        matches!(order, Order::GiveAddress { port: 1, .. })
    });
    let mut pc = Pc::new(vec![controller], Ps2::Silent);
    pc.run_for(4000);
    assert_eq!(type_a(&mut pc, 2), "a");
    let orders = &pc.controllers[0];
    let hung = first_time(orders, |order| {
        matches!(order, Order::GiveAddress { port: 1, .. })
    });
    let taken_back = first_time(orders, |order| matches!(order, Order::TakeBack));
    let time = taken_back.unwrap() - hung.unwrap();
    assert!((500..510).contains(&time), "taken back after {time} ms");
    assert!(
        pc.step_words()
            .contains(&"Controller 1: taking back an order")
    );
    assert_eq!(
        orders
            .orders_like(|order| matches!(order, Order::Reset))
            .len(),
        1
    );
}

/// A controller with a good keyboard in port 2 and, in port 1, a device whose address hangs it so
/// that the order cannot be taken back.
fn that_hangs(times: usize) -> Controller {
    let mut controller = controller_with(&[(1, Device::mouse()), (2, Device::legion_keyboard())]);
    controller.takes_back_after = Some(6000);
    controller.goes_wrong(times, Wrong::Silence, |order| {
        matches!(order, Order::GiveAddress { port: 1, .. })
    });
    controller
}

#[test]
fn a_controller_that_gives_nothing_back_is_reset_once() {
    let mut pc = Pc::new(vec![that_hangs(1)], Ps2::Silent);
    assert_eq!(pc.run_to_prompt(), 2000);
    pc.run_for(6000);
    let resets = pc.controllers[0].orders_like(|order| matches!(order, Order::Reset));
    assert_eq!(resets.len(), 2);
    let taken_back = first_time(&pc.controllers[0], |order| matches!(order, Order::TakeBack));
    assert!(resets[1].0 - taken_back.unwrap() >= 5000);
    // After it the good keyboard comes first and the one that hung last.
    let tried: Vec<_> = pc.controllers[0]
        .orders
        .iter()
        .skip_while(|(time, _)| *time < resets[1].0)
        .filter_map(|(_, order)| match order {
            Order::AskForDeviceNumber { port } => Some(*port),
            _ => None,
        })
        .collect();
    assert_eq!(tried, [2, 1]);
    assert_eq!(type_a(&mut pc, 2), "a");
}

#[test]
fn a_controller_that_hangs_again_keeps_the_keyboards_it_has() {
    let mut pc = Pc::new(vec![that_hangs(usize::MAX)], Ps2::Silent);
    pc.run_for(20_000);
    let resets = pc.controllers[0].orders_like(|order| matches!(order, Order::Reset));
    assert_eq!(resets.len(), 2, "it is reset only once more");
    assert_eq!(type_a(&mut pc, 2), "a");

    // Without a keyboard there is nothing to keep.
    let mut alone = Controller::new(vec![Port::with(Device::mouse())]);
    alone.takes_back_after = None;
    alone.goes_wrong(usize::MAX, Wrong::Silence, |order| {
        matches!(order, Order::GiveAddress { .. })
    });
    let rows = rows_of_controller(alone);
    assert_eq!(rows[1], "taking back an order: no answer in time.");
}

/// The rows of the test copy about a port, in both of its tables.
fn rows_of_port(pc: &Pc, name: &str) -> Vec<String> {
    let words = pc.read().words;
    let rows = words.iter().map(|row| row.trim_start_matches(['>', ' ']));
    rows.filter(|row| row.starts_with(&format!("{name} ")))
        .map(str::to_owned)
        .collect()
}

#[test]
fn after_the_extra_reset_nothing_untrue_is_said_of_a_keyboard() {
    /// When port 2, with the good keyboard, comes back after the extra reset.
    #[derive(Clone, Copy, Debug, PartialEq)]
    enum Back {
        InTime,
        Late,
        Never,
        AndIsRefused,
    }
    for back in [Back::InTime, Back::Late, Back::Never, Back::AndIsRefused] {
        let mut controller = that_hangs(1);
        controller.port(1).comes_back_after = Some(300);
        let mut pc = Pc::new(vec![controller], Ps2::Silent).with_screen(1280, 800);
        pc.run_for(3000);
        assert_eq!(pc.minos.opening_message(), Some(Message::DeviceFailed));
        assert_eq!(rows_of_port(&pc, "1-2").len(), 2, "it is ready at first");
        match back {
            Back::InTime => {}
            Back::Late => pc.controller().port(2).comes_back_after = Some(1500),
            Back::Never => pc.controller().port(2).comes_back_after = None,
            Back::AndIsRefused => pc.controller().goes_wrong(9, Wrong::Code(4), |order| {
                matches!(order, Order::GiveAddress { port: 2, .. })
            }),
        }
        // While the controller is being reset, the keyboard is not ready.
        let resets = |pc: &Pc| {
            pc.controllers[0]
                .orders_like(|order| matches!(order, Order::Reset))
                .len()
        };
        while resets(&pc) < 2 {
            pc.look();
        }
        let failed = "1-2      0 times    Reading failed: the port did not come back.";
        assert_eq!(rows_of_port(&pc, "1-2")[1], failed, "{back:?}");

        pc.run_to_finish();
        let words = pc.read().words.join("\n");
        let rows = rows_of_port(&pc, "1-2");
        let message = pc.minos.opening_message();
        let count = usize::from(matches!(back, Back::InTime | Back::Late));
        assert!(
            words.contains(&format!("USB keyboards ready: {count}.")),
            "{back:?}: {words}"
        );
        match back {
            Back::InTime | Back::Late => {
                assert_eq!(rows[1], "1-2      no key data has arrived yet", "{back:?}");
                assert_eq!(message, None, "{back:?}");
                assert_eq!(type_a(&mut pc, 2), "a");
            }
            Back::Never => {
                assert_eq!(rows[1], failed);
                assert_eq!(message, Some(Message::KeyboardFailed));
            }
            Back::AndIsRefused => {
                assert!(rows[0].contains("Failed 4, port 00000603"), "{rows:?}");
                assert_eq!(rows.len(), 1);
                assert_eq!(message, Some(Message::DeviceFailed));
            }
        }
    }
}

#[test]
fn the_test_copy_does_not_finish_while_an_order_is_being_taken_back() {
    // The third and last try hangs. The keyboard beside it is ready, until the reset 5 seconds on.
    let mut controller = controller_with(&[(1, Device::mouse()), (2, Device::legion_keyboard())]);
    controller.goes_wrong(2, Wrong::Code(4), |order| {
        matches!(order, Order::GiveAddress { port: 1, .. })
    });
    controller.goes_wrong(1, Wrong::Silence, |order| {
        matches!(order, Order::GiveAddress { port: 1, .. })
    });
    controller.takes_back_after = None;
    let mut pc = Pc::new(vec![controller], Ps2::Silent).with_screen(1280, 800);
    pc.run_for(3000);
    pc.controller().port(2).comes_back_after = None;
    // Nothing is said to be over while it is not.
    let words = pc.read().words.join("\n");
    let step = "> Now          Controller 1: taking back an order";
    assert!(words.contains(step), "{words}");
    pc.run_to_finish();
    let words = pc.read().words.join("\n");
    assert!(words.contains("USB keyboards ready: 0."), "{words}");
}

#[test]
fn a_finished_photo_stays_true_when_the_controller_is_reset_later() {
    // Reading one keyboard goes wrong long after minos has finished, and its repair hangs for ever.
    // The other keyboard, on port 2, was well until the reset.
    for (comes_back, is_refused) in [(true, false), (true, true), (false, false)] {
        let mut controller =
            controller_with(&[(1, Device::legion_lights()), (2, Device::legion_keyboard())]);
        controller.takes_back_after = None;
        controller.goes_wrong(1, Wrong::Silence, |order| {
            matches!(order, Order::ClearKeyChannel { .. })
        });
        let mut pc = Pc::new(vec![controller], Ps2::Silent).with_screen(1280, 800);
        pc.run_to_finish();
        assert_eq!(type_a(&mut pc, 2), "a");
        if !comes_back {
            pc.controller().port(2).comes_back_after = None;
        }
        if is_refused {
            pc.controller().goes_wrong(9, Wrong::Code(4), |order| {
                matches!(order, Order::GiveAddress { port: 2, .. })
            });
        }
        pc.controller().stop_reading(1, 4);
        pc.run_for(1000);
        let row = |pc: &Pc, name| rows_of_port(pc, name)[1].clone();
        let hung = "1-1      0 times    Reading failed: no answer in time.";
        assert_eq!(row(&pc, "1-1"), hung);
        pc.run_for(8000);
        if comes_back && !is_refused {
            assert_eq!(type_a(&mut pc, 2), "a");
            let typed = "1-2      4 times    00 00 04 00 00 00 00 00      a";
            assert_eq!(row(&pc, "1-2"), typed);
        } else {
            let reason = if comes_back {
                "the connection broke"
            } else {
                "the port did not come back"
            };
            let failed = format!("1-2      2 times    Reading failed: {reason}.");
            assert_eq!(row(&pc, "1-2"), failed);
        }
        // The one that hung is made ready again too.
        assert_eq!(type_a(&mut pc, 1), "a");
        let typed = "1-1      2 times    00 00 04 00 00 00 00 00      a";
        assert_eq!(row(&pc, "1-1"), typed);
    }
}

#[test]
fn answers_nobody_waits_for_change_nothing() {
    let mut pc = Pc::new(vec![with_keyboard()], PS2);
    for _ in 0..3000 {
        pc.look();
        let now = pc.now;
        // News about a port, a place and a controller that do not exist.
        let state = PortState(0x0002_0001);
        pc.minos.take_news(1, News::Port { port: 200, state }, now);
        pc.minos.take_news(1, News::Port { port: 0, state }, now);
        let place = shared::usb::Place(63);
        pc.minos.take_news(
            1,
            News::Report {
                place,
                bytes: &[0, 0, 4, 0, 0, 0, 0, 0],
            },
            now,
        );
        pc.minos
            .take_news(1, News::ReadingStopped { place, code: 4 }, now);
        pc.minos.take_answer(0, Answer::Done, now);
        pc.minos.take_answer(9, Answer::Done, now);
        assert_eq!(pc.minos.next_order(9, now), None);
    }
    assert_eq!(pc.typed, "");
    assert_eq!(type_a(&mut pc, 1), "a");
    // Some controllers say things twice.
    pc.minos.take_answer(1, Answer::DeviceNumber(7), pc.now);
    pc.minos.take_answer(1, Answer::Refused(4), pc.now);
    assert_eq!(type_a(&mut pc, 1), "a");
}

#[test]
fn a_device_that_drops_off_again_and_again_ends_nowhere_bad() {
    // One that drops off at each reset is given up after three tries.
    let mut drops_off = with_keyboard();
    drops_off.port(1).drops_off_at_reset = true;
    let mut pc = Pc::new(vec![drops_off], PS2);
    pc.run_for(4000);
    let resets =
        pc.controllers[0].orders_like(|order| matches!(order, Order::ResetPort { port: 1 }));
    assert!(resets.len() <= 3);
    assert_eq!(pc.minos.opening_message(), Some(Message::DeviceFailed));

    // One that is plugged in more often than there are places is made ready each time: a place is
    // used again once the controller has let go of it. The others go on.
    let mut pc = Pc::new(vec![with_keyboard()], PS2);
    pc.run_to_prompt();
    for _ in 0..70 {
        let now = pc.now;
        pc.controller().plug_in(2, &Device::mouse(), now);
        pc.run_for(400);
        pc.controller().pull_out(2);
        pc.run_for(1100);
    }
    assert_eq!(type_a(&mut pc, 1), "a");
    let addresses =
        pc.controllers[0].orders_like(|order| matches!(order, Order::GiveAddress { .. }));
    assert_eq!(addresses.len(), 1 + 70);
}

/// The places devices got, in order.
fn places(controller: &Controller) -> Vec<u8> {
    let place = |(_, order): &(u64, Order)| match order {
        Order::GiveAddress { place, .. } => Some(place.0),
        _ => None,
    };
    controller.orders.iter().filter_map(place).collect()
}

#[test]
fn a_place_is_used_again_only_after_the_controller_let_go_of_it() {
    // However often a keyboard goes out and in, it takes the same place, and so the same memory.
    // The played controller stops the test if a place is used before the old device's number was
    // confirmed to be free.
    let mut pc = Pc::new(vec![with_keyboard()], PS2);
    pc.run_to_prompt();
    for round in 0..100 {
        let device = pc.controller().pull_out(1);
        pc.run_for(50);
        let now = pc.now;
        pc.controller().plug_in(1, &device, now);
        pc.run_for(400);
        assert_eq!(type_a(&mut pc, 1), "a", "round {round}");
    }
    assert_eq!(places(&pc.controllers[0]), [0; 101]);

    // The controller refuses to let go, or never says that it has: that place is lost for good, and
    // the next free one is taken.
    for wrong in [Wrong::Code(11), Wrong::Silence] {
        let mut controller = with_keyboard();
        controller.goes_wrong(2, wrong, |order| matches!(order, Order::GiveBack { .. }));
        let mut pc = Pc::new(vec![controller], PS2);
        pc.run_to_prompt();
        for _ in 0..4 {
            let device = pc.controller().pull_out(1);
            pc.run_for(1000);
            let now = pc.now;
            pc.controller().plug_in(1, &device, now);
            pc.run_for(1000);
            assert_eq!(type_a(&mut pc, 1), "a");
        }
        assert_eq!(places(&pc.controllers[0]), [0, 1, 2, 2, 2]);
    }

    // When every place is lost, nothing further is tried, and what types goes on typing.
    let mut controller = with_keyboard();
    controller.goes_wrong(usize::MAX, Wrong::Code(11), |order| {
        matches!(order, Order::GiveBack { .. })
    });
    let mut pc = Pc::new(vec![controller], PS2);
    pc.run_to_prompt();
    for _ in 0..70 {
        let now = pc.now;
        pc.controller().plug_in(2, &Device::mouse(), now);
        pc.run_for(300);
        pc.controller().pull_out(2);
        pc.run_for(1100);
    }
    assert_eq!(places(&pc.controllers[0]), (0..64).collect::<Vec<u8>>());
    assert_eq!(type_a(&mut pc, 1), "a");
}

#[test]
fn places_are_free_again_after_the_reset_of_their_controller() {
    // The first order to give an address hangs, so nobody confirms that its place is free. It
    // cannot even be taken back: after 5 seconds the controller is reset. Then it holds nothing any
    // more, and the first place is as good as the second.
    let mut pc = Pc::new(vec![that_hangs(1)], Ps2::Silent);
    pc.run_for(9000);
    assert_eq!(type_a(&mut pc, 2), "a");
    assert_eq!(places(&pc.controllers[0]), [0, 0, 1]);
}

#[test]
fn a_usb_3_port_is_reset_only_when_it_got_stuck() {
    for is_stuck in [false, true] {
        let mut controller = Controller::new(vec![Port::with(Device::new(
            Speed::Super,
            (1, 2),
            9,
            &[KEYBOARD],
        ))]);
        controller.port(1).is_stuck = is_stuck;
        let mut pc = Pc::new(vec![controller], Ps2::Silent);
        pc.run_to_prompt();
        let resets =
            pc.controllers[0].orders_like(|order| matches!(order, Order::ResetPort { .. }));
        assert_eq!(!resets.is_empty(), is_stuck);
        assert_eq!(type_a(&mut pc, 1), "a");
    }
}

#[test]
fn a_question_is_forgotten_but_an_order_shows_the_controllers_state() {
    // A device that is silent at its description says nothing about its controller.
    let mut silent = with_keyboard();
    silent.goes_wrong(usize::MAX, Wrong::Silence, |order| is_request(order, 6));
    let mut pc = Pc::new(vec![silent], PS2).with_screen(1280, 800);
    pc.run_to_finish();
    assert!(!pc.read().words.join("\n").contains("command 0"));
    assert!(
        !pc.step_words()
            .contains(&"Controller 1: taking back an order")
    );
}

#[test]
fn a_device_that_fails_and_comes_back_by_itself_has_three_tries_in_all() {
    let mut fails = with_keyboard();
    fails.goes_wrong(usize::MAX, Wrong::Code(4), |order| {
        matches!(order, Order::GiveAddress { port: 1, .. })
    });
    let mut pc = Pc::new(vec![fails], PS2);
    // After each refused address it drops off the bus and is back 200 ms later.
    let mut refused = 0;
    while pc.now < 8000 {
        pc.run_for(1);
        let addresses = pc.controllers[0]
            .orders_like(|order| matches!(order, Order::GiveAddress { .. }))
            .len();
        if addresses > refused {
            refused = addresses;
            pc.run_for(5);
            let device = pc.controller().pull_out(1);
            pc.run_for(200);
            let now = pc.now;
            pc.controller().plug_in(1, &device, now);
        }
    }
    assert_eq!(refused, 3);

    // Pulled out for longer, it may be another one, and counts anew.
    let device = pc.controller().pull_out(1);
    pc.run_for(1500);
    pc.controller().wrong.clear();
    let now = pc.now;
    pc.controller().plug_in(1, &device, now);
    pc.run_for(1000);
    assert_eq!(type_a(&mut pc, 1), "a");
}
