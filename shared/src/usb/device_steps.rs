//! One try to make a device ready, step by step.
//!
//! A new device is known by nothing but the port it is plugged into. Before its keys can type it
//! needs an address, it must say what it is, and it must be told how to send its keys. Each step is
//! one order to the controller. What is answered decides which comes next, and any step can fail.
//!
//! The order of the steps is the one of the standards: "xHCI" 1.2, section 4.3, for everything up
//! to the setup, HID 1.11, section 7.2, for what a keyboard is told, and USB 2.0, section 11, for
//! what a hub is asked and told.

use super::descriptions::{
    self, DEVICE_BYTES, FIRST_BYTES, KeyPart, Kinds, Parts, SETUP_HEAD_BYTES,
};
use super::entries::{HubsBetween, PortState, Translator};
use super::findings::{Failure, Reason};
use super::hubs::{self, HubFacts, Switch};
use super::{Answer, Moment, Order, Place, Speed, Way};

/// How long the reset of a port may take. The device needs 10 to 20 ms of it (USB 2.0, 7.1.7.5).
const RESET_LIMIT: Moment = 200;

/// How long a device is left alone after some steps.
#[derive(Clone, Copy, Debug)]
struct Rests {
    /// After the reset of its port (USB 2.0, 7.1.7.5: 10 ms).
    after_reset: Moment,
    /// After it was given an address (USB 2.0, 9.2.6.3: 2 ms).
    after_address: Moment,
}

/// A request of the sort only keyboards and their like know ("SET_..." of HID 7.2), to the part that
/// is the keyboard. `what` and `value` are the standard's numbers.
fn tell_keyboard(place: Place, part: u8, what: u8, value: [u8; 2], byte: Option<u8>) -> Order {
    let length = u8::from(byte.is_some());
    Order::Tell {
        place,
        request: [0x21, what, value[0], value[1], part, 0, length, 0],
        byte,
    }
}

/// Tells a keyboard which of its lights are on ("SET_REPORT", kind 2: what goes to the keyboard). In
/// the simple form that is one byte with a bit for each light (HID 7.2.2, B.1). minos only uses the
/// one for Caps Lock.
pub(super) fn set_lights(place: Place, part: u8, caps_lock: bool) -> Order {
    const CAPS_LOCK: u8 = 1 << 1;
    let lights = if caps_lock { CAPS_LOCK } else { 0 };
    tell_keyboard(place, part, 0x09, [0, 2], Some(lights))
}

/// The first try is as quick as the standard allows.
const FIRST_TRY: Rests = Rests {
    after_reset: 10,
    after_address: 2,
};
/// Some devices need longer than they may.
const LATER_TRIES: Rests = Rests {
    after_reset: 50,
    after_address: 10,
};

/// The first moment after a rest that begins now. A [`Moment`] leaves out parts of a thousandth of a
/// second: what happened at 100.99 is told as 100. So the rest gets one more, or it could end before
/// the device has had its time.
fn end_of_rest(now: Moment, rest: Moment) -> Moment {
    now + rest + 1
}

/// The steps, in their order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stage {
    /// Resets the port, which puts the device into its first state.
    ResetPort,
    /// Waits until the reset has ended.
    PortComesBack {
        /// When it began.
        since: Moment,
        /// Whether its end was told.
        has_ended: bool,
    },
    /// Asks the controller for a number for the device.
    AskForNumber,
    /// Gives the device an address.
    GiveAddress,
    /// Asks for the first bytes of its description, which hold the size of its messages.
    AskForMessageSize,
    /// Tells the controller that size, if the first guess was wrong.
    SetMessageSize,
    /// Asks for the whole description.
    AskWhatItIs,
    /// Asks how long the description of its parts is.
    AskForLengthOfParts,
    /// Asks for that description.
    AskForParts {
        /// How long it is.
        length: u16,
    },
    /// Prepares the controller for the channel its keys come through. That comes before the device
    /// begins to use it (4.3.5).
    OpenKeyChannel,
    /// Tells the device to use the setup it described. This switches it on.
    ChooseSetup,
    /// Tells it to send the simple form of data.
    AskForSimpleForm,
    /// Tells it to send something only when a key goes down or comes up.
    AskForChangesOnly,
    /// The device did not want that. It does not matter, but its control channel has to be made
    /// usable again.
    ClearAfterChangesOnly,
    /// Sets its lights, for Caps Lock as it is now. Some keyboards send nothing until their lights
    /// were set.
    SetLights,
    /// The same as after "changes only".
    ClearAfterLights,
    /// Of a hub: asks how many ports it has.
    AskForPorts,
    /// Tells the controller that it is a hub.
    SayItIsHub,
    /// Switches the power of its ports on, one after the other (11.11). Without it nothing plugged
    /// in there shows.
    SwitchPortOn {
        /// The port.
        port: u8,
    },
    /// Hands over the empty reports, the last step.
    HandOverReports,
}

