//! What minos does with one USB controller, step by step: takes it over from the firmware, resets
//! it, starts it, and then looks after its ports and the devices in them, for as long as minos
//! runs.
//!
//! It is a plain list of steps. Whenever the kernel asks for the next order, this file says which
//! it is, and it goes on once the answer has come or the time for it is over. Nothing here waits
//! in place, so all controllers go on side by side. The numbers in brackets are sections of the
//! standard ("xHCI" 1.2).

use super::device_steps::{DeviceSteps, Progress};
use super::entries::PortState;
use super::findings::{ControllerResult, DeviceResult, Failure, Findings, Reason};
use super::reports::Keys;
use super::{
    Answer, ControllerState, KeySource, MOST_PLACES, Moment, News, Order, PROMPT_LIMIT, Place,
    PortNumber, PortSet, Step, StepSubject,
};

/// How long the firmware may take to let go (4.22.1). Then minos takes the controller by force.
const FIRMWARE_LIMIT: Moment = 1000;
/// How long a controller may take until it is ready to be stopped.
const READY_LIMIT: Moment = 1000;
/// How long it may take to stop. The standard says 16 ms (5.4.1), but some need longer.
const STOP_LIMIT: Moment = 100;
/// How long a reset may take, until the controller is ready again.
const RESET_LIMIT: Moment = 5000;
/// How long any question to a device and any order to the controller may take (USB 2.0, 9.2.6.4).
const ORDER_LIMIT: Moment = 500;
/// How long the controller may take to give an order back (4.6.1.2).
const TAKE_BACK_LIMIT: Moment = 5000;
/// How long minos waits for a device to show up again after the reset of its controller.
const COME_BACK_LIMIT: Moment = 500;
/// How long a device that shows up later must stay plugged in before minos tries it. A plug makes
/// and loses contact a few times while it is pushed in.
const STEADY: Moment = 100;
/// How long a device is left alone after a try that failed.
const REST_BEFORE_NEXT_TRY: Moment = 100;
/// How often each device is tried.
const MOST_TRIES: u8 = 3;
/// A device that was gone for less than this is the same one, and its failed tries still count.
/// Else one that drops off at each reset would be tried without end.
const SAME_DEVICE: Moment = 1000;
/// How often in a row reading a keyboard is begun anew after it went wrong.
const MOST_READING_FAILURES: u8 = 3;
/// How long minos waits before each of these, so that a short disturbance does not use them up.
const REST_BEFORE_READING_ON: Moment = 100;

/// The steps of a controller, in their order. Those that wait ask for the controller's state again
/// and again.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd)]
enum Stage {
    /// It is an older kind, which minos does not use.
    NotUsed,
    /// Lets it answer and reach memory.
    AllowAccess,
    /// Asks the firmware to let go of it.
    AskFirmware,
    /// Waits until it has.
    FirmwareLetsGo,
    /// Takes it, whether the firmware has let go or not.
    Take,
    /// Waits until it is ready. Until then nothing but its state may be touched (4.2).
    ReadyToStop,
    /// Notes which ports have something plugged in.
    NotePorts,
    /// Stops it.
    Stop,
    /// Waits until it has.
    Stops,
    /// It has stopped. Waits until all others have too and the kernel can hand out memory.
    HasStopped,
    /// Resets it.
    Reset,
    /// Waits until the reset is over (5.4.1).
    ResetEnds,
    /// Waits until it is ready again.
    ReadyAgain,
    /// Gives it its lists and starts it.
    Start,
    /// Waits until it runs.
    Starts,
    /// It runs. From here on its ports and devices are looked after.
    Runs,
    /// It failed. Reads its raw state for the photo.
    FailedReadState,
    /// Then stops it.
    FailedStop,
    /// And takes away its access to memory, whatever it does now.
    FailedCutOff,
    /// minos has no more to do with it.
    Failed,
}

impl Stage {
    /// The step in words, as the test copy shows it.
    fn words(self) -> &'static str {
        match self {
            Stage::NotUsed
            | Stage::AllowAccess
            | Stage::AskFirmware
            | Stage::FirmwareLetsGo
            | Stage::Take => "asking the firmware to let go",
            Stage::ReadyToStop | Stage::ReadyAgain => WAITING_UNTIL_READY,
            Stage::NotePorts | Stage::Stop | Stage::Stops | Stage::HasStopped => "stopping it",
            Stage::Reset | Stage::ResetEnds => "resetting it",
            Stage::Start | Stage::Starts => "starting it",
            Stage::Runs
            | Stage::FailedReadState
            | Stage::FailedStop
            | Stage::FailedCutOff
            | Stage::Failed => "waiting for its ports",
        }
    }
}

/// The words for both times minos waits until a controller is ready.
const WAITING_UNTIL_READY: &str = "waiting until it is ready";
/// The words while an order that hangs is taken back.
const TAKING_BACK: &str = "taking back an order";

