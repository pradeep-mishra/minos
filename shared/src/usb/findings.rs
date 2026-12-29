//! What minos has found on USB: how far each controller, device and keyboard came, and why it did
//! not come further. The message on the opening screen and the test copy's screen are made of this.
//!
//! Nothing here decides what to do next. The two lists of steps report to it.

use super::descriptions::Kinds;
use super::entries::PortState;
use super::reports::gains_a_key;
use super::{
    ControllerFacts, ControllerState, GuardFacts, MOST_CONTROLLERS, Message, Moment, NotPossible,
    PROMPT_LIMIT, PortSet, Speed,
};
use crate::key_decoding::Key;
use crate::key_meeting::KeyCodes;
use crate::memory_guard::MOST_GUARDS;

/// Why something failed. `screens.md` calls it the reason.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Reason {
    /// Nothing came within the time it may take.
    NoAnswer,
    /// The device said that it cannot do that ("stall").
    DeviceRefused,
    /// The controller gave another number for what went wrong.
    ControllerRefused,
    /// A message was damaged or lost on the way, again and again ("transaction error").
    ConnectionBroke,
    /// The device sent more than it was asked for ("babble").
    MoreThanFits,
    /// Something came, but it cannot be right.
    Senseless,
    /// The device is not plugged in any more.
    PulledOut,
    /// The device was gone after its port had been reset, or the port stayed off.
    PortDidNotComeBack,
    /// The controller says that something inside it went wrong for good.
    ControllerBroken,
    /// The controller's registers read all ones.
    ControllerSilent,
    /// The controller only knows addresses below 4 GB, and there is no memory left there.
    MemoryOutOfReach,
    /// There is no memory left at all.
    NoMemory,
}

impl Reason {
    /// What the controller's own number for what went wrong means (xHCI, table 6-90).
    pub(super) fn of_code(code: u8) -> Reason {
        match code {
            3 => Reason::MoreThanFits,
            4 => Reason::ConnectionBroke,
            6 => Reason::DeviceRefused,
            _ => Reason::ControllerRefused,
        }
    }

    /// Why the kernel could not even give an order.
    pub(super) fn of_kernel(not_possible: NotPossible) -> Reason {
        match not_possible {
            NotPossible::NoMemory => Reason::NoMemory,
            NotPossible::MemoryOutOfReach => Reason::MemoryOutOfReach,
            NotPossible::Senseless => Reason::Senseless,
            NotPossible::Silent => Reason::ControllerSilent,
        }
    }

    /// The reason in words.
    pub(super) fn words(self) -> &'static str {
        match self {
            Reason::NoAnswer => "no answer in time",
            Reason::DeviceRefused => "the device refused",
            Reason::ControllerRefused => "the controller refused",
            Reason::ConnectionBroke => "the connection broke",
            Reason::MoreThanFits => "more came than fits",
            Reason::Senseless => "an answer that makes no sense",
            Reason::PulledOut => "pulled out",
            Reason::PortDidNotComeBack => "the port did not come back",
            Reason::ControllerBroken => "the controller says it is broken",
            Reason::ControllerSilent => "the controller does not answer",
            Reason::MemoryOutOfReach => "it cannot reach all of this PC's memory",
            Reason::NoMemory => "there is no memory left",
        }
    }
}

/// A step that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Failure {
    /// The step in words.
    pub(super) step: &'static str,
    /// Why.
    pub(super) reason: Reason,
    /// The controller's own number for it, if one came.
    pub(super) code: Option<u8>,
}

/// How far a controller came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ControllerResult {
    /// minos is still at it.
    None,
    /// It runs.
    Ready {
        /// How many ports it has.
        port_count: u8,
    },
    /// A step failed.
    Failed(Failure),
}

/// What is known about a controller.
#[derive(Clone, Copy, Debug)]
pub(super) struct ControllerFinding {
    /// What the PCI bus says about it.
    pub(super) facts: ControllerFacts,
    /// How far it came.
    pub(super) result: ControllerResult,
    /// The ports with something plugged in before minos reset it.
    pub(super) used_before: PortSet,
    /// The ports that had something plugged in at any time since.
    pub(super) used_after: PortSet,
    /// Its raw state when it failed or left an order unanswered.
    pub(super) raw_state: Option<ControllerState>,
}

/// How far a device came.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DeviceResult {
    /// minos has not finished with it.
    None,
    /// Its keys type.
    Ready,
    /// It has no part that could be a keyboard.
    NoKeyboard,
    /// It may be a keyboard, but does not offer the simple form of data.
    MayBeKeyboard,
    /// The last try failed.
    Failed {
        /// Where and why.
        failure: Failure,
        /// The state of its port right after.
        port: PortState,
    },
}

