//! One try to make a device ready, step by step.
//!
//! A new device is known by nothing but the port it is plugged into. Before its keys can type it
//! needs an address, it must say what it is, and it must be told how to send its keys. Each step is
//! one order to the controller. What is answered decides which comes next, and any step can fail.
//!
//! The order of the steps is the one of the standards: "xHCI" 1.2, section 4.3, for everything up
//! to the setup, and HID 1.11, section 7.2, for what a keyboard is told.

use super::descriptions::{
    self, DEVICE_BYTES, FIRST_BYTES, KeyPart, Kinds, Parts, SETUP_HEAD_BYTES,
};
use super::entries::PortState;
use super::findings::{Failure, Reason};
use super::{Answer, Moment, Order, Place, Speed};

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
    /// Switches its lights off. Some keyboards send nothing until their lights were set.
    SetLights,
    /// The same as after "changes only".
    ClearAfterLights,
    /// Hands over the empty reports, the last step.
    HandOverReports,
}

impl Stage {
    /// The step in words, as the test copy shows it.
    fn words(self) -> &'static str {
        match self {
            Stage::ResetPort | Stage::PortComesBack { .. } => "resetting the port",
            Stage::AskForNumber => "asking for a device number",
            Stage::GiveAddress => "giving it an address",
            Stage::AskForMessageSize => "asking for its message size",
            Stage::SetMessageSize => "setting its message size",
            Stage::AskWhatItIs => "asking what it is",
            Stage::AskForLengthOfParts | Stage::AskForParts { .. } => "asking for its parts",
            Stage::OpenKeyChannel => "opening its key channel",
            Stage::ChooseSetup => "choosing its setup",
            Stage::AskForSimpleForm => "asking for the simple form",
            Stage::AskForChangesOnly | Stage::ClearAfterChangesOnly => "asking for changes only",
            Stage::SetLights | Stage::ClearAfterLights | Stage::HandOverReports => {
                "setting its lights"
            }
        }
    }
}

/// What a try has come to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Progress {
    /// It is not over.
    GoesOn,
    /// The device is no keyboard minos can read, and is not asked anything more.
    NotReadable,
    /// Its keys type.
    Ready,
    /// A step failed.
    Failed(Failure),
}

/// One try.
#[derive(Debug)]
pub(super) struct DeviceSteps {
    /// The port the device is plugged into.
    pub(super) port: u8,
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
    /// The part that is a keyboard.
    key_part: KeyPart,
    /// Whether it left a request without an answer. Then its control channel is left alone.
    pub(super) is_silent: bool,
}

impl DeviceSteps {
    /// Begins a try. A USB 3 port switches itself on and needs no reset, unless it got stuck.
    pub(super) fn new(
        (port, state): (u8, PortState),
        place: Place,
        needs_reset: bool,
        is_first: bool,
    ) -> Self {
        let mut steps = DeviceSteps {
            port,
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
            is_silent: false,
        };
        if !needs_reset {
            steps.port_is_on(state);
        }
        steps
    }

    /// The step under way, in words.
    pub(super) fn words(&self) -> &'static str {
        self.stage.words()
    }

    /// The channel its keys come through.
    pub(super) fn key_channel(&self) -> u8 {
        self.key_part.channel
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
    /// took too long.
    pub(super) fn next_order(&self, now: Moment) -> Result<Option<Order>, Failure> {
        if now < self.rest_until {
            return Ok(None);
        }
        let &DeviceSteps {
            port,
            place,
            device,
            message_size,
            setup,
            key_part,
            ..
        } = self;
        let ask = |request| Order::Ask { place, request };
        // A request of the sort only keyboards and their like know ("SET_..." of HID 7.2), to the
        // part that is the keyboard. `what` and `value` are the standard's numbers.
        let tell_keyboard = |what, value: [u8; 2], byte: Option<u8>| Order::Tell {
            place,
            request: [
                0x21,
                what,
                value[0],
                value[1],
                key_part.part,
                0,
                u8::from(byte.is_some()),
                0,
            ],
            byte,
        };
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
                interval: key_part.interval,
                speed: self.known_speed(),
            },
            // "SET_CONFIGURATION" (USB 2.0, 9.4.7).
            Stage::ChooseSetup => Order::Tell {
                place,
                request: [0x00, 9, setup, 0, 0, 0, 0, 0],
                byte: None,
            },
            // "SET_PROTOCOL", value 0: the simple form (HID 7.2.6).
            Stage::AskForSimpleForm => tell_keyboard(0x0b, [0, 0], None),
            // "SET_IDLE", value 0: never without a change (HID 7.2.4).
            Stage::AskForChangesOnly => tell_keyboard(0x0a, [0, 0], None),
            // "SET_REPORT", kind 2: what goes to the keyboard. In the simple form that is one byte
            // with a bit for each light (HID 7.2.2, B.1).
            Stage::SetLights => tell_keyboard(0x09, [0, 2], Some(0)),
            Stage::ClearAfterChangesOnly | Stage::ClearAfterLights => Order::ClearRefusal { place },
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
            (Stage::ChooseSetup, Answer::Done) => Stage::AskForSimpleForm,
            (Stage::AskForSimpleForm, Answer::Done) => Stage::AskForChangesOnly,
            (Stage::HandOverReports, Answer::Done) => return Progress::Ready,
            (_, Answer::Bytes(bytes)) => match self.read(bytes) {
                Some(next) => next,
                None => return Progress::Failed(self.failure(Reason::Senseless)),
            },
            _ => return Progress::Failed(self.failure(Reason::Senseless)),
        };
        if next == Stage::OpenKeyChannel && !self.kinds.has_keyboard() {
            return Progress::NotReadable;
        }
        self.stage = next;
        Progress::GoesOn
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
                    // A keyboard without a channel for its keys.
                    None if parts.kinds.has_keyboard() => return None,
                    None => {}
                }
                Some(Stage::OpenKeyChannel)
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
