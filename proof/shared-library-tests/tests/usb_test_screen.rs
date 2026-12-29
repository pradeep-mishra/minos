//! The one screen of the USB test copy, in every state the design has a picture of, at both sizes.
//!
//! What is expected was read once from those pictures, with the font maker's own letters, and is
//! kept in `chosen_screens/`: first the words, then the colour of each letter. The played PC behind
//! each screen brings the same devices and the same mishaps about. In the pictures of a guard that
//! stays on, two things follow the written design instead: the row with the state after the try,
//! and `late` behind failures that came after the 2 seconds.

mod played_usb;

use std::{env, fs};

use played_usb::{
    Controller, Device, KEYBOARD, MOUSE, Pc, Port, Ps2, STICK, TABLET, Wrong, controller_with,
    report,
};
use shared::crash_message::{self, CrashCause};
use shared::key_meeting::KeyCodes;
use shared::text_screen::Ink;
use shared::usb::{
    ControllerFacts, GuardFacts, GuardResult, GuardState, Message, Order, PciPlace, PortNumber,
    Ps2News, Speed, Step, StepSubject, UsbDecisions, Way,
};
use shared_library_tests::TestScreen;

/// The two sizes of the pictures. The bigger ones show a PC like the Legion, with a second
/// controller and two memory guards.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Size {
    Small,
    Large,
}

const BOTH: [Size; 2] = [Size::Small, Size::Large];

impl Size {
    fn pixels(self) -> (u32, u32) {
        match self {
            Size::Small => (1280, 800),
            Size::Large => (2560, 1600),
        }
    }
}

/// Where to keep a picture of each screen compared here, if anybody asked for them.
const PICTURE_FOLDER: &str = "MINOS_PICTURE_FOLDER";

/// Compares a screen with its picture.
fn assert_as_chosen(screen: &TestScreen, name: &str, size: Size) {
    let ending = if size == Size::Large {
        "-2560x1600"
    } else {
        ""
    };
    if let Ok(folder) = env::var(PICTURE_FOLDER) {
        screen.save_picture(&format!("{folder}/{name}{ending}.ppm"));
    }
    let reading = screen.read();
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/chosen_screens");
    let file = format!("{folder}/{name}{ending}.txt");
    let chosen = fs::read_to_string(&file).unwrap_or_else(|error| panic!("{file}: {error}"));
    let (words, colours) = chosen.split_once("---\n").expect("words, then colours");
    assert_eq!(reading.words.join("\n"), words.trim_end(), "{name}{ending}");
    assert_eq!(
        reading.colours.join("\n"),
        colours.trim_end(),
        "{name}{ending}, colours"
    );
}

// The devices in the pictures.

fn receiver() -> Device {
    Device::new(Speed::Full, (0x046d, 0xc52b), 8, &[TABLET])
}

fn card_reader() -> Device {
    Device::new(Speed::High, (0x0bda, 0x0129), 64, &[[255, 6, 80]])
}

fn camera() -> Device {
    let kinds = [[14, 1, 1], [14, 2, 1], [254, 1, 1]];
    Device::new(Speed::High, (0x30c9, 0x00ac), 64, &kinds)
}

fn bluetooth() -> Device {
    let kinds = [[224, 1, 1], [224, 1, 1]];
    Device::new(Speed::Full, (0x8087, 0x0033), 64, &kinds)
}

/// The second controller of the bigger pictures, with nothing on it.
fn empty_controller() -> Controller {
    Controller::new(vec![Port::empty(); 4])
}

/// The eight devices of most pictures.
fn eight_devices() -> Vec<(u8, Device)> {
    vec![
        (1, Device::legion_lights()),
        (3, receiver()),
        (4, Device::mouse()),
        (6, Device::legion_keyboard()),
        (9, card_reader()),
        (11, camera()),
        (14, bluetooth()),
        (19, Device::stick()),
    ]
}

/// The state of a guard that is switched on.
const ON: GuardState = GuardState {
    status: 0xc000_0000,
    protects_memory: false,
};