/// What minos knows about a port.
#[derive(Clone, Copy, Debug)]
struct Port {
    /// Its state, as last told.
    state: PortState,
    /// Whether a change of what is plugged in was already dealt with, and is only still marked
    /// because the note was not taken yet.
    is_change_known: bool,
    /// How many tries of the device in it have failed.
    failed_tries: u8,
    /// Whether minos has finished with that device.
    is_settled: bool,
    /// Whether an order for that device hung the controller. Then it is tried after all others.
    has_hung: bool,
    /// The device is not tried before this moment.
    not_before: Moment,
    /// When the last device was pulled out.
    left_at: Moment,
}

impl Port {
    /// Nothing is known.
    const UNKNOWN: Port = Port {
        state: PortState(0),
        is_change_known: false,
        failed_tries: 0,
        is_settled: false,
        has_hung: false,
        not_before: 0,
        left_at: 0,
    };

    /// Whether a device in it still has to be tried.
    fn is_waiting(&self) -> bool {
        self.state.has_device() && !self.is_settled
    }
}

/// What minos knows about a place: one try of a device, whose number the controller still holds.
#[derive(Clone, Copy, Debug)]
struct Slot {
    /// Whether the controller may still write to the memory of this place. That ends only when it
    /// has confirmed that it let go of the device, or when it was reset. If it never confirms it,
    /// the place is given up for good.
    is_held: bool,
    /// The number the controller gave the device. 0 if there is none any more.
    device: u8,
    /// The port it is plugged into.
    port: u8,
    /// Whether its number is to be given back.
    is_over: bool,
    /// The channel its keys come through. 0 unless it is a keyboard minos reads.
    key_channel: u8,
    /// Whether it once left a request without an answer. Then it gets no other.
    is_silent: bool,
    /// How often in a row reading its keys went wrong.
    failures: u8,
    /// What is still to be done before its keys come again.
    repair: Repair,
}

impl Slot {
    /// No device, and free for the next one.
    const EMPTY: Slot = Slot {
        is_held: false,
        device: 0,
        port: 0,
        is_over: false,
        key_channel: 0,
        is_silent: false,
        failures: 0,
        repair: Repair::None,
    };
}

/// How a key channel that stopped is made to work again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Repair {
    /// Nothing is wrong.
    None,
    /// Tells the device that its refusal is over, but not before this moment. Both sides count
    /// messages, and this makes the device begin anew, as the controller will (4.6.8).
    TellDevice(Moment),
    /// It refused that too: makes its control channel usable again.
    ClearControlChannel,
    /// Makes the controller read the channel again.
    ReadOn,
}

/// Whom an order is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum For {
    /// The try under way.
    Try,
    /// Repairing the key channel of the device in this place.
    Repair(Place),
    /// Giving back the number of the device that was in this place.
    GiveBack(Place),
    /// Nobody waits for how it ends.
    Nobody,
}

/// An order that takes time.
#[derive(Clone, Copy, Debug)]
struct UnderWay {
    /// The order.
    order: Order,
    /// Whom it is for.
    owner: For,
    /// When it was given.
    since: Moment,
}

/// What a controller's steps need from outside each time: the time, and where they report to.
pub(super) struct Around<'a> {
    /// The time.
    pub(super) now: Moment,
    /// What was found.
    pub(super) findings: &'a mut Findings,
    /// The keys of all keyboards.
    pub(super) keys: &'a mut Keys,
}

/// The steps of one controller.
#[derive(Debug)]
pub(super) struct ControllerSteps {
    /// Its number, from 1.
    number: u8,
    /// The step under way.
    stage: Stage,
    /// When that began.
    stage_since: Moment,
    /// The order that is answered at once, until that answer has come.
    at_once: Option<Order>,
    /// The order that takes time.
    under_way: Option<UnderWay>,
    /// The order under way hangs. Its controller's raw state is read, then it is taken back.
    hangs: bool,
    /// The order under way has to be taken back next.
    must_take_back: bool,
    /// Whether the controller has stopped or was cut off, so that it cannot write to memory while
    /// that is being shared out.
    has_stopped: bool,
    /// Whether it was reset once more because an order could not even be taken back.
    was_reset_again: bool,
    /// Whether it hung again after that. Then it only delivers what its keyboards send.
    takes_no_orders: bool,
    /// Whether it may be told to stop when it fails. Not while it is not ready or being reset.
    may_be_stopped: bool,
    /// How many ports it has.
    port_count: u8,
    /// Its ports for USB 3 devices.
    usb_3_ports: PortSet,
    /// Its ports. Number 0 does not exist.
    ports: [Port; 256],
    /// The ports whose news has to be noted.
    ports_with_news: PortSet,
    /// The ports that had a device before the reset and have none yet.
    expected: PortSet,
    /// When something changed at a port last.
    last_port_news: Moment,
    /// The places, one for each try.
    slots: [Slot; MOST_PLACES],
    /// The try under way. The standard allows only one device without an address (4.3.4).
    trying: Option<DeviceSteps>,
    /// Whether the device being tried was pulled out.
    is_tried_one_gone: bool,
    /// A try that has just failed: its port, and why. The port's raw state is still to be read.
    failed_try: Option<(u8, Failure)>,
    /// The step shown last.
    step: Step,
}