/// What is known about a keyboard whose keys type.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct KeyboardFinding {
    /// How often data came.
    pub(super) times: u32,
    /// The first numbers of the last key pressed.
    pub(super) numbers: [u8; KeyboardFinding::NUMBERS],
    /// How many numbers came with that key.
    pub(super) number_count: usize,
    /// The numbers that came last, whatever they were.
    last: [u8; KeyboardFinding::NUMBERS],
    /// What minos understood.
    pub(super) understood: Understood,
    /// Why nothing more comes from it, if so.
    pub(super) failure: Option<Reason>,
}

impl KeyboardFinding {
    /// How many of the numbers that came are kept.
    pub(super) const NUMBERS: usize = 8;
    /// One that has sent nothing yet.
    const NEW: KeyboardFinding = KeyboardFinding {
        times: 0,
        numbers: [0; KeyboardFinding::NUMBERS],
        number_count: 0,
        last: [0; KeyboardFinding::NUMBERS],
        understood: Understood::Nothing,
        failure: None,
    };

    /// Data came: a report, or the codes of a PS/2 key. `has_key` says whether a key was pressed.
    fn add(&mut self, bytes: &[u8], has_key: bool) {
        self.times = self.times.saturating_add(1);
        let mut numbers = [0; KeyboardFinding::NUMBERS];
        for (place, &byte) in numbers.iter_mut().zip(bytes) {
            *place = byte;
        }
        self.last = numbers;
        if has_key {
            self.numbers = numbers;
            self.number_count = bytes.len();
            self.understood = Understood::Nothing;
        }
    }
}

/// What minos made of the last key pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Understood {
    /// It means nothing to minos.
    Nothing,
    /// A key that does something at the prompt.
    Key(Key),
    /// A key that changes what other keys mean, by its name.
    Changes(&'static str),
}

/// What is known about whatever is plugged into a port.
#[derive(Clone, Copy, Debug)]
pub(super) struct DeviceFinding {
    /// Whether it belongs on the test copy's list: minos has begun with it, or never got to it.
    pub(super) is_listed: bool,
    /// Whether it is plugged in now.
    is_there: bool,
    /// How fast it talks.
    pub(super) speed: Option<Speed>,
    /// The maker's number, and the maker's number for this device.
    pub(super) numbers: Option<(u16, u16)>,
    /// The kinds of its parts.
    pub(super) kinds: Kinds,
    /// How far it came.
    pub(super) result: DeviceResult,
    /// Whether that was only known after the 2 seconds.
    pub(super) is_late: bool,
    /// What came from it, if its keys type.
    pub(super) keyboard: Option<KeyboardFinding>,
}

impl DeviceFinding {
    /// Nothing was found there.
    const NONE: DeviceFinding = DeviceFinding {
        is_listed: false,
        is_there: false,
        speed: None,
        numbers: None,
        kinds: Kinds::NONE,
        result: DeviceResult::None,
        is_late: false,
        keyboard: None,
    };

    /// Whether its keys type and go on coming.
    pub(super) fn is_ready_keyboard(&self) -> bool {
        self.keyboard
            .is_some_and(|keyboard| keyboard.failure.is_none())
    }
}

/// What is known about the PS/2 keyboard.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ps2Finding {
    /// When it was asked to report its keys.
    pub(super) asked: Option<Moment>,
    /// What came from it, once it has answered.
    pub(super) keyboard: Option<KeyboardFinding>,
}

/// A place for one device for each port a controller may have. Port 0 does not exist.
type Devices = [DeviceFinding; 256];

/// All of it.
#[derive(Debug)]
pub(super) struct Findings {
    /// The controllers, in the order they were found.
    controllers: [Option<ControllerFinding>; MOST_CONTROLLERS],
    /// What is plugged into each of their ports.
    devices: [Devices; MOST_CONTROLLERS],
    /// The memory guards.
    guards: [Option<GuardFacts>; MOST_GUARDS],
    /// How many more guards there are, which minos has not looked at.
    pub(super) guards_left_out: usize,
    /// Whether all guards are known.
    pub(super) are_guards_known: bool,
    /// The PS/2 keyboard.
    pub(super) ps2: Ps2Finding,
    /// Whether the test copy has finished. From then on only what came from the keyboards changes.
    is_finished: bool,
    /// Whether anything changed since the test copy was last drawn.
    pub(super) has_changed: bool,
}

impl Findings {
    /// Nothing found yet.
    pub(super) const fn new() -> Findings {
        Findings {
            controllers: [None; MOST_CONTROLLERS],
            devices: [[DeviceFinding::NONE; 256]; MOST_CONTROLLERS],
            guards: [None; MOST_GUARDS],
            guards_left_out: 0,
            are_guards_known: false,
            ps2: Ps2Finding {
                asked: None,
                keyboard: None,
            },
            is_finished: false,
            has_changed: true,
        }
    }