/// The two guards of the Legion. The first is for graphics only.
fn two_guards(second: GuardResult) -> Vec<GuardFacts> {
    let before = if second == GuardResult::Off {
        GuardState {
            status: 0,
            protects_memory: false,
        }
    } else {
        ON
    };
    vec![
        GuardFacts {
            address: 0xfed9_0000,
            before: ON,
            result: GuardResult::GraphicsOnly,
        },
        GuardFacts {
            address: 0xfed9_1000,
            before,
            result: second,
        },
    ]
}

/// The PC of a picture: these controllers, and what the bigger pictures have besides.
fn pc(
    size: Size,
    mut controllers: Vec<Controller>,
    has_second: bool,
    ps2: Ps2,
    guard: GuardResult,
    older: &[ControllerFacts],
) -> Pc {
    let guards = match size {
        Size::Small => Vec::new(),
        Size::Large => {
            if has_second {
                controllers.push(empty_controller());
            }
            two_guards(guard)
        }
    };
    let (width, height) = size.pixels();
    Pc::with_others(controllers, ps2, older, &guards).with_screen(width, height)
}

/// The PC of most pictures.
fn usual_pc(size: Size, controller: Controller) -> Pc {
    pc(
        size,
        vec![controller],
        true,
        Ps2::Answers(1),
        GuardResult::SwitchedOff,
        &[],
    )
}

#[test]
fn from_looking_to_finished_and_after_keys() {
    for size in BOTH {
        let mut pc = usual_pc(size, controller_with(&eight_devices()));
        while pc
            .steps
            .last()
            .is_none_or(|(_, step)| step != "Port 1-6: asking for its parts")
        {
            assert!(pc.now < 5000, "that step never came");
            pc.look();
        }
        assert_as_chosen(pc.test_screen(), "usb-test-copy-looking", size);

        pc.run_to_prompt();
        pc.look();
        assert_as_chosen(pc.test_screen(), "usb-test-copy-listening", size);
        let finished = pc.run_to_finish();
        assert!(finished < 5000, "it took {finished} ms");
        assert_as_chosen(pc.test_screen(), "usb-test-copy-finished", size);

        for _ in 0..3 {
            pc.controller().send(6, &report(0, &[4]));
            pc.run_for(50);
            pc.controller().send(6, &report(0, &[]));
            pc.run_for(50);
        }
        assert_as_chosen(pc.test_screen(), "usb-test-copy-after-keys", size);
        pc.round = 100;
        pc.run_for(5 * 60_000);
        assert_as_chosen(pc.test_screen(), "usb-test-copy-after-keys", size);
    }
}

#[test]
fn keys_of_every_sort() {
    for size in BOTH {
        let devices = [
            (1, Device::legion_lights()),
            (4, Device::mouse()),
            (6, Device::legion_keyboard()),
            (19, Device::stick()),
        ];
        let mut pc = usual_pc(size, controller_with(&devices));
        pc.run_to_finish();
        pc.send_ps2(KeyCodes::extended(0x48));
        pc.send_ps2(KeyCodes::extended(0xc8));
        for _ in 0..6 {
            pc.controller().send(1, &report(0, &[5]));
            pc.controller().send(1, &report(0, &[]));
        }
        // Ctrl and Caps Lock, in the 64 bytes such a keyboard may send. In the picture the key does
        // not stand in the first place.
        let mut long = [0; 64];
        long[0] = 1;
        long[3] = 0x39;
        pc.controller().send(1, &long);
        pc.controller().send(1, &[0; 64]);
        pc.controller().send(6, &report(0, &[5]));
        pc.controller().send(6, &report(0, &[]));
        pc.look();
        pc.controller().pull_out(6);
        pc.run_for(10);
        assert_as_chosen(pc.test_screen(), "usb-test-copy-keys-of-every-sort", size);
    }
}