impl ControllerSteps {
    /// One that does not exist, or that minos does not use.
    pub(super) const NOT_USED: ControllerSteps = ControllerSteps {
        number: 0,
        stage: Stage::NotUsed,
        stage_since: 0,
        at_once: None,
        under_way: None,
        hangs: false,
        must_take_back: false,
        has_stopped: true,
        was_reset_again: false,
        takes_no_orders: false,
        may_be_stopped: false,
        port_count: 0,
        usb_3_ports: PortSet::EMPTY,
        ports: [Port::UNKNOWN; 256],
        ports_with_news: PortSet::EMPTY,
        expected: PortSet::EMPTY,
        last_port_news: 0,
        slots: [Slot::EMPTY; MOST_PLACES],
        trying: None,
        is_tried_one_gone: false,
        failed_try: None,
        step: Step {
            subject: StepSubject::Controller(0),
            words: "",
        },
    };

    /// minos will use this controller.
    pub(super) fn begin(&mut self, number: u8) {
        self.number = number;
        self.stage = Stage::AllowAccess;
        self.has_stopped = false;
        self.show_own_step();
    }

    // What others may ask.

    /// The step shown last.
    pub(super) fn step(&self) -> Step {
        self.step
    }

    /// Whether it has stopped or was cut off.
    pub(super) fn has_stopped(&self) -> bool {
        self.has_stopped
    }

    /// Whether it runs.
    pub(super) fn runs(&self) -> bool {
        self.stage == Stage::Runs
    }

    /// When something changed at one of its ports last.
    pub(super) fn last_port_news(&self) -> Moment {
        self.last_port_news
    }

    /// Whether minos has tried everything it can with this controller and the devices on it.
    pub(super) fn is_all_tried(&self, now: Moment) -> bool {
        match self.stage {
            Stage::NotUsed | Stage::Failed => true,
            Stage::Runs => {
                self.trying.is_none()
                    && self.failed_try.is_none()
                    && self.ports_with_news.is_empty()
                    && !self.is_expecting(now)
                    && !self.has_waiting_port()
            }
            _ => false,
        }
    }

    /// Whether an order is being taken back, or will be next. If the controller does not give it
    /// back, its reset follows, and no keyboard on it is ready any more.
    pub(super) fn is_taking_back(&self) -> bool {
        let takes_back = |under_way: UnderWay| under_way.order == Order::TakeBack;
        self.hangs || self.must_take_back || self.under_way.is_some_and(takes_back)
    }

    /// Whether a device that was there before the reset may still come back.
    fn is_expecting(&self, now: Moment) -> bool {
        !self.expected.is_empty() && now < self.stage_since + COME_BACK_LIMIT
    }

    /// Whether a device still has to be tried, and can be.
    fn has_waiting_port(&self) -> bool {
        self.can_try() && self.port_numbers().any(|port| self.port(port).is_waiting())
    }

    /// Whether one more try is possible: there is a free place, and the controller takes orders.
    fn can_try(&self) -> bool {
        self.free_place().is_some() && !self.takes_no_orders
    }

    /// The first free place. Always the first, so that the same few places, and the memory that
    /// belongs to them, serve however often something is plugged in.
    fn free_place(&self) -> Option<Place> {
        let index = self.slots.iter().position(|slot| !slot.is_held)?;
        Some(Place(index as u8))
    }

    /// The numbers of its ports.
    fn port_numbers(&self) -> impl Iterator<Item = u8> + use<> {
        1..=self.port_count
    }

    /// A port.
    fn port(&self, port: u8) -> &Port {
        &self.ports[usize::from(port)]
    }

    /// A port, to change what is known about it.
    fn port_mut(&mut self, port: u8) -> &mut Port {
        &mut self.ports[usize::from(port)]
    }

    /// The port whose keyboard is in a place, if there is one.
    pub(super) fn keyboard_port(&self, place: Place) -> Option<u8> {
        let slot = self.slots.get(usize::from(place.0))?;
        (slot.key_channel != 0).then_some(slot.port)
    }

    /// The name of the keyboard in a place, for the keys that come from it.
    fn key_source(&self, place: Place) -> KeySource {
        KeySource::Usb {
            controller: self.number,
            place,
        }
    }

    // The next order.

    /// The next order, if there is anything to do.
    pub(super) fn next_order(
        &mut self,
        memory_is_ready: bool,
        around: &mut Around,
    ) -> Option<Order> {
        if self.at_once.is_some() {
            return None; // Its answer comes before anything else.
        }
        if !self.has_stopped && self.stage < Stage::HasStopped && around.now >= PROMPT_LIMIT {
            self.fail(Reason::NoAnswer, around);
        }
        let order = match self.stage {
            Stage::NotUsed | Stage::Failed => return None,
            Stage::HasStopped if !memory_is_ready => return None,
            Stage::HasStopped => {
                self.enter(Stage::Reset, around.now);
                Order::Reset
            }
            Stage::AllowAccess => Order::AllowAccess,
            Stage::AskFirmware => Order::AskFirmwareToLetGo,
            Stage::Take => Order::Take,
            Stage::NotePorts => Order::ReadAllPorts,
            Stage::Stop | Stage::FailedStop => Order::Stop,
            Stage::Reset => Order::Reset,
            Stage::Start => Order::SetUpAndStart,
            Stage::FailedCutOff => Order::CutOff,
            Stage::FirmwareLetsGo
            | Stage::ReadyToStop
            | Stage::Stops
            | Stage::ResetEnds
            | Stage::ReadyAgain
            | Stage::Starts
            | Stage::FailedReadState => Order::ReadState,
            Stage::Runs => return self.next_while_it_runs(around),
        };
        self.at_once = Some(order);
        Some(order)
    }