    // Reading.

    /// The controllers, each with its number.
    pub(super) fn controllers(&self) -> impl Iterator<Item = (u8, &ControllerFinding)> {
        (1..).zip(self.controllers.iter().flatten())
    }

    /// The guards minos looked at.
    pub(super) fn guards(&self) -> impl Iterator<Item = &GuardFacts> {
        self.guards.iter().flatten()
    }

    /// Everything plugged in, by controller and port.
    pub(super) fn devices(&self) -> impl Iterator<Item = (u8, u8, &DeviceFinding)> {
        self.controllers()
            .zip(&self.devices)
            .flat_map(|((controller, _), devices)| {
                (0..=u8::MAX)
                    .zip(devices)
                    .map(move |(port, device)| (controller, port, device))
            })
            .filter(|(_, _, device)| device.is_listed)
    }

    /// How many USB keyboards type.
    pub(super) fn ready_keyboards(&self) -> usize {
        self.devices()
            .filter(|(_, _, device)| device.is_ready_keyboard())
            .count()
    }

    /// Whether the test copy has finished.
    pub(super) fn is_finished(&self) -> bool {
        self.is_finished
    }

    /// The message for the opening screen, from what is known now. A failure says more than that
    /// there is no keyboard, so it comes first.
    pub(super) fn message(&self) -> Option<Message> {
        let failed_devices = || {
            self.devices().filter(|(_, _, device)| {
                let has_failed = matches!(device.result, DeviceResult::Failed { .. })
                    || device
                        .keyboard
                        .is_some_and(|keyboard| keyboard.failure.is_some());
                has_failed && device.is_there
            })
        };
        let mut controllers = self.controllers();
        if failed_devices().any(|(_, _, device)| device.kinds.has_keyboard()) {
            Some(Message::KeyboardFailed)
        } else if failed_devices().next().is_some() {
            Some(Message::DeviceFailed)
        } else if controllers.any(|(_, one)| matches!(one.result, ControllerResult::Failed(_))) {
            Some(Message::ControllerFailed)
        } else if self.ready_keyboards() == 0 && self.ps2.keyboard.is_none() {
            Some(Message::NoKeyboard)
        } else {
            None
        }
    }

    // Reports. Once the test copy has finished, only those about keyboards count.

    /// The test copy has finished. What is plugged in and was not reached is listed as well.
    pub(super) fn finish(&mut self) {
        for device in self.devices.as_flattened_mut() {
            device.is_listed |= device.is_there;
        }
        self.is_finished = true;
        self.has_changed = true;
    }

    /// A controller was found.
    pub(super) fn add_controller(&mut self, index: usize, facts: ControllerFacts) {
        self.controllers[index] = Some(ControllerFinding {
            facts,
            result: ControllerResult::None,
            used_before: PortSet::EMPTY,
            used_after: PortSet::EMPTY,
            raw_state: None,
        });
        self.has_changed = true;
    }

    /// Something is known about a guard. It takes the place of what was known about it before.
    pub(super) fn add_guard(&mut self, facts: GuardFacts) {
        let is_its_place = |guard: &&mut Option<GuardFacts>| {
            guard.is_none_or(|known| known.address == facts.address)
        };
        match self.guards.iter_mut().find(is_its_place) {
            Some(room) => *room = Some(facts),
            None => self.guards_left_out += 1,
        }
        self.has_changed = true;
    }

    /// All guards have been added.
    pub(super) fn know_all_guards(&mut self) {
        self.are_guards_known = true;
        self.has_changed = true;
    }

    /// Something about a controller has changed.
    pub(super) fn change_controller(
        &mut self,
        number: u8,
        change: impl FnOnce(&mut ControllerFinding),
    ) {
        let controller = self.controllers[usize::from(number) - 1].as_mut();
        if let Some(controller) = controller.filter(|_| !self.is_finished) {
            change(controller);
            self.has_changed = true;
        }
    }

    /// A step of a controller failed. Nothing more comes from its keyboards.
    pub(super) fn controller_failed(&mut self, number: u8, failure: Failure) {
        self.change_controller(number, |finding| {
            finding.result = ControllerResult::Failed(failure);
        });
        self.keyboards_stop(number, failure.reason);
    }

    /// Nothing more comes from any keyboard of a controller, unless it is made ready again.
    pub(super) fn keyboards_stop(&mut self, controller: u8, reason: Reason) {
        for port in 0..=u8::MAX {
            if self.device_mut(controller, port).is_ready_keyboard() {
                self.reading_failed(controller, port, reason);
            }
        }
    }

    /// Something about a device has changed.
    pub(super) fn change_device(
        &mut self,
        controller: u8,
        port: u8,
        change: impl FnOnce(&mut DeviceFinding),
    ) {
        if !self.is_finished {
            change(self.device_mut(controller, port));
            self.has_changed = true;
        }
    }