#[test]
fn devices_that_failed() {
    for size in BOTH {
        let mut devices = eight_devices();
        devices[2] = (4, receiver());
        devices.push((12, Device::mouse()));
        let mut controller = controller_with(&devices);
        for port in &mut controller.ports {
            port.comes_back_after = Some(10);
            port.reset_takes = Some(10);
        }
        controller.port(12).comes_back_after = None;
        controller.goes_wrong(3, Wrong::Code(4), |order| {
            matches!(order, Order::GiveAddress { port: 4, .. })
        });
        // The device in port 6 says what it is, and is silent from then on. A place may belong to
        // another device later.
        let is_place_of_6 = std::cell::Cell::new(None);
        controller.goes_wrong(3, Wrong::Silence, move |order| match order {
            Order::GiveAddress { port, place, .. } => {
                if *port == 6 {
                    is_place_of_6.set(Some(*place));
                } else if is_place_of_6.get() == Some(*place) {
                    is_place_of_6.set(None);
                }
                false
            }
            Order::Ask { place, request } => is_place_of_6.get() == Some(*place) && request[3] == 2,
            _ => false,
        });
        let mut pc = usual_pc(size, controller);
        pc.run_to_finish();
        assert_as_chosen(pc.test_screen(), "usb-test-copy-failed-device", size);
    }
}

#[test]
fn controllers_that_failed() {
    for size in BOTH {
        let mut never_resets = controller_with(&eight_devices());
        never_resets.reset_takes = None;
        let mut only_one = pc(
            size,
            vec![never_resets],
            false,
            Ps2::Silent,
            GuardResult::SwitchedOff,
            &[],
        );
        only_one.run_to_finish();
        assert_as_chosen(
            only_one.test_screen(),
            "usb-test-copy-failed-controller",
            size,
        );

        let devices = [
            (1, Device::legion_lights()),
            (6, Device::legion_keyboard()),
            (11, camera()),
            (14, bluetooth()),
            (19, Device::stick()),
        ];
        let mut never_starts = empty_controller();
        never_starts.starts_after = None;
        let mut one_of_two = pc(
            size,
            vec![controller_with(&devices), never_starts],
            false,
            Ps2::Answers(1),
            GuardResult::SwitchedOff,
            &[],
        );
        one_of_two.run_to_finish();
        assert_as_chosen(
            one_of_two.test_screen(),
            "usb-test-copy-one-failed-controller",
            size,
        );
    }
}

#[test]
fn a_guard_that_stays_on_and_a_controller_that_answers_nothing() {
    for size in BOTH {
        let devices = [
            (1, Device::legion_lights()),
            (6, Device::legion_keyboard()),
            (11, camera()),
        ];
        let mut controller = controller_with(&devices);
        controller.goes_wrong(usize::MAX, Wrong::Silence, |order| {
            matches!(order, Order::AskForDeviceNumber { .. })
        });
        let (width, height) = size.pixels();
        let guards = two_guards(GuardResult::StillOn(ON));
        let mut pc =
            Pc::with_others(vec![controller], Ps2::Silent, &[], &guards).with_screen(width, height);
        pc.run_to_finish();
        assert_as_chosen(pc.test_screen(), "usb-test-copy-guard-on", size);
    }
}

#[test]
fn nothing_attached_and_no_controller() {
    for size in BOTH {
        let mut nothing = pc(
            size,
            vec![controller_with(&[])],
            false,
            Ps2::Answers(1),
            GuardResult::Off,
            &[],
        );
        nothing.run_to_finish();
        assert_as_chosen(
            nothing.test_screen(),
            "usb-test-copy-nothing-attached",
            size,
        );

        let older = ControllerFacts {
            place: PciPlace {
                bus: 0,
                slot: 0x1d,
                function: 7,
            },
            maker: 0x8086,
            device: 0x293a,
            is_usb_3: false,
        };
        let (width, height) = size.pixels();
        let mut none =
            Pc::with_others(vec![], Ps2::Answers(1), &[older], &[]).with_screen(width, height);
        none.run_to_finish();
        assert_as_chosen(none.test_screen(), "usb-test-copy-no-controller", size);
    }
}