    /// Goes to the next step.
    fn enter(&mut self, stage: Stage, now: Moment) {
        self.stage = stage;
        self.stage_since = now;
        self.show_own_step();
    }

    /// Shows a step of the controller itself.
    fn show_own_step(&mut self) {
        self.step = Step {
            subject: StepSubject::Controller(self.number),
            words: self.stage.words(),
        };
    }

    /// The controller failed at the step under way. What was typed on its keyboards is let go.
    fn fail(&mut self, reason: Reason, around: &mut Around) {
        self.fail_at(self.stage.words(), reason, around);
    }

    /// The controller failed at this step.
    fn fail_at(&mut self, step: &'static str, reason: Reason, around: &mut Around) {
        let failure = Failure {
            step,
            reason,
            code: None,
        };
        around.findings.controller_failed(self.number, failure);
        self.forget_devices(around);
        self.stage = Stage::FailedReadState;
    }

    /// Forgets all that was under way and all devices, as after a reset. Their keys come up.
    fn forget_devices(&mut self, around: &mut Around) {
        for place in (0..MOST_PLACES as u8).map(Place) {
            if self.keyboard_port(place).is_some() {
                around.keys.let_go_of_all(self.key_source(place));
            }
        }
        self.under_way = None;
        self.hangs = false;
        self.must_take_back = false;
        self.trying = None;
        self.is_tried_one_gone = false;
        self.failed_try = None;
        self.ports_with_news = PortSet::EMPTY;
        self.slots = [Slot::EMPTY; MOST_PLACES];
    }

    /// The next order of a controller that runs. What is most urgent comes first.
    fn next_while_it_runs(&mut self, around: &mut Around) -> Option<Order> {
        let now = around.now;
        if let Some(port) = self.ports_with_news.first() {
            return self.give_at_once(Order::ClearPortNews { port });
        }
        if self.failed_try.is_some() {
            return self.give_at_once(Order::ReadAllPorts);
        }
        if self.takes_no_orders {
            return None;
        }
        if self.must_take_back {
            self.must_take_back = false;
            self.step = Step {
                subject: StepSubject::Controller(self.number),
                words: TAKING_BACK,
            };
            return self.give(Order::TakeBack, For::Nobody, now);
        }
        if let Some(under_way) = self.under_way {
            return self.watch(under_way, around);
        }
        if let Some((place, device)) = self.take_device_to_give_back() {
            let order = Order::GiveBack {
                place: Some(place),
                device,
            };
            return self.give(order, For::GiveBack(place), now);
        }
        if let Some((place, order)) = self.next_repair(now) {
            return self.give(order, For::Repair(place), now);
        }
        self.next_of_try(around)
    }

    /// Gives an order that is answered at once.
    fn give_at_once(&mut self, order: Order) -> Option<Order> {
        self.at_once = Some(order);
        Some(order)
    }

    /// Gives an order that takes time.
    fn give(&mut self, order: Order, owner: For, now: Moment) -> Option<Order> {
        self.under_way = Some(UnderWay {
            order,
            owner,
            since: now,
        });
        Some(order)
    }

    /// Looks whether the order under way has had its time.
    fn watch(&mut self, under_way: UnderWay, around: &mut Around) -> Option<Order> {
        let UnderWay {
            order,
            owner,
            since,
        } = under_way;
        let time = around.now.saturating_sub(since);
        match order {
            Order::TakeBack => {
                if time >= TAKE_BACK_LIMIT {
                    self.cannot_take_back(around);
                }
                None
            }
            _ if time < ORDER_LIMIT => None,
            // The device is silent, the controller is not: it is enough to forget the question.
            Order::Ask { .. } | Order::Tell { .. } => {
                self.is_overdue(owner, around);
                self.give(Order::TakeBack, For::Nobody, around.now)
            }
            _ => {
                self.hangs = true;
                self.give_at_once(Order::ReadState)
            }
        }
    }

    /// An order hangs, and its controller's state at that moment is known.
    fn controller_hangs(&mut self, state: ControllerState, around: &mut Around) {
        self.hangs = false;
        let Some(UnderWay { owner, .. }) = self.under_way.take() else {
            return;
        };
        around.findings.change_controller(self.number, |finding| {
            finding.raw_state = Some(state);
        });
        let port = match owner {
            For::Try => self.trying.as_ref().map(|steps| steps.port),
            For::Repair(place) => self.keyboard_port(place),
            For::GiveBack(_) | For::Nobody => None,
        };
        if let Some(port) = port {
            self.port_mut(port).has_hung = true;
        }
        if state.is_silent {
            return self.fail(Reason::ControllerSilent, around);
        }
        self.is_overdue(owner, around);
        self.must_take_back = true;
    }