impl Stage {
    /// The step in words, as the test copy shows it.
    fn words(self, is_hub: bool) -> &'static str {
        match self {
            Stage::AskForPorts | Stage::SayItIsHub => ASKING_FOR_PORTS,
            Stage::SwitchPortOn { .. } => SWITCHING_PORTS_ON,
            // A hub has no keys. What its channel brings is news about its ports, and opening it is
            // the first half of what its setup takes.
            Stage::OpenKeyChannel if is_hub => "choosing its setup",
            Stage::HandOverReports if is_hub => SWITCHING_PORTS_ON,
            Stage::ResetPort | Stage::PortComesBack { .. } => "resetting the port",
            Stage::AskForNumber => "asking for a device number",
            Stage::GiveAddress => "giving it an address",
            Stage::AskForMessageSize => "asking for its message size",
            Stage::SetMessageSize => "setting its message size",
            Stage::AskWhatItIs => "asking what it is",
            Stage::AskForLengthOfParts | Stage::AskForParts { .. } => "asking for its parts",
            Stage::OpenKeyChannel => OPENING_KEY_CHANNEL,
            Stage::ChooseSetup => "choosing its setup",
            Stage::AskForSimpleForm => "asking for the simple form",
            Stage::AskForChangesOnly | Stage::ClearAfterChangesOnly => "asking for changes only",
            Stage::SetLights | Stage::ClearAfterLights | Stage::HandOverReports => SETTING_LIGHTS,
        }
    }
}

/// The words while minos asks a hub for its ports, also for the whole time it is in use.
pub(super) const ASKING_FOR_PORTS: &str = "asking for its ports";
/// The words while a hub's ports get their power, also when they get it back.
pub(super) const SWITCHING_PORTS_ON: &str = "switching its ports on";
/// The words while the channel for a keyboard's keys is made ready, also after it stopped.
pub(super) const OPENING_KEY_CHANNEL: &str = "opening its key channel";
/// The words while a keyboard is told about its lights, also while it is in use.
pub(super) const SETTING_LIGHTS: &str = "setting its lights";

/// The longest time between two looks for a hub's news that minos accepts, as a hub of 480 Mb/s
/// would say it ("bInterval", USB 2.0, table 9-13): 2 to the 11th times 125 millionths of a second,
/// a quarter of a second. Some ask for the longest there is, 4 seconds, and a keyboard plugged into
/// one would be noticed as late as that. A device may be asked more often than it wants (5.7.4). The
/// slower hubs cannot even ask for more than a quarter of a second.
const LONGEST_HUB_INTERVAL: u8 = 12;

/// What a try has come to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Progress {
    /// It is not over.
    GoesOn,
    /// The device is no keyboard minos can read and no hub, and is not asked anything more.
    NotReadable,
    /// Its keys type.
    Ready,
    /// It is a hub, and tells what happens at its ports.
    HubReady(HubFacts),
    /// A step failed.
    Failed(Failure),
}