#[test]
fn late_devices_and_one_not_reached() {
    for size in BOTH {
        let devices = [
            (1, Device::legion_lights()),
            (3, receiver()),
            (11, camera()),
        ];
        let mut controller = controller_with(&devices);
        // Two come back late, one of them only just before the 30 seconds are over.
        controller.port(1).comes_back_after = Some(2100);
        controller.port(3).comes_back_after = Some(29_870);
        let older = ControllerFacts {
            place: PciPlace {
                bus: 0,
                slot: 0x1d,
                function: 0,
            },
            maker: 0x8086,
            device: 0x7a26,
            is_usb_3: false,
        };
        let mut pc = pc(
            size,
            vec![controller],
            false,
            Ps2::Silent,
            GuardResult::Off,
            &[older],
        );
        // One is pulled out and plugged in again all the time, so that minos never finishes before.
        pc.run_for(300);
        while pc.now < 28_500 {
            let now = pc.now;
            pc.controller().plug_in(6, &Device::legion_keyboard(), now);
            pc.run_for(1500);
            pc.controller().pull_out(6);
            pc.run_for(300);
        }
        let now = pc.now;
        pc.controller().plug_in(6, &Device::legion_keyboard(), now);
        assert_eq!(pc.run_to_finish(), 30_000);
        assert_as_chosen(pc.test_screen(), "usb-test-copy-late-and-not-reached", size);
    }
}

#[test]
fn more_devices_than_fit() {
    for size in BOTH {
        let mut devices = vec![
            (1, Device::legion_lights()),
            (2, bluetooth()),
            (3, receiver()),
            (4, receiver()),
            (5, card_reader()),
            (6, Device::legion_keyboard()),
            (7, bluetooth()),
            (8, camera()),
            (9, card_reader()),
            (10, Device::mouse()),
            (11, bluetooth()),
            (12, camera()),
            (13, card_reader()),
            (14, Device::mouse()),
        ];
        if size == Size::Large {
            devices.extend((15..=24).map(|port| (port, card_reader())));
        }
        let mut first = controller_with(&devices);
        first.goes_wrong(3, Wrong::Code(4), |order| {
            matches!(order, Order::GiveAddress { port: 4, .. })
        });
        let mut controllers = vec![first];
        if size == Size::Large {
            controllers.push(Controller::new(vec![Port::with(card_reader()); 4]));
        }
        let mut pc = pc(
            size,
            controllers,
            false,
            Ps2::Answers(1),
            GuardResult::SwitchedOff,
            &[],
        );
        pc.run_to_finish();
        assert_as_chosen(pc.test_screen(), "usb-test-copy-more-than-fits", size);
    }
}

#[test]
fn hubs_and_the_keyboards_behind_them() {
    for size in BOTH {
        let first = Device::new(Speed::Full, (0x046a, 0x0023), 8, &[KEYBOARD]);
        let second = Device::new(Speed::Full, (0x413c, 0x2113), 8, &[KEYBOARD, TABLET]);
        let mut inner = Device::hub(Speed::High, vec![Some(second), None, None, None]);
        // Its maker's number for it: the third byte from there on is the lower half.
        inner.description[10] = 0x08;
        let outer = Device::hub(Speed::High, vec![Some(first), None, Some(inner), None]);
        let devices = [
            (1, Device::legion_lights()),
            (2, outer),
            (6, Device::legion_keyboard()),
            (11, camera()),
            (19, Device::stick()),
        ];
        let mut pc = usual_pc(size, controller_with(&devices));
        pc.run_to_finish();
        pc.controller().send_behind(&[2, 1], &report(0, &[4]));
        pc.controller().send_behind(&[2, 1], &report(0, &[]));
        pc.look();
        assert_as_chosen(pc.test_screen(), "usb-test-copy-hubs", size);
    }
}