    /// Tells whoever waits that no answer has come in time.
    fn is_overdue(&mut self, owner: For, around: &mut Around) {
        match owner {
            For::Try => {
                if let Some(steps) = &mut self.trying {
                    let progress = steps.is_overdue();
                    self.go_on_with_try(progress, around);
                }
            }
            For::Repair(place) => {
                let slot = &mut self.slots[usize::from(place.0)];
                if slot.repair == Repair::ReadOn {
                    self.give_keyboard_up(place, Reason::NoAnswer, around);
                } else {
                    slot.is_silent = true;
                    slot.repair = Repair::ReadOn;
                }
            }
            // Its place stays held for good: the controller may still write there.
            For::GiveBack(_) | For::Nobody => {}
        }
    }

    /// The controller does not even give an order back. Only a reset helps then (4.6.1.2), and that
    /// is tried once. All devices must be made ready again after it, the one that hung last. So if
    /// it hangs once more, the keyboards are ready by then: they go on typing, and the controller
    /// gets no further orders.
    fn cannot_take_back(&mut self, around: &mut Around) {
        if self.was_reset_again {
            if (0..MOST_PLACES as u8).any(|place| self.keyboard_port(Place(place)).is_some()) {
                self.takes_no_orders = true;
                self.under_way = None;
            } else {
                self.fail_at(TAKING_BACK, Reason::NoAnswer, around);
            }
            return;
        }
        self.was_reset_again = true;
        self.forget_devices(around);
        // Whether they come back is not known yet. Until one does, this is true of it.
        around
            .findings
            .keyboards_stop(self.number, Reason::PortDidNotComeBack);
        for port in self.port_numbers() {
            let known = *self.port(port);
            if known.state.has_device() {
                self.expected.add(port);
            }
            *self.port_mut(port) = Port {
                has_hung: known.has_hung,
                ..Port::UNKNOWN
            };
        }
        self.enter(Stage::Stop, around.now);
    }

    // The answers.

    /// How an order ended.
    pub(super) fn take_answer(&mut self, answer: Answer, around: &mut Around) {
        if let Some(order) = self.at_once.take() {
            self.take_answer_at_once(order, answer, around);
        } else if !self.hangs
            && let Some(UnderWay { owner, .. }) = self.under_way.take()
        {
            match owner {
                For::Try => {
                    if let Some(steps) = &mut self.trying {
                        let had_number = steps.device != 0;
                        let progress = steps.take_answer(answer, around.now);
                        if !had_number && steps.device != 0 {
                            self.take_place();
                        }
                        self.go_on_with_try(progress, around);
                    }
                }
                For::Repair(place) => self.go_on_with_repair(place, answer, around),
                // The controller confirms that it is done with the memory of the place (4.6.4).
                // Anything but that leaves the place held for good.
                For::GiveBack(place) => {
                    if answer == Answer::Done {
                        self.slots[usize::from(place.0)].is_held = false;
                    }
                }
                For::Nobody => {}
            }
        }
        // Else nobody waits for it: some controllers say things twice.
    }

    /// How an order ended that is answered at once.
    fn take_answer_at_once(&mut self, order: Order, answer: Answer, around: &mut Around) {
        let now = around.now;
        match (self.stage, answer) {
            // Of a controller that failed only its state still counts.
            (Stage::FailedReadState, _) => {
                if let Answer::State(state) = answer {
                    around.findings.change_controller(self.number, |finding| {
                        finding.raw_state = Some(state);
                    });
                }
                self.stage = if self.may_be_stopped {
                    Stage::FailedStop
                } else {
                    Stage::FailedCutOff
                };
            }
            (Stage::FailedStop, _) => self.stage = Stage::FailedCutOff,
            (Stage::FailedCutOff, _) => {
                self.stage = Stage::Failed;
                self.has_stopped = true;
            }

            (Stage::Runs, _) => self.take_answer_while_it_runs(order, answer, around),

            (_, Answer::Refused(code)) => self.fail(Reason::of_code(code), around),
            (_, Answer::NotPossible(why)) => self.fail(Reason::of_kernel(why), around),
            (_, Answer::State(state)) => self.wait_for(state, around),

            (Stage::AllowAccess, Answer::Done) => self.enter(Stage::AskFirmware, now),
            (Stage::AskFirmware, Answer::Done) => self.enter(Stage::FirmwareLetsGo, now),
            (Stage::Take, Answer::Done) => self.enter(Stage::ReadyToStop, now),
            (Stage::NotePorts, Answer::Ports(states)) => {
                let mut in_use = PortSet::EMPTY;
                for (port, _) in (1..=u8::MAX)
                    .zip(states)
                    .filter(|(_, state)| state.has_device())
                {
                    in_use.add(port);
                }
                self.expected = in_use;
                around.findings.change_controller(self.number, |finding| {
                    finding.used_before = in_use;
                });
                self.enter(Stage::Stop, now);
            }
            (Stage::Stop, Answer::Done) => self.enter(Stage::Stops, now),
            (Stage::Reset, Answer::Done) => {
                self.may_be_stopped = false;
                self.enter(Stage::ResetEnds, now);
            }
            (
                Stage::Start,
                Answer::Started {
                    port_count,
                    usb_3_ports,
                },
            ) => {
                self.port_count = port_count;
                self.usb_3_ports = usb_3_ports;
                self.enter(Stage::Starts, now);
            }
            _ => self.fail(Reason::Senseless, around),
        }
    }