    /// Something was plugged into a port. Whatever was there before is forgotten.
    pub(super) fn device_came(&mut self, controller: u8, port: u8) {
        self.change_controller(controller, |finding| finding.used_after.add(port));
        self.change_device(controller, port, |device| {
            *device = DeviceFinding {
                is_there: true,
                ..DeviceFinding::NONE
            };
        });
    }

    /// It was pulled out. Only what it failed at, or typed, stays on the photo.
    pub(super) fn device_left(&mut self, controller: u8, port: u8) {
        self.change_device(controller, port, |device| {
            device.is_there = false;
            device.is_listed = matches!(
                device.result,
                DeviceResult::Ready | DeviceResult::Failed { .. }
            );
        });
        self.reading_failed(controller, port, Reason::PulledOut);
    }

    /// minos has finished with a device, or one try of it has failed.
    pub(super) fn device_result(
        &mut self,
        controller: u8,
        port: u8,
        result: DeviceResult,
        now: Moment,
    ) {
        self.change_device(controller, port, |device| {
            device.is_listed = true;
            device.result = result;
            device.is_late = now >= PROMPT_LIMIT;
            device.keyboard = (result == DeviceResult::Ready).then_some(KeyboardFinding::NEW);
        });
        // On a finished screen only a keyboard's own row goes on saying how it is.
        let failure = match result {
            DeviceResult::Ready => None,
            DeviceResult::Failed { failure, .. } => Some(failure.reason),
            _ => return,
        };
        self.change_keyboard(controller, port, |keyboard| keyboard.failure = failure);
    }

    /// A report came from a keyboard.
    pub(super) fn report(&mut self, controller: u8, port: u8, bytes: &[u8]) {
        self.change_keyboard(controller, port, |keyboard| {
            keyboard.add(bytes, gains_a_key(keyboard.last, bytes));
        });
    }

    /// Nothing more comes from a keyboard.
    pub(super) fn reading_failed(&mut self, controller: u8, port: u8, reason: Reason) {
        self.change_keyboard(controller, port, |keyboard| {
            keyboard.failure = Some(reason);
        });
    }

    /// The PS/2 keyboard has answered.
    pub(super) fn ps2_answered(&mut self) {
        if !self.is_finished && self.ps2.keyboard.is_none() {
            self.ps2.keyboard = Some(KeyboardFinding::NEW);
            self.has_changed = true;
        }
    }

    /// Codes came from the PS/2 keyboard, one key's worth.
    pub(super) fn ps2_codes(&mut self, codes: KeyCodes, key: Option<Key>) {
        if let Some(keyboard) = &mut self.ps2.keyboard {
            keyboard.add(codes.as_slice(), !is_release(codes));
            if !is_release(codes) {
                keyboard.understood = Understood::from(codes, key);
            }
            self.has_changed = true;
        }
    }

    /// minos has understood a key of a USB keyboard, or that it means nothing.
    pub(super) fn usb_codes(
        &mut self,
        controller: u8,
        port: u8,
        codes: KeyCodes,
        key: Option<Key>,
    ) {
        if !is_release(codes) {
            self.change_keyboard(controller, port, |keyboard| {
                keyboard.understood = Understood::from(codes, key);
            });
        }
    }

    /// Changes what is known about a USB keyboard, finished or not.
    fn change_keyboard(
        &mut self,
        controller: u8,
        port: u8,
        change: impl FnOnce(&mut KeyboardFinding),
    ) {
        if let Some(keyboard) = &mut self.device_mut(controller, port).keyboard {
            change(keyboard);
            self.has_changed = true;
        }
    }

    /// The device in a port.
    fn device_mut(&mut self, controller: u8, port: u8) -> &mut DeviceFinding {
        &mut self.devices[usize::from(controller) - 1][usize::from(port)]
    }
}

/// Whether some codes say that a key came up.
fn is_release(codes: KeyCodes) -> bool {
    /// Set in a key's last code when it comes up.
    const RELEASED: u8 = 0x80;
    codes
        .as_slice()
        .last()
        .is_some_and(|code| code & RELEASED != 0)
}

impl Understood {
    /// What the test copy says about a key that was pressed.
    fn from(codes: KeyCodes, key: Option<Key>) -> Understood {
        match (key, codes.as_slice()) {
            (Some(key), _) => Understood::Key(key),
            (None, [0x2a | 0x36]) => Understood::Changes("Shift"),
            (None, [0x1d] | [0xe0, 0x1d]) => Understood::Changes("Ctrl"),
            (None, [0x38] | [0xe0, 0x38]) => Understood::Changes("Alt"),
            (None, [0x3a]) => Understood::Changes("Caps Lock"),
            _ => Understood::Nothing,
        }
    }
}