#[test]
fn a_crash_names_the_usb_step_it_happened_at() {
    for size in BOTH {
        let (width, height) = size.pixels();
        let test = TestScreen::new(width, height);
        let step = Step {
            subject: StepSubject::Port(PortNumber {
                controller: 1,
                way: Way::to_port(6),
            }),
            words: "opening its key channel",
        };
        let cause = CrashCause::BadMemory {
            address: 0x0dea_dbee_f000,
        };
        crash_message::show(test.picture(), cause, Some(step));
        assert_as_chosen(&test, "crashed-usb-test-copy", size);
    }
}

#[test]
fn a_keyboard_and_a_stick_in_one_device_fit_on_the_smallest_screen() {
    let many = [KEYBOARD, MOUSE, STICK, TABLET, [255, 255, 255], [14, 1, 1]];
    let device = Device::new(Speed::Full, (1, 2), 8, &many);
    let mut pc = Pc::new(vec![controller_with(&[(1, device)])], Ps2::Silent).with_screen(640, 480);
    pc.run_to_finish();
    let words = pc.read().words;
    let first = words
        .iter()
        .position(|row| row.starts_with("        1-1 "))
        .expect("the device is listed");
    assert_eq!(
        words[first..first + 3],
        [
            "        1-1      0001:0002  full  3.1.1 3.1.2 8.6.80  Ready as a keyboard",
            "                                  3.0.0 255.255.255",
            "                                  14.1.1",
        ]
    );
}

#[test]
fn each_message_stands_between_the_opening_and_the_prompt() {
    for (message, name) in [
        (Message::NoKeyboard, "opening-no-keyboard-plug-in-any-time"),
        (Message::KeyboardFailed, "opening-usb-keyboard-failed"),
        (Message::DeviceFailed, "opening-usb-device-failed"),
        (Message::ControllerFailed, "opening-usb-controller-failed"),
    ] {
        // Around the message stands what the kernel's prompt draws.
        let test = TestScreen::new(1280, 800);
        let mut screen = test.text_screen();
        screen.print(Ink::Typed, "minos");
        screen.end_line();
        screen.print(Ink::Text, "Type ");
        screen.print(Ink::Typed, "help");
        screen.print(Ink::Text, " and press Enter to see every command.");
        screen.end_line();
        screen.end_line();
        message.print(&mut screen);
        screen.end_line();
        screen.start_typed_line(1);
        assert_as_chosen(&test, name, Size::Small);
    }
}

#[test]
fn once_it_has_finished_no_row_moves() {
    let devices = [
        (1, Device::legion_keyboard()),
        (2, Device::mouse()),
        (3, Device::legion_lights()),
    ];
    let mut pc = usual_pc(Size::Small, controller_with(&devices));
    pc.run_to_finish();
    let before = pc.read().words;
    // One more is plugged in, one is pulled out, and one of the keyboards.
    let now = pc.now;
    pc.controller().plug_in(5, &Device::legion_keyboard(), now);
    pc.controller().pull_out(2);
    pc.controller().pull_out(3);
    pc.run_for(3000);
    let mut expected = before.clone();
    let row = expected
        .iter()
        .rposition(|row| row.starts_with("        1-3 "))
        .expect("the keyboard is listed");
    expected[row] = "      > 1-3      0 times    Reading failed: pulled out.".to_owned();
    assert_eq!(pc.read().words, expected);
}

#[test]
fn a_pc_with_many_memory_guards_shows_those_for_usb() {
    let guard = |number: u64, result| GuardFacts {
        address: 0xfed9_0000 + number * 0x1000,
        before: ON,
        result,
    };
    let guards = [
        guard(0, GuardResult::GraphicsOnly),
        guard(1, GuardResult::NotForUsb),
        guard(2, GuardResult::NotForUsb),
        guard(3, GuardResult::SwitchedOff),
    ];
    let mut pc = Pc::with_others(vec![], Ps2::Silent, &[], &guards).with_screen(1280, 800);
    pc.run_to_finish();
    let words = pc.read().words;
    let first = words
        .iter()
        .position(|row| row.contains("Memory guard"))
        .expect("there is a row about them");
    assert_eq!(
        words[first..first + 3],
        [
            "        Memory guard fed93000 c0000000/0 Was on, switched off",
            "                     3 more are not for USB.",
            "        PS/2         Does not answer",
        ]
    );

    // Two of them have a row each, whatever they are for.
    let guards = &guards[..2];
    let mut pc = Pc::with_others(vec![], Ps2::Silent, &[], guards).with_screen(1280, 800);
    pc.run_to_finish();
    assert_eq!(
        pc.read().words[first..first + 2],
        [
            "        Memory guard fed90000 c0000000/0 Graphics only, left alone",
            "                     fed91000 c0000000/0 Not for USB, left alone",
        ]
    );
}