    /// Looks whether the controller has reached the state the step under way waits for.
    fn wait_for(&mut self, state: ControllerState, around: &mut Around) {
        let now = around.now;
        if state.is_silent {
            return self.fail(Reason::ControllerSilent, around);
        }
        let (is_reached, limit) = match self.stage {
            Stage::FirmwareLetsGo => (!state.firmware_holds_it, FIRMWARE_LIMIT),
            Stage::ReadyToStop => (state.is_ready, READY_LIMIT),
            Stage::Stops => (state.is_stopped, STOP_LIMIT),
            Stage::ResetEnds => (!state.is_resetting, RESET_LIMIT),
            Stage::ReadyAgain => (state.is_ready, RESET_LIMIT),
            Stage::Starts => (!state.is_stopped, ORDER_LIMIT),
            _ => return,
        };
        let is_too_late = now.saturating_sub(self.stage_since) >= limit;
        match self.stage {
            // Whether it was asked in vain or not, minos takes it now.
            Stage::FirmwareLetsGo if is_reached || is_too_late => self.enter(Stage::Take, now),
            Stage::Starts if state.is_broken => self.fail(Reason::ControllerBroken, around),
            _ if !is_reached => {
                if is_too_late {
                    self.fail(Reason::NoAnswer, around);
                }
            }
            Stage::ReadyToStop => {
                self.may_be_stopped = true;
                self.enter(Stage::NotePorts, now);
            }
            Stage::Stops => {
                self.has_stopped = true;
                self.enter(Stage::HasStopped, now);
            }
            Stage::ResetEnds => {
                // Both waits together have one limit, so the time goes on from the reset.
                let since = self.stage_since;
                self.enter(Stage::ReadyAgain, since);
            }
            Stage::ReadyAgain => {
                self.may_be_stopped = true;
                self.enter(Stage::Start, now);
            }
            Stage::Starts => {
                let port_count = self.port_count;
                around.findings.change_controller(self.number, |finding| {
                    finding.result = ControllerResult::Ready { port_count };
                });
                // Each port is looked at once. That also clears what the reset itself changed;
                // else the port would send no news later (4.19.2).
                for port in self.port_numbers() {
                    self.ports_with_news.add(port);
                }
                self.last_port_news = now;
                self.enter(Stage::Runs, now);
            }
            _ => {}
        }
    }

    /// How an order ended that is answered at once, of a controller that runs.
    fn take_answer_while_it_runs(&mut self, order: Order, answer: Answer, around: &mut Around) {
        match (order, answer) {
            (Order::ClearPortNews { port }, answer) => {
                self.ports_with_news.remove(port);
                if let Answer::Port(state) = answer {
                    self.port_told(port, state, around);
                    self.port_mut(port).is_change_known = false;
                }
            }
            (Order::ReadState, Answer::State(state)) => self.controller_hangs(state, around),
            (Order::ReadState, _) => self.controller_hangs(ControllerState::default(), around),
            (Order::ReadAllPorts, answer) => {
                if let Some((port, failure)) = self.failed_try.take() {
                    let state = match answer {
                        Answer::Ports(states) => states
                            .get(usize::from(port) - 1)
                            .copied()
                            .unwrap_or_default(),
                        _ => self.port(port).state,
                    };
                    let result = DeviceResult::Failed {
                        failure,
                        port: state,
                    };
                    around
                        .findings
                        .device_result(self.number, port, result, around.now);
                }
            }
            (Order::ResetPort { .. }, answer) => {
                if let Some(steps) = &mut self.trying {
                    let progress = steps.take_answer(answer, around.now);
                    self.go_on_with_try(progress, around);
                }
            }
            _ => {}
        }
    }

    // The news.

    /// The controller has something to say by itself.
    pub(super) fn take_news(&mut self, news: News, around: &mut Around) {
        if self.stage != Stage::Runs {
            return;
        }
        match news {
            News::Port { port, state } => {
                if (1..=self.port_count).contains(&port) {
                    self.last_port_news = around.now;
                    self.port_told(port, state, around);
                    self.port_mut(port).is_change_known |= state.has_device_news();
                    self.ports_with_news.add(port);
                }
            }
            News::Report { place, bytes } => {
                if let Some(port) = self.keyboard_port(place) {
                    self.slots[usize::from(place.0)].failures = 0;
                    around.keys.add_report(self.key_source(place), bytes);
                    around.findings.report(self.number, port, bytes);
                }
            }
            News::ReadingStopped { place, code } => self.reading_stopped(place, code, around),
            News::Broken(state) => {
                let reason = if state.is_silent {
                    Reason::ControllerSilent
                } else {
                    Reason::ControllerBroken
                };
                self.may_be_stopped = !state.is_silent;
                self.fail(reason, around);
                around.findings.change_controller(self.number, |finding| {
                    finding.raw_state = Some(state);
                });
                // Its state is known, so it need not be read again.
                self.stage = if self.may_be_stopped {
                    Stage::FailedStop
                } else {
                    Stage::FailedCutOff
                };
            }
        }
    }