/// One try.
#[derive(Debug)]
pub(super) struct DeviceSteps {
    /// The way to the port the device is plugged into.
    pub(super) way: Way,
    /// The hub that translates for it, if it turns out to be slower than 480 Mb/s.
    possible_translator: Option<Translator>,
    /// The memory it gets.
    pub(super) place: Place,
    /// The number the controller gave it. 0 until then.
    pub(super) device: u8,
    /// How long it is left alone.
    rests: Rests,
    /// The next step, or the one that waits for its answer.
    stage: Stage,
    /// Nothing is done before this moment. See [`end_of_rest`].
    rest_until: Moment,
    /// How fast it talks. Before the port was reset this is not certain.
    pub(super) speed: Option<Speed>,
    /// The most bytes in one message on its control channel, as far as known.
    message_size: u16,
    /// Its numbers: the maker's, and the maker's for this device.
    pub(super) numbers: Option<(u16, u16)>,
    /// The kinds of its parts.
    pub(super) kinds: Kinds,
    /// The number of the setup it described.
    setup: u8,
    /// The part that is a keyboard or a hub.
    pub(super) key_part: KeyPart,
    /// What it says about its ports, if it is a hub.
    hub: Option<HubFacts>,
    /// Whether its light for Caps Lock was switched on.
    pub(super) is_lit: bool,
    /// Whether it left a request without an answer. Then its control channel is left alone.
    pub(super) is_silent: bool,
}

impl DeviceSteps {
    /// Begins a try. A USB 3 port switches itself on and needs no reset, unless it got stuck.
    pub(super) fn new(
        (way, state): (Way, PortState),
        possible_translator: Option<Translator>,
        place: Place,
        needs_reset: bool,
        is_first: bool,
    ) -> Self {
        let mut steps = DeviceSteps {
            way,
            possible_translator,
            place,
            device: 0,
            rests: if is_first { FIRST_TRY } else { LATER_TRIES },
            stage: Stage::ResetPort,
            rest_until: 0,
            speed: None,
            message_size: 0,
            numbers: None,
            kinds: Kinds::NONE,
            setup: 0,
            key_part: KeyPart {
                part: 0,
                channel: 0,
                size: 0,
                burst: 0,
                interval: 0,
            },
            hub: None,
            is_lit: false,
            is_silent: false,
        };
        if !needs_reset {
            steps.port_is_on(state);
        }
        steps
    }