/// The rows of the test copy about the memory guards.
fn guard_rows(minos: &mut UsbDecisions) -> Vec<String> {
    let test = TestScreen::new(1280, 800);
    let mut screen = test.text_screen();
    minos.draw(&mut screen, 1);
    let words = test.read().words;
    let rows = words
        .iter()
        .skip_while(|row| !row.contains("Memory guard "))
        .take_while(|row| !row.contains("PS/2"));
    rows.map(|row| row.get(8..).unwrap_or_default().to_owned())
        .collect()
}

#[test]
fn a_memory_guard_is_on_the_screen_before_it_is_switched_off() {
    let mut minos = Box::new(UsbDecisions::new());
    minos.begin_guards();
    let guard = |address, result| GuardFacts {
        address,
        before: ON,
        result,
    };
    // If the PC stops there, the photo says which guard it was and what state it was in.
    minos.add_guard(guard(0xfed9_0000, GuardResult::GraphicsOnly));
    minos.add_guard(guard(0xfed9_1000, GuardResult::AboutToBeSwitchedOff));
    let graphics = "Memory guard fed90000 c0000000/0 Graphics only, left alone";
    assert_eq!(
        guard_rows(&mut minos),
        [graphics, "             fed91000 c0000000/0"]
    );
    // What became of it stands in the same row.
    minos.add_guard(guard(0xfed9_1000, GuardResult::SwitchedOff));
    let done = "             fed91000 c0000000/0 Was on, switched off";
    assert_eq!(guard_rows(&mut minos), [graphics, done]);
    // One of several is shown at once too, since it is for USB.
    minos.add_guard(guard(0xfed9_2000, GuardResult::AboutToBeSwitchedOff));
    let next = "             fed92000 c0000000/0";
    assert_eq!(
        guard_rows(&mut minos),
        [
            "Memory guard fed91000 c0000000/0 Was on, switched off",
            next,
            "             1 more is not for USB."
        ]
    );
}

#[test]
fn a_memory_guard_nobody_looked_at_is_not_called_one_that_is_not_for_usb() {
    let guard = |number: u64| GuardFacts {
        address: 0xfed9_0000 + number * 0x1000,
        before: ON,
        result: GuardResult::NotForUsb,
    };
    // How many were looked at and how many not, and the last rows about them.
    let cases: [(u64, usize, &[&str]); 5] = [
        (0, 1, &["Memory guard 1 was not looked at."]),
        (0, 2, &["Memory guard 2 were not looked at."]),
        (
            1,
            1,
            &[
                "Memory guard fed90000 c0000000/0 Not for USB, left alone",
                "             1 more was not looked at.",
            ],
        ),
        (
            8,
            1,
            &[
                "Memory guard 8 more are not for USB.",
                "             1 more was not looked at.",
            ],
        ),
        (
            8,
            3,
            &[
                "Memory guard 8 more are not for USB.",
                "             3 more were not looked at.",
            ],
        ),
    ];
    for (looked_at, left_out, expected) in cases {
        let mut minos = Box::new(UsbDecisions::new());
        minos.begin_guards();
        (0..looked_at).for_each(|number| minos.add_guard(guard(number)));
        minos.add_guards_left_out(left_out);
        minos.tell_ps2(Ps2News::Asked, 1);
        assert_eq!(guard_rows(&mut minos), expected);
    }
}