    /// The state of a port was told. Finds out whether something was plugged in or pulled out.
    fn port_told(&mut self, port: u8, state: PortState, around: &mut Around) {
        let known = self.port_mut(port);
        let had_device = known.state.has_device();
        let was_changed = state.has_device_news() && !known.is_change_known;
        known.state = state;
        if let Some(steps) = &mut self.trying
            && steps.port == port
            && steps.is_port_being_reset()
        {
            // The reset itself may make the device come and go.
            return steps.port_changed(state, around.now);
        }
        if had_device && (was_changed || !state.has_device()) {
            self.device_left(port, around);
        }
        if state.has_device() && (was_changed || !had_device) {
            self.device_came(port, around);
        }
    }

    /// A device was plugged in, or shows up after the reset of its controller.
    fn device_came(&mut self, port: u8, around: &mut Around) {
        let now = around.now;
        let was_expected = self.expected.contains(port) && self.is_expecting(now);
        self.expected.remove(port);
        let known = self.port_mut(port);
        if now.saturating_sub(known.left_at) >= SAME_DEVICE {
            known.failed_tries = 0;
        }
        known.is_settled = known.failed_tries >= MOST_TRIES;
        known.not_before = if was_expected { now } else { now + STEADY };
        if !known.is_settled {
            around.findings.device_came(self.number, port);
        }
    }

    /// A device was pulled out. Its keys come up, and its number goes back.
    fn device_left(&mut self, port: u8, around: &mut Around) {
        let known = self.port_mut(port);
        known.left_at = around.now;
        known.has_hung = false;
        around.findings.device_left(self.number, port);
        for place in (0..MOST_PLACES as u8).map(Place) {
            let slot = &mut self.slots[usize::from(place.0)];
            if slot.port == port && slot.device != 0 {
                slot.is_over = true;
                if core::mem::take(&mut slot.key_channel) != 0 {
                    around.keys.let_go_of_all(self.key_source(place));
                }
            }
        }
        if self.trying.as_ref().is_some_and(|steps| steps.port == port) {
            self.is_tried_one_gone = true;
        }
    }

    // Trying devices.

    /// The next order of the try under way, or of the next one.
    fn next_of_try(&mut self, around: &mut Around) -> Option<Order> {
        let now = around.now;
        if self.trying.is_none() {
            let Some(port) = self.next_port_to_try(now) else {
                if self.is_expecting(now) && !self.has_waiting_port() {
                    self.show_own_step();
                }
                return None;
            };
            let Port {
                state,
                failed_tries,
                ..
            } = *self.port(port);
            let needs_reset = !self.usb_3_ports.contains(port) || !state.is_on();
            around
                .findings
                .change_device(self.number, port, |device| device.is_listed = true);
            let place = self.free_place()?;
            self.trying = Some(DeviceSteps::new(
                (port, state),
                place,
                needs_reset,
                failed_tries == 0,
            ));
        }
        let steps = self.trying.as_mut()?;
        let (port, words) = (steps.port, steps.words());
        let order = if self.is_tried_one_gone {
            Err(steps.failure(Reason::PulledOut))
        } else {
            steps.next_order(now)
        };
        match order {
            Ok(None) => None,
            Ok(Some(order)) => {
                self.step = Step {
                    subject: StepSubject::Port(PortNumber {
                        controller: self.number,
                        port,
                    }),
                    words,
                };
                if matches!(order, Order::ResetPort { .. }) {
                    self.give_at_once(order)
                } else {
                    self.give(order, For::Try, now)
                }
            }
            Err(failure) => {
                self.go_on_with_try(Progress::Failed(failure), around);
                self.next_while_it_runs(around)
            }
        }
    }

    /// Chooses the next device to try. All first tries come before any second one, so that a dead
    /// device cannot use up the time of a good keyboard. USB 2 ports go first, since no keyboard
    /// needs USB 3.
    fn next_port_to_try(&self, now: Moment) -> Option<u8> {
        if !self.can_try() {
            return None;
        }
        self.port_numbers()
            .filter(|&port| self.port(port).is_waiting() && self.port(port).not_before <= now)
            .min_by_key(|&port| {
                let known = self.port(port);
                (
                    known.has_hung,
                    known.failed_tries,
                    self.usb_3_ports.contains(port),
                )
            })
    }

    /// The device being tried has a number now, so its place is used.
    fn take_place(&mut self) {
        if let Some(steps) = &self.trying {
            self.slots[usize::from(steps.place.0)] = Slot {
                is_held: true,
                device: steps.device,
                port: steps.port,
                ..Slot::EMPTY
            };
        }
    }