    /// The step under way, in words.
    pub(super) fn words(&self) -> &'static str {
        self.stage.words(self.is_hub())
    }

    /// Whether it is a hub minos can use. The USB 3 half of one never has a keyboard on it. And
    /// behind five hubs no further one may stand (4.1.1): the controller has no way to name what is
    /// plugged into that (6.2.2 of its standard).
    fn is_hub(&self) -> bool {
        self.kinds.has_hub()
            && !self.kinds.has_keyboard()
            && self.speed != Some(Speed::Super)
            && self.way.behind(1).is_some()
    }

    /// The hubs between the controller and the device.
    pub(super) fn hubs(&self) -> HubsBetween {
        let is_slower = matches!(self.speed, Some(Speed::Low | Speed::Full));
        HubsBetween {
            route: self.way.route(),
            translator: self.possible_translator.filter(|_| is_slower),
        }
    }

    /// Whether its port is being reset. Until that is over the port may lose the device for a
    /// moment.
    pub(super) fn is_port_being_reset(&self) -> bool {
        matches!(self.stage, Stage::PortComesBack { .. })
    }

    /// Its port has a new state while it is being reset.
    pub(super) fn port_changed(&mut self, state: PortState, now: Moment) {
        if let Stage::PortComesBack { has_ended, .. } = &mut self.stage {
            *has_ended |= state.has_reset_news();
            if *has_ended && state.has_device() && state.is_on() && !state.is_being_reset() {
                self.rest_until = end_of_rest(now, self.rests.after_reset);
                self.port_is_on(state);
            }
        }
    }

    /// The port is on, so the device can be spoken to, and its speed is certain.
    fn port_is_on(&mut self, state: PortState) {
        self.speed = state.speed();
        self.message_size = self.speed.map_or(0, descriptions::first_message_size);
        self.stage = Stage::AskForNumber;
    }

    /// The order for the next step. None while there is something to wait for. An error if that
    /// took too long. [`Order::ResetPort`] always means the port the device is in, also if that is
    /// one of a hub. `caps_lock` says whether Caps Lock is on.
    pub(super) fn next_order(
        &mut self,
        now: Moment,
        caps_lock: bool,
    ) -> Result<Option<Order>, Failure> {
        if now < self.rest_until {
            return Ok(None);
        }
        let hubs = self.hubs();
        let &mut DeviceSteps {
            way,
            place,
            device,
            message_size,
            setup,
            key_part,
            ..
        } = self;
        let ask = |request| Order::Ask { place, request };
        let port = way.first();
        let order = match self.stage {
            Stage::ResetPort => Order::ResetPort { port },
            Stage::PortComesBack { since, has_ended } => {
                return if now < since + RESET_LIMIT {
                    Ok(None)
                } else if has_ended {
                    Err(self.failure(Reason::PortDidNotComeBack))
                } else {
                    Err(self.failure(Reason::NoAnswer))
                };
            }
            Stage::AskForNumber if self.speed.is_none() => {
                return Err(self.failure(Reason::Senseless));
            }
            Stage::AskForNumber => Order::AskForDeviceNumber { port },
            Stage::GiveAddress => Order::GiveAddress {
                place,
                device,
                port,
                hubs,
                speed: self.known_speed(),
                message_size,
            },
            Stage::AskForMessageSize => ask(descriptions::ask_for_device(FIRST_BYTES)),
            Stage::SetMessageSize => Order::SetMessageSize {
                place,
                size: message_size,
            },
            Stage::AskWhatItIs => ask(descriptions::ask_for_device(DEVICE_BYTES)),
            Stage::AskForLengthOfParts => ask(descriptions::ask_for_parts(SETUP_HEAD_BYTES)),
            Stage::AskForParts { length } => ask(descriptions::ask_for_parts(length)),
            Stage::OpenKeyChannel => Order::OpenKeyChannel {
                place,
                channel: key_part.channel,
                size: key_part.size,
                burst: key_part.burst,
                interval: if self.is_hub() && self.speed == Some(Speed::High) {
                    key_part.interval.min(LONGEST_HUB_INTERVAL)
                } else {
                    key_part.interval
                },
                speed: self.known_speed(),
            },
            // "SET_CONFIGURATION" (USB 2.0, 9.4.7).
            Stage::ChooseSetup => Order::Tell {
                place,
                request: [0x00, 9, setup, 0, 0, 0, 0, 0],
                byte: None,
            },
            // "SET_PROTOCOL", value 0: the simple form (HID 7.2.6).
            Stage::AskForSimpleForm => tell_keyboard(place, key_part.part, 0x0b, [0, 0], None),
            // "SET_IDLE", value 0: never without a change (HID 7.2.4).
            Stage::AskForChangesOnly => tell_keyboard(place, key_part.part, 0x0a, [0, 0], None),
            Stage::SetLights => {
                self.is_lit = caps_lock;
                set_lights(place, key_part.part, caps_lock)
            }
            Stage::ClearAfterChangesOnly | Stage::ClearAfterLights => Order::ClearRefusal { place },
            Stage::AskForPorts => ask(hubs::ask_for_hub()),
            Stage::SayItIsHub => {
                let facts = self.hub.ok_or(self.failure(Reason::Senseless))?;
                Order::SayItIsHub {
                    place,
                    port_count: facts.port_count,
                    think_time: if self.speed == Some(Speed::High) {
                        facts.think_time
                    } else {
                        0
                    },
                }
            }
            Stage::SwitchPortOn { port } => Order::Tell {
                place,
                request: hubs::switch_on(Switch::Power, port),
                byte: None,
            },
            Stage::HandOverReports => Order::HandOverReports { place },
        };
        Ok(Some(order))
    }

    /// The speed, once the port is on.
    fn known_speed(&self) -> Speed {
        self.speed.unwrap_or(Speed::Full)
    }

    /// The step under way has been answered.
    pub(super) fn take_answer(&mut self, answer: Answer, now: Moment) -> Progress {
        let code = match answer {
            Answer::Refused(code) => Some(code),
            Answer::NotPossible(why) => {
                return Progress::Failed(self.failure(Reason::of_kernel(why)));
            }
            _ => None,
        };
        // Two requests are only wishes: whatever comes back, the keyboard may still type.
        let next = match (self.stage, answer) {
            (Stage::AskForChangesOnly, Answer::Refused(_)) => Stage::ClearAfterChangesOnly,
            (Stage::SetLights, Answer::Refused(_)) => Stage::ClearAfterLights,
            (Stage::AskForChangesOnly | Stage::ClearAfterChangesOnly, _) => Stage::SetLights,
            (Stage::SetLights | Stage::ClearAfterLights, _) => Stage::HandOverReports,

            _ if let Some(code) = code => {
                return Progress::Failed(Failure {
                    code: Some(code),
                    ..self.failure(Reason::of_code(code))
                });
            }

            (Stage::ResetPort, Answer::Done) => Stage::PortComesBack {
                since: now,
                has_ended: false,
            },
            (Stage::AskForNumber, Answer::DeviceNumber(device @ 1..)) => {
                self.device = device;
                Stage::GiveAddress
            }
            (Stage::GiveAddress, Answer::Done) => {
                self.rest_until = end_of_rest(now, self.rests.after_address);
                Stage::AskForMessageSize
            }
            (Stage::SetMessageSize, Answer::Done) => Stage::AskWhatItIs,
            (Stage::OpenKeyChannel, Answer::Done) => Stage::ChooseSetup,
            (Stage::ChooseSetup, Answer::Done) if self.is_hub() => Stage::AskForPorts,
            (Stage::ChooseSetup, Answer::Done) => Stage::AskForSimpleForm,
            (Stage::AskForSimpleForm, Answer::Done) => Stage::AskForChangesOnly,
            (Stage::SayItIsHub, Answer::Done) => self.stage_after_port(0),
            (Stage::SwitchPortOn { port }, Answer::Done) => self.stage_after_port(port),
            (Stage::HandOverReports, Answer::Done) => {
                return self.hub.map_or(Progress::Ready, Progress::HubReady);
            }
            (_, Answer::Bytes(bytes)) => match self.read(bytes) {
                Some(next) => next,
                None => return Progress::Failed(self.failure(Reason::Senseless)),
            },
            _ => return Progress::Failed(self.failure(Reason::Senseless)),
        };
        if next == Stage::OpenKeyChannel && !self.kinds.has_keyboard() && !self.is_hub() {
            return Progress::NotReadable;
        }
        self.stage = next;
        Progress::GoesOn
    }

    /// The step after a hub's port has been switched on: the next port, or the end.
    fn stage_after_port(&self, port: u8) -> Stage {
        let port_count = self.hub.map_or(0, |facts| facts.port_count);
        if port < port_count {
            Stage::SwitchPortOn { port: port + 1 }
        } else {
            Stage::HandOverReports
        }
    }

    /// Reads what the device said, and gives the next step. Nothing if it makes no sense.
    fn read(&mut self, bytes: &[u8]) -> Option<Stage> {
        match self.stage {
            Stage::AskForMessageSize => {
                let guess = self.message_size;
                self.message_size = descriptions::real_message_size(self.known_speed(), bytes)?;
                Some(if self.message_size == guess {
                    Stage::AskWhatItIs
                } else {
                    Stage::SetMessageSize
                })
            }
            Stage::AskWhatItIs => {
                self.numbers = Some(descriptions::maker_and_device(bytes)?);
                Some(Stage::AskForLengthOfParts)
            }
            Stage::AskForLengthOfParts => {
                let length = descriptions::length_of_parts(bytes)?;
                Some(Stage::AskForParts { length })
            }
            Stage::AskForParts { .. } => {
                let parts = Parts::read(bytes)?;
                self.kinds = parts.kinds;
                self.setup = parts.setup;
                match parts.key_part {
                    Some(key_part) => self.key_part = key_part,
                    // A keyboard without a channel for its keys, or a hub without one for its news.
                    None if parts.kinds.has_keyboard() || self.is_hub() => return None,
                    None => {}
                }
                Some(Stage::OpenKeyChannel)
            }
            Stage::AskForPorts => {
                self.hub = Some(HubFacts::read(bytes)?);
                Some(Stage::SayItIsHub)
            }
            _ => None,
        }
    }

    /// The step under way was not answered in time.
    pub(super) fn is_overdue(&mut self) -> Progress {
        match self.stage {
            Stage::AskForChangesOnly
            | Stage::ClearAfterChangesOnly
            | Stage::SetLights
            | Stage::ClearAfterLights => {
                self.is_silent = true;
                self.stage = Stage::HandOverReports;
                Progress::GoesOn
            }
            _ => Progress::Failed(self.failure(Reason::NoAnswer)),
        }
    }

    /// The step under way has failed.
    pub(super) fn failure(&self, reason: Reason) -> Failure {
        Failure {
            step: self.words(),
            reason,
            code: None,
        }
    }
}