    /// Goes on after a step of the try under way.
    fn go_on_with_try(&mut self, progress: Progress, around: &mut Around) {
        let Some(steps) = &self.trying else {
            return;
        };
        let (number, port, now) = (self.number, steps.port, around.now);
        let (speed, numbers, kinds) = (steps.speed, steps.numbers, steps.kinds);
        around.findings.change_device(number, port, |device| {
            device.speed = speed.or(device.speed);
            device.numbers = numbers.or(device.numbers);
            if !kinds.as_slice().is_empty() {
                device.kinds = kinds;
            }
        });

        let slot = usize::from(steps.place.0);
        let progress = if self.is_tried_one_gone && progress != Progress::GoesOn {
            Progress::Failed(steps.failure(Reason::PulledOut))
        } else {
            progress
        };
        match progress {
            Progress::GoesOn => return,
            Progress::NotReadable => {
                let result = if kinds.may_have_keyboard() {
                    DeviceResult::MayBeKeyboard
                } else {
                    DeviceResult::NoKeyboard
                };
                around.findings.device_result(number, port, result, now);
                self.port_mut(port).is_settled = true;
            }
            Progress::Ready => {
                let slot = &mut self.slots[slot];
                slot.key_channel = steps.key_channel();
                slot.is_silent = steps.is_silent;
                around
                    .findings
                    .device_result(number, port, DeviceResult::Ready, now);
                self.port_mut(port).is_settled = true;
            }
            Progress::Failed(failure) => {
                // If the device was pulled out, its number may have gone back already.
                let slot = &mut self.slots[slot];
                slot.is_over = slot.device != 0;
                self.failed_try = Some((port, failure));
                let is_gone = self.is_tried_one_gone;
                let known = self.port_mut(port);
                if failure.reason == Reason::PortDidNotComeBack && !known.state.has_device() {
                    known.left_at = now;
                }
                // One that was pulled out and is there again is another device.
                if !is_gone {
                    known.failed_tries += 1;
                    known.is_settled = known.failed_tries >= MOST_TRIES;
                    known.not_before = now + REST_BEFORE_NEXT_TRY;
                }
            }
        }
        self.trying = None;
        self.is_tried_one_gone = false;
    }

    /// A device whose number goes back now, if there is one. Its place stays held until the
    /// controller has confirmed it.
    fn take_device_to_give_back(&mut self) -> Option<(Place, u8)> {
        let (place, slot) = (0..).zip(&mut self.slots).find(|(_, slot)| slot.is_over)?;
        let device = slot.device;
        *slot = Slot {
            is_held: true,
            ..Slot::EMPTY
        };
        Some((Place(place), device))
    }

    // Keyboards whose keys stopped coming.

    /// Reading a keyboard went wrong. It is begun anew a few times.
    fn reading_stopped(&mut self, place: Place, code: u8, around: &mut Around) {
        if self.keyboard_port(place).is_none() {
            return;
        }
        let slot = &mut self.slots[usize::from(place.0)];
        slot.failures += 1;
        if slot.failures > MOST_READING_FAILURES {
            self.give_keyboard_up(place, Reason::of_code(code), around);
        } else {
            slot.repair = Repair::TellDevice(around.now + REST_BEFORE_READING_ON);
            around.keys.reading_stopped(self.key_source(place));
        }
    }

    /// The next order that makes a keyboard's keys come again.
    fn next_repair(&mut self, now: Moment) -> Option<(Place, Order)> {
        (0..)
            .map(Place)
            .zip(&mut self.slots)
            .find_map(|(place, slot)| {
                if slot.is_silent && matches!(slot.repair, Repair::TellDevice(from) if from <= now)
                {
                    slot.repair = Repair::ReadOn;
                }
                let order = match slot.repair {
                    Repair::TellDevice(from) if from <= now => Order::Tell {
                        place,
                        // "CLEAR_FEATURE", feature 0: the halt of a channel (USB 2.0, 9.4.1).
                        request: [0x02, 1, 0, 0, slot.key_channel, 0, 0, 0],
                        byte: None,
                    },
                    Repair::ClearControlChannel => Order::ClearRefusal { place },
                    Repair::ReadOn => Order::ClearKeyChannel { place },
                    Repair::None | Repair::TellDevice(_) => return None,
                };
                Some((place, order))
            })
    }

    /// Goes on after a step of a repair.
    fn go_on_with_repair(&mut self, place: Place, answer: Answer, around: &mut Around) {
        let slot = &mut self.slots[usize::from(place.0)];
        slot.repair = match (slot.repair, answer) {
            (Repair::TellDevice(_), Answer::Refused(_)) => Repair::ClearControlChannel,
            (Repair::TellDevice(_) | Repair::ClearControlChannel, _) => Repair::ReadOn,
            (Repair::ReadOn, Answer::Refused(code)) => {
                return self.give_keyboard_up(place, Reason::of_code(code), around);
            }
            (Repair::ReadOn, Answer::NotPossible(why)) => {
                return self.give_keyboard_up(place, Reason::of_kernel(why), around);
            }
            (Repair::ReadOn | Repair::None, _) => Repair::None,
        };
    }

    /// Nothing more is expected from a keyboard. The others go on.
    fn give_keyboard_up(&mut self, place: Place, reason: Reason, around: &mut Around) {
        if let Some(port) = self.keyboard_port(place) {
            around.keys.let_go_of_all(self.key_source(place));
            around.findings.reading_failed(self.number, port, reason);
            let slot = &mut self.slots[usize::from(place.0)];
            slot.repair = Repair::None;
            slot.key_channel = 0;
            slot.is_over = true;
        }
    }
}
