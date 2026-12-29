//! A played PC for the USB tests: controllers, ports and devices made up on the Mac, and a stand-in
//! for the kernel that carries minos's orders out on them.
//!
//! They behave as the standards say real ones do, not as the emulator's do: they need time, and
//! they are strict. An order that a real controller or device would not stand, such as one given
//! too early, stops the test. Each test then makes one of them slow, silent or wrong.

#![allow(dead_code, reason = "each test file uses its own part of this")]

pub mod hub;

use shared::key_decoding::{Key, KeyDecoder};
use shared::usb::entries::{HubsBetween, PortState, Translator};
use shared::usb::{
    Answer, ControllerFacts, ControllerState, GuardFacts, KeySource, Moment, News, NotPossible,
    Order, PciPlace, Place, PortSet, Ps2News, Speed, UsbDecisions,
};
use shared_library_tests::{Reading, TestScreen};

use self::hub::Hub;

/// The first bits of a port's register ("PORTSC", xHCI 5.4.8).
const HAS_DEVICE: u32 = 1 << 0;
const IS_ON: u32 = 1 << 1;
const HAS_POWER: u32 = 1 << 9;
const DEVICE_NEWS: u32 = 1 << 17;
const RESET_NEWS: u32 = 1 << 21;

/// What goes wrong with an order.
#[derive(Clone, Debug)]
pub enum Wrong {
    /// It ends with this number of the controller's.
    Code(u8),
    /// Nothing ever comes.
    Silence,
    /// It ends well, but only after so long.
    Late(Moment),
    /// The device says this instead.
    Says(Vec<u8>),
    /// The kernel cannot give it.
    NotPossible(NotPossible),
}

/// Which orders something goes wrong with.
type Which = Box<dyn Fn(&Order) -> bool>;

/// A device.
#[derive(Clone, Debug)]
pub struct Device {
    /// How fast it talks.
    pub speed: Speed,
    /// Its description, 18 bytes.
    pub description: Vec<u8>,
    /// The description of its parts.
    pub parts: Vec<u8>,
    /// Whether it leaves every question without an answer.
    answers_nothing: bool,
    /// The memory it was given.
    pub place: Option<Place>,
    /// Its number at the controller.
    number: u8,
    /// Its port is on since then.
    on_since: Option<Moment>,
    /// It has an address since then.
    address_since: Option<Moment>,
    /// The message size the controller was told.
    told_size: u16,
    /// The channel the controller has opened.
    open_channel: Option<u8>,
    /// Which requests it has carried out, in order.
    pub told: Vec<[u8; 8]>,
    /// Whether the empty reports were handed over.
    pub reads: bool,
    /// Whether its control channel is halted after something went wrong there.
    is_halted: bool,
    /// Whether a question to it was taken back, so that it must be left alone.
    must_be_left_alone: bool,
    /// Whether its key channel has stopped, and whether the device was told to begin anew.
    keys_stopped: Option<bool>,
    /// What its lights were set to, one byte each time.
    pub lights: Vec<u8>,
    /// Its ports, if it is a hub.
    pub hub: Option<Hub>,
    /// How many ports the controller was told it has.
    declared_ports: Option<u8>,
    /// The address it listens to on the wire. Until its port is reset or switched off it goes on
    /// doing so, whatever the controller has forgotten.
    wire_address: Option<u8>,
    /// The number of the hub that translates for it.
    translator: Option<u8>,
    /// Whether it was pulled out of a hub, and the controller does not know that yet.
    is_gone: bool,
}

/// The kind numbers of a keyboard, a mouse, a stick, and a tablet.
pub const KEYBOARD: [u8; 3] = [3, 1, 1];
pub const MOUSE: [u8; 3] = [3, 1, 2];
pub const STICK: [u8; 3] = [8, 6, 80];
pub const TABLET: [u8; 3] = [3, 0, 0];
/// That of a hub's only part (USB 2.0, 11.23.1).
pub const HUB: [u8; 3] = [9, 0, 0];

/// A description of parts, each with one channel for keys, as USB 2.0, 9.6 lays it down.
pub fn parts(kinds: &[[u8; 3]], size: u16, interval: u8) -> Vec<u8> {
    let mut all = vec![9, 2, 0, 0, kinds.len() as u8, 1, 0, 0xa0, 50];
    for (number, [class, subclass, protocol]) in (0..).zip(kinds) {
        all.extend([9, 4, number, 0, 1, *class, *subclass, *protocol, 0]);
        if *class == 3 {
            all.extend([9, 0x21, 0x11, 1, 0, 1, 0x22, 63, 0]);
        }
        let [low, high] = size.to_le_bytes();
        all.extend([7, 5, 0x81 + number, 3, low, high, interval]);
    }
    let length = (all.len() as u16).to_le_bytes();
    all[2..4].copy_from_slice(&length);
    all
}

impl Device {
    /// A device with these parts. `message_size` is that of its control channel, as its
    /// description says it.
    pub fn new(
        speed: Speed,
        (maker, device): (u16, u16),
        message_size: u8,
        kinds: &[[u8; 3]],
    ) -> Device {
        let mut description = vec![18, 1, 0, 2, 0, 0, 0, message_size];
        description.extend(maker.to_le_bytes());
        description.extend(device.to_le_bytes());
        description.extend([0, 1, 1, 2, 0, 1]);
        Device {
            speed,
            description,
            parts: parts(kinds, 64, 4),
            answers_nothing: false,
            place: None,
            number: 0,
            on_since: None,
            address_since: None,
            told_size: 0,
            open_channel: None,
            told: Vec::new(),
            reads: false,
            is_halted: false,
            must_be_left_alone: false,
            keys_stopped: None,
            lights: Vec::new(),
            hub: None,
            declared_ports: None,
            wire_address: None,
            translator: None,
            is_gone: false,
        }
    }

    /// A hub, with these devices in its ports.
    pub fn hub(speed: Speed, devices: Vec<Option<Device>>) -> Device {
        Device {
            parts: parts(&[HUB], 1, 12),
            hub: Some(Hub::new(devices)),
            ..Device::new(speed, (0x05e3, 0x0610), 64, &[HUB])
        }
    }

    /// An old keyboard: 1.5 Mb/s.
    pub fn slow_keyboard() -> Device {
        Device::new(Speed::Low, (0x413c, 0x2003), 8, &[KEYBOARD])
    }

    /// The typing keyboard inside the Legion: 12 Mb/s, messages of 64 bytes.
    pub fn legion_keyboard() -> Device {
        Device::new(Speed::Full, (0x048d, 0xc106), 64, &[KEYBOARD])
    }

    /// The other one inside it, with a second part.
    pub fn legion_lights() -> Device {
        Device::new(Speed::Full, (0x048d, 0xc995), 64, &[KEYBOARD, [3, 0, 0]])
    }

    /// The stick minos starts from.
    pub fn stick() -> Device {
        Device::new(Speed::Super, (0x0781, 0x5581), 9, &[STICK])
    }

    /// A slow mouse.
    pub fn mouse() -> Device {
        Device::new(Speed::Low, (0x046d, 0xc077), 8, &[MOUSE])
    }

    /// The same device, but it leaves every question without an answer.
    pub fn that_answers_nothing(mut self) -> Device {
        self.answers_nothing = true;
        self
    }

    /// The same device, freshly plugged in.
    fn unplugged(&self) -> Device {
        Device {
            lights: Vec::new(),
            hub: self.hub.as_ref().map(Hub::unplugged),
            declared_ports: None,
            wire_address: None,
            translator: None,
            is_gone: false,
            place: None,
            number: 0,
            on_since: None,
            address_since: None,
            told_size: 0,
            open_channel: None,
            told: Vec::new(),
            reads: false,
            is_halted: false,
            must_be_left_alone: false,
            keys_stopped: None,
            ..self.clone()
        }
    }

    /// The device itself and all behind it, each with the ports that lead there from this one.
    fn all(&self) -> Vec<(Vec<u8>, &Device)> {
        let mut all = vec![(Vec::new(), self)];
        for (port, one) in (1..=u8::MAX).zip(self.hub.iter().flat_map(|hub| &hub.ports)) {
            for (path, device) in one.device.iter().flat_map(Device::all) {
                all.push(([&[port], path.as_slice()].concat(), device));
            }
        }
        all
    }

    /// The first of these for which something is true.
    fn find(&mut self, is_it: &dyn Fn(&Device) -> bool) -> Option<&mut Device> {
        if is_it(self) {
            return Some(self);
        }
        let ports = self.hub.iter_mut().flat_map(|hub| &mut hub.ports);
        ports
            .filter_map(|port| port.device.as_mut())
            .find_map(|device| device.find(is_it))
    }

    /// The device behind these ports.
    fn behind(&mut self, path: &[u8]) -> &mut Device {
        let Some((port, rest)) = path.split_first() else {
            return self;
        };
        let hub = self.hub.as_mut().expect("it is a hub");
        let port = &mut hub.ports[usize::from(*port) - 1];
        let device = port.device.as_mut().expect("a device is plugged in");
        device.behind(rest)
    }

    /// Lets the time do its work in this hub and all behind it, and collects their reports.
    fn pass_time(&mut self, now: Moment, sent: &mut Vec<Sent>) {
        let Some(hub) = &mut self.hub else {
            return;
        };
        for device in hub.ports.iter_mut().filter_map(|port| port.device.as_mut()) {
            device.pass_time(now, sent);
        }
        // What happens at its ports happens also while nobody listens.
        let listener = self
            .place
            .filter(|_| self.reads && self.keys_stopped.is_none());
        let report = hub.pass_time(now, listener.is_some());
        if let (Some(place), Some(report)) = (listener, report) {
            sent.push(Sent::Report(place, report));
        }
    }

    /// The controller's number for its speed (xHCI, table 7-13).
    fn speed_bits(&self) -> u32 {
        let number = match self.speed {
            Speed::Full => 1,
            Speed::Low => 2,
            Speed::High => 3,
            Speed::Super => 4,
        };
        number << 10
    }

    /// What its control channel's messages really hold.
    fn real_size(&self) -> u16 {
        match self.speed {
            Speed::Super => 512,
            _ => u16::from(self.description.get(7).copied().unwrap_or(8)),
        }
    }

    /// Its answer to a question.
    fn answer(&mut self, request: [u8; 8]) -> Result<Vec<u8>, u8> {
        if request[0] & 0x20 != 0
            && let Some(hub) = &mut self.hub
        {
            let was_set_up = self.told.iter().any(|told| told[..2] == [0, 9]);
            assert!(was_set_up, "{request:?} before its setup is chosen (9.1.1)");
            return hub.answer(request);
        }
        let length = usize::from(u16::from_le_bytes([request[6], request[7]]));
        let whole = match request {
            [0x80, 6, 0, 1, 0, 0, ..] => &self.description,
            [0x80, 6, 0, 2, 0, 0, ..] => &self.parts,
            _ => return Err(6),
        };
        let answer = whole[..length.min(whole.len())].to_vec();
        // A device sends messages of its own size. If the controller expects smaller ones, the
        // first that is longer is too much ("babble").
        if answer.len() > usize::from(self.told_size) && self.told_size < self.real_size() {
            return Err(3);
        }
        Ok(answer)
    }
}

/// A port.
#[derive(Clone, Debug, Default)]
pub struct Port {
    /// What is plugged in.
    pub device: Option<Device>,
    /// Whether it is for USB 3 devices.
    pub is_usb_3: bool,
    /// How long after its controller has started the device shows up. None: never.
    pub comes_back_after: Option<Moment>,
    /// How long a reset takes. None: it never ends.
    pub reset_takes: Option<Moment>,
    /// Whether the device drops off when its port is reset.
    pub drops_off_at_reset: bool,
    /// Whether a USB 3 port got stuck, and needs a reset.
    pub is_stuck: bool,
    /// How long after a change the controller tells of it. Its register says so at once.
    pub tells_after: Moment,
    /// Since when there is something to tell.
    news_since: Option<Moment>,
    /// When the reset under way ends.
    reset_ends: Option<Moment>,
    /// When the device shows up.
    shows_up: Option<Moment>,
    /// Its register.
    state: u32,
    /// What minos was told of it last.
    told: u32,
}

impl Port {
    /// A port with something in it that behaves well.
    pub fn with(device: Device) -> Port {
        Port {
            is_usb_3: device.speed == Speed::Super,
            device: Some(device),
            comes_back_after: Some(60),
            reset_takes: Some(50),
            state: HAS_POWER,
            ..Port::default()
        }
    }

    /// An empty one.
    pub fn empty() -> Port {
        Port {
            comes_back_after: Some(0),
            reset_takes: Some(50),
            state: HAS_POWER,
            ..Port::default()
        }
    }
}

/// How far a controller is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum State {
    /// The firmware uses it.
    Firmware,
    /// minos has it, and it may still run.
    Taken,
    /// It was told to stop.
    Stopping,
    /// It is being reset, then gets ready.
    Resetting,
    /// It was told to start.
    Starting,
    /// It is cut off.
    CutOff,
}

/// A USB 3 controller.
pub struct Controller {
    /// Its number for minos.
    number: u8,
    /// Its ports, port 1 first.
    pub ports: Vec<Port>,
    /// How long each of its own steps takes. None: for ever.
    pub lets_go_after: Option<Moment>,
    /// From being taken until it is ready.
    pub ready_after: Option<Moment>,
    /// From being told to stop.
    pub stops_after: Option<Moment>,
    /// From being told to reset until the reset bit is 0.
    pub reset_takes: Option<Moment>,
    /// From then until it is ready.
    pub ready_after_reset: Option<Moment>,
    /// From being told to start.
    pub starts_after: Option<Moment>,
    /// Until an order is taken back.
    pub takes_back_after: Option<Moment>,
    /// Whether its registers read all ones.
    pub is_silent: bool,
    /// What goes wrong with orders, how many times each.
    pub wrong: Vec<(Which, usize, Wrong)>,
    /// All its orders, with when each was given.
    pub orders: Vec<(Moment, Order)>,
    /// How far it is.
    state: State,
    /// Since when.
    since: Moment,
    /// Whether it was allowed to answer.
    has_access: bool,
    /// Whether it is to tell that it is broken.
    breaks: bool,
    /// The order under way, when it is answered, and how.
    under_way: Option<(Order, Option<Moment>, Reply)>,
    /// Reports and errors on their way to minos.
    sent: Vec<Sent>,
    /// The numbers of devices that were given out and not given back.
    numbers_held: Vec<u8>,
    /// The places whose memory it may still write to, each with the number of the device it is for:
    /// from the first order about a device there until it has confirmed that it let go (4.6.4).
    places_held: Vec<(Place, u8)>,
    /// Devices that were pulled out of a hub, as long as the controller has their numbers.
    gone: Vec<Device>,
    /// The messages that broke in a hub's translator and must be forgotten there: the number of the
    /// hub, that of the device, and whether the message came from it.
    to_forget: Vec<(u8, u8, bool)>,
}

/// An answer that can be kept.
#[derive(Clone, Debug)]
enum Reply {
    Done,
    DeviceNumber(u8),
    Bytes(Vec<u8>),
    Code(u8),
    NotPossible(NotPossible),
}

/// Something that comes from a keyboard.
enum Sent {
    Report(Place, Vec<u8>),
    Stopped(Place, u8),
}

impl Controller {
    /// One that behaves well, with these ports.
    pub fn new(ports: Vec<Port>) -> Controller {
        Controller {
            number: 0,
            ports,
            lets_go_after: Some(20),
            ready_after: Some(5),
            stops_after: Some(16),
            reset_takes: Some(20),
            ready_after_reset: Some(10),
            starts_after: Some(5),
            takes_back_after: Some(3),
            is_silent: false,
            wrong: Vec::new(),
            orders: Vec::new(),
            state: State::Firmware,
            since: 0,
            has_access: false,
            breaks: false,
            under_way: None,
            sent: Vec::new(),
            numbers_held: Vec::new(),
            places_held: Vec::new(),
            gone: Vec::new(),
            to_forget: Vec::new(),
        }
    }

    /// Makes something go wrong with the first `times` orders that `which` picks.
    pub fn goes_wrong(
        &mut self,
        times: usize,
        wrong: Wrong,
        which: impl Fn(&Order) -> bool + 'static,
    ) {
        self.wrong.push((Box::new(which), times, wrong));
    }

    /// A port, by its number.
    pub fn port(&mut self, port: u8) -> &mut Port {
        &mut self.ports[usize::from(port) - 1]
    }

    /// The device in a port.
    pub fn device(&self, port: u8) -> &Device {
        self.ports[usize::from(port) - 1]
            .device
            .as_ref()
            .expect("a device is plugged in")
    }

    /// The device behind these ports, the first being the controller's own.
    pub fn device_behind(&mut self, path: &[u8]) -> &mut Device {
        let device = self.port(path[0]).device.as_mut();
        device.expect("a device is plugged in").behind(&path[1..])
    }

    /// The hub behind these ports.
    pub fn hub_behind(&mut self, path: &[u8]) -> &mut Hub {
        self.device_behind(path).hub.as_mut().expect("it is a hub")
    }

    /// The device in a place.
    fn device_at(&mut self, place: Place) -> &mut Device {
        let own = self
            .ports
            .iter_mut()
            .filter_map(|port| port.device.as_mut());
        own.chain(&mut self.gone)
            .find_map(|device| device.find(&|device| device.place == Some(place)))
            .expect("the order names a device that is there")
    }

    /// The hubs between a port of the controller and the device behind these ports, as the
    /// controller must be told of them (xHCI, 6.2.2): 4 bits for each, and for a slower device the
    /// nearest hub that talks at 480 Mb/s, with its port on the way there.
    fn hubs_between(&mut self, path: &[u8]) -> HubsBetween {
        let speed = self.device_behind(path).speed;
        let ports = path[1..].iter().rev();
        let route = ports.fold(0, |route, port| route << 4 | u32::from(*port).min(15));
        let mut translator = None;
        for length in 1..path.len() {
            let hub = self.device_behind(&path[..length]);
            assert!(
                hub.declared_ports
                    .is_some_and(|count| count >= path[length]),
                "the controller does not know of the hub in front of the device (4.3.3)"
            );
            if hub.speed == Speed::High && matches!(speed, Speed::Low | Speed::Full) {
                translator = Some(Translator {
                    device: hub.number,
                    port: path[length],
                });
            }
        }
        HubsBetween { route, translator }
    }

    /// Whether so much time has gone by since its state changed.
    fn has_taken(&self, time: Option<Moment>, now: Moment) -> bool {
        time.is_some_and(|time| now >= self.since + time)
    }

    /// Whether it runs.
    fn runs(&self, now: Moment) -> bool {
        self.state == State::Starting && self.has_taken(self.starts_after, now)
    }

    /// Its state as the registers tell it.
    fn read_state(&self, now: Moment) -> ControllerState {
        let mut state = ControllerState {
            pci_command: 6,
            pci_status: 0x10,
            ..ControllerState::default()
        };
        if self.is_silent {
            return ControllerState {
                is_silent: true,
                command: u32::MAX,
                status: u32::MAX,
                ..state
            };
        }
        match self.state {
            State::Firmware => {
                state.firmware_holds_it = !self.has_taken(self.lets_go_after, now);
                state.is_ready = false;
            }
            State::Taken => {
                state.is_ready = self.has_taken(self.ready_after, now);
                state.command = 1;
            }
            State::Stopping => {
                state.is_ready = true;
                state.is_stopped = self.has_taken(self.stops_after, now);
            }
            State::Resetting => {
                state.is_resetting = !self.has_taken(self.reset_takes, now);
                let ready = self
                    .reset_takes
                    .zip(self.ready_after_reset)
                    .map(|(reset, ready)| reset + ready);
                state.is_ready = self.has_taken(ready, now);
                state.is_stopped = true;
                state.command = u32::from(state.is_resetting) << 1;
            }
            State::Starting => {
                state.is_ready = true;
                state.is_stopped = !self.runs(now);
                state.command = 1;
            }
            State::CutOff => panic!("a controller that was cut off is asked for its state"),
        }
        state.status = u32::from(state.is_stopped) | u32::from(!state.is_ready) << 11;
        state
    }

    /// Goes to its next state.
    fn enter(&mut self, state: State, now: Moment) {
        self.state = state;
        self.since = now;
    }

    /// Carries an order out as a real one would, and hands the answer over if it comes at once.
    fn carry_out(&mut self, order: Order, minos: &mut UsbDecisions, now: Moment) {
        self.orders.push((now, order));
        let number = self.number;
        let goes_wrong = self
            .wrong
            .iter_mut()
            .find(|(which, times, _)| *times > 0 && which(&order))
            .map(|(_, times, wrong)| {
                *times -= 1;
                wrong.clone()
            });
        let ready = self.state != State::CutOff && self.read_state(now).is_ready;

        // The orders that are answered at once.
        let answer = match order {
            Order::AllowAccess => {
                self.has_access = true;
                Answer::Done
            }
            Order::CutOff => {
                self.enter(State::CutOff, now);
                Answer::Done
            }
            Order::ReadState => {
                assert!(
                    self.has_access,
                    "a register is read before access is allowed"
                );
                Answer::State(self.read_state(now))
            }
            Order::AskFirmwareToLetGo => {
                assert!(self.has_access && self.state == State::Firmware);
                self.since = now;
                Answer::Done
            }
            Order::Take => {
                assert_eq!(self.state, State::Firmware);
                self.enter(State::Taken, now);
                Answer::Done
            }
            Order::Stop => {
                assert!(ready, "{order:?} before the controller is ready");
                if !matches!(self.state, State::Stopping) {
                    self.enter(State::Stopping, now);
                }
                Answer::Done
            }
            Order::Reset => {
                assert!(
                    self.read_state(now).is_stopped && ready,
                    "a reset is only allowed once the controller has stopped (5.4.1)"
                );
                assert_eq!(self.state, State::Stopping);
                self.enter(State::Resetting, now);
                self.under_way = None;
                self.numbers_held.clear();
                self.places_held.clear();
                self.gone.clear();
                self.to_forget.clear();
                for port in &mut self.ports {
                    port.device = port.device.as_ref().map(Device::unplugged);
                    port.state = HAS_POWER;
                    port.told = HAS_POWER;
                    port.reset_ends = None;
                    port.shows_up = None;
                }
                Answer::Done
            }
            Order::SetUpAndStart => {
                assert!(ready && self.state == State::Resetting, "not ready (4.2)");
                self.enter(State::Starting, now);
                for port in &mut self.ports {
                    port.shows_up = port.comes_back_after.map(|time| now + time);
                }
                let mut usb_3_ports = PortSet::EMPTY;
                for (port, one) in (1..).zip(&self.ports) {
                    if one.is_usb_3 {
                        usb_3_ports.add(port);
                    }
                }
                Answer::Started {
                    port_count: self.ports.len() as u8,
                    usb_3_ports,
                }
            }
            Order::ReadAllPorts => {
                assert!(ready, "{order:?} before the controller is ready");
                let states: Vec<PortState> = self
                    .ports
                    .iter()
                    .map(|port| {
                        if self.state == State::Taken {
                            PortState(HAS_POWER | u32::from(port.device.is_some()))
                        } else {
                            PortState(port.state)
                        }
                    })
                    .collect();
                return minos.take_answer(number, Answer::Ports(&states), now);
            }
            Order::ResetPort { port } => {
                assert!(self.runs(now));
                let port = self.port(port);
                port.reset_ends = port.reset_takes.map(|time| now + time);
                port.state &= !IS_ON;
                if port.drops_off_at_reset {
                    port.state &= !HAS_DEVICE;
                    port.state |= DEVICE_NEWS;
                }
                if let Some(device) = &mut port.device {
                    *device = device.unplugged();
                }
                Answer::Done
            }
            Order::ClearPortNews { port } => {
                let port = self.port(port);
                let state = PortState(port.state);
                port.state &= !(DEVICE_NEWS | RESET_NEWS);
                port.told = port.state;
                Answer::Port(state)
            }
            Order::TakeBack => {
                let (hung, ..) = self
                    .under_way
                    .take()
                    .expect("there is an order to take back");
                match hung {
                    Order::Ask { place, .. }
                    | Order::Tell { place, .. }
                    | Order::ForgetMessage { hub: place, .. } => {
                        self.device_at(place).must_be_left_alone = true;
                        Answer::Done
                    }
                    _ => {
                        let ends = self.takes_back_after.map(|time| now + time);
                        self.under_way = Some((order, ends, Reply::Done));
                        return;
                    }
                }
            }
            _ => {
                let reply = self.carry_out_slow(order, now);
                assert!(
                    self.under_way.is_none(),
                    "{order:?} while {:?} is under way",
                    self.under_way
                );
                let (after, reply) = match goes_wrong {
                    None => (Some(2), reply),
                    Some(Wrong::Late(time)) => (Some(time), reply),
                    Some(Wrong::Silence) => (None, reply),
                    Some(Wrong::Code(code)) => (Some(2), Reply::Code(code)),
                    Some(Wrong::Says(bytes)) => (Some(2), Reply::Bytes(bytes)),
                    Some(Wrong::NotPossible(why)) => (Some(0), Reply::NotPossible(why)),
                };
                let after = match order {
                    Order::Ask { place, .. } if self.device_at(place).answers_nothing => None,
                    _ => after,
                };
                if let Order::Ask { place, .. }
                | Order::Tell { place, .. }
                | Order::ForgetMessage { hub: place, .. } = order
                {
                    self.device_at(place).is_halted = matches!(reply, Reply::Code(_));
                }
                self.note_broken_message(&order, &reply);
                if let (Order::GiveAddress { place, .. }, Reply::Done) = (order, &reply) {
                    self.device_at(place).address_since = after.map(|time| now + time);
                }
                self.under_way = Some((order, after.map(|time| now + time), reply));
                return;
            }
        };
        let answer = match goes_wrong {
            Some(Wrong::Code(code)) => Answer::Refused(code),
            Some(Wrong::NotPossible(why)) => Answer::NotPossible(why),
            Some(other) => panic!("{other:?} cannot happen to {order:?}"),
            None => answer,
        };
        minos.take_answer(number, answer, now);
    }

    /// A message to a device broke. If a hub was translating it, that hub still has it (USB 2.0,
    /// 11.17.5). A refusal, number 6, is an ordinary answer.
    fn note_broken_message(&mut self, order: &Order, reply: &Reply) {
        let (Order::Ask { place, .. }
        | Order::Tell { place, .. }
        | Order::GiveAddress { place, .. }) = *order
        else {
            return;
        };
        if !matches!(reply, Reply::Code(code) if *code != 6) {
            return;
        }
        let held = self.places_held.iter().find(|(held, _)| *held == place);
        let number = held.expect("the place is in use").1;
        let hub = match order {
            Order::GiveAddress { hubs, .. } => hubs.translator.map(|translator| translator.device),
            _ => self.device_at(place).translator,
        };
        if let Some(hub) = hub {
            self.to_forget
                .extend([(hub, number, false), (hub, number, true)]);
        }
    }

    /// Carries out an order that takes time. What it asks for is checked against what a real
    /// controller and a real device stand.
    fn carry_out_slow(&mut self, order: Order, now: Moment) -> Reply {
        assert!(
            self.runs(now),
            "{order:?} while the controller does not run"
        );
        if let Order::Ask { place, .. }
        | Order::Tell { place, .. }
        | Order::ForgetMessage { hub: place, .. } = order
        {
            let device = self.device_at(place);
            assert!(!device.is_halted, "{order:?} before the refusal is cleared");
            assert!(!device.must_be_left_alone, "{order:?} to a silent device");
            if device.is_gone {
                return Reply::Code(4);
            }
        }
        match order {
            Order::AskForDeviceNumber { port } => {
                assert!(usize::from(port) <= self.ports.len());
                // The lowest that is free, as real ones do: numbers are used again.
                let number = (1..=u8::MAX)
                    .find(|number| !self.numbers_held.contains(number))
                    .expect("there is a free number");
                self.numbers_held.push(number);
                Reply::DeviceNumber(number)
            }
            Order::GiveAddress {
                place,
                device: number,
                port,
                hubs,
                speed,
                message_size,
            } => {
                assert!(
                    self.places_held.iter().all(|(held, _)| *held != place),
                    "{place:?} is used again, though the controller may still write there"
                );
                self.places_held.push((place, number));
                let is_on = self.port(port).state & IS_ON != 0;
                let Some(device) = &self.port(port).device else {
                    return Reply::Code(4);
                };
                // Every device behind the same port hears what is said to a new one. Only one may
                // take it for itself (USB 2.0, 9.1.1.4).
                let mut listening = Vec::new();
                for (path, device) in device.all() {
                    let has_address = if path.is_empty() {
                        device.place.is_some()
                    } else {
                        device.wire_address.is_some()
                    };
                    if device.on_since.is_some() && !has_address {
                        listening.push([&[port], path.as_slice()].concat());
                    }
                    assert!(
                        path.is_empty() || device.wire_address != Some(number),
                        "two devices listen to address {number}"
                    );
                }
                let path = match listening.as_slice() {
                    [] => return Reply::Code(4),
                    [path] => path.clone(),
                    more => panic!("they all listen to address 0: {more:?}"),
                };
                assert_eq!(hubs, self.hubs_between(&path));
                let device = self.device_behind(&path);
                // It needs 10 ms after its port's reset (USB 2.0, 7.1.7.5). minos's clock leaves
                // out parts of a ms, so the port may have come on almost 1 ms after `since`.
                if !is_on || device.on_since.is_none_or(|since| now <= since + 10) {
                    return Reply::Code(4);
                }
                assert_eq!(speed, device.speed);
                // The sizes the standard fixes, and 8 for the one it leaves open (4.3 step 7).
                let first_size = match speed {
                    Speed::Low | Speed::Full => 8,
                    Speed::High => 64,
                    Speed::Super => 512,
                };
                assert_eq!(message_size, first_size);
                device.place = Some(place);
                device.number = number;
                device.wire_address = Some(number);
                device.translator = hubs.translator.map(|translator| translator.device);
                device.told_size = message_size;
                Reply::Done
            }
            Order::SetMessageSize { place, size } => {
                self.device_at(place).told_size = size;
                Reply::Done
            }
            Order::Ask { place, request } => {
                let device = self.device_at(place);
                // It needs 2 ms after it got its address (USB 2.0, 9.2.6.3), counted as above.
                if device.address_since.is_none_or(|since| now <= since + 2) {
                    return Reply::Code(4);
                }
                match device.answer(request) {
                    Ok(bytes) => Reply::Bytes(bytes),
                    Err(code) => Reply::Code(code),
                }
            }
            Order::Tell {
                place,
                request,
                byte,
            } => {
                assert_eq!(request[6..], [u8::from(byte.is_some()), 0]);
                let device = self.device_at(place);
                if request[1] == 9 && request[0] == 0 {
                    assert!(device.open_channel.is_some(), "the key channel comes first");
                }
                if request[..4] == [2, 1, 0, 0] {
                    assert_eq!(Some(request[4]), device.open_channel);
                    device.keys_stopped = device.keys_stopped.map(|_| true);
                }
                device.told.push(request);
                if request[..2] == [0x21, 9] {
                    device.lights.extend(byte);
                }
                if request[0] & 0x20 != 0
                    && let Some(hub) = &mut device.hub
                {
                    return match hub.obey(request, now) {
                        Ok(()) => Reply::Done,
                        Err(code) => Reply::Code(code),
                    };
                }
                Reply::Done
            }
            Order::SayItIsHub {
                place, port_count, ..
            } => {
                let device = self.device_at(place);
                assert!(device.open_channel.is_some(), "it must be set up first");
                device.declared_ports = Some(port_count);
                Reply::Done
            }
            Order::ForgetMessage {
                hub,
                device,
                from_device,
            } => {
                let held = self.places_held.iter().find(|(held, _)| *held == device);
                let number = held.expect("the number was given back too soon").1;
                let hub = self.device_at(hub).number;
                let which = (hub, number, from_device);
                let index = self.to_forget.iter().position(|one| *one == which);
                self.to_forget
                    .remove(index.expect("the hub has no such message"));
                Reply::Done
            }
            Order::ClearRefusal { place } => {
                self.device_at(place).is_halted = false;
                Reply::Done
            }
            Order::OpenKeyChannel {
                place,
                channel,
                interval,
                speed,
                ..
            } => {
                let device = self.device_at(place);
                device.open_channel = Some(channel);
                if let Some(hub) = &mut device.hub {
                    // Thousandths of a second, or a power of two of eighths of them, counted from 1
                    // (USB 2.0, table 9-13).
                    hub.asked_every = match speed {
                        Speed::Low | Speed::Full => Moment::from(interval),
                        Speed::High | Speed::Super => (1 << (interval.min(16) - 1)) / 8,
                    };
                }
                Reply::Done
            }
            Order::HandOverReports { place } => {
                self.device_at(place).reads = true;
                Reply::Done
            }
            Order::ClearKeyChannel { place } => {
                let device = self.device_at(place);
                assert!(device.keys_stopped.is_some(), "nothing was wrong");
                if device.is_gone {
                    device.keys_stopped = Some(false);
                    self.sent.push(Sent::Stopped(place, 4));
                    return Reply::Done;
                }
                assert!(
                    device.keys_stopped == Some(true) || device.must_be_left_alone,
                    "both sides must begin to count anew (4.6.8)"
                );
                device.keys_stopped = None;
                Reply::Done
            }
            Order::GiveBack { device: number, .. } => {
                assert!(
                    self.numbers_held.contains(&number),
                    "a number is given back that no device has"
                );
                self.gone.retain(|device| device.number != number);
                let mut own = self
                    .ports
                    .iter_mut()
                    .filter_map(|port| port.device.as_mut());
                if let Some(device) =
                    own.find_map(|device| device.find(&|device| device.number == number))
                {
                    *device = Device {
                        on_since: device.on_since,
                        hub: device.hub.clone(),
                        wire_address: device.wire_address,
                        ..device.unplugged()
                    };
                }
                let hubs: Vec<u8> = self
                    .to_forget
                    .iter()
                    .filter_map(|(hub, device, _)| (*device == number).then_some(*hub))
                    .collect();
                for port in &mut self.ports {
                    for hub in &hubs {
                        let is_it = |device: &Device| device.number == *hub;
                        let hub = port.device.as_mut().and_then(|device| device.find(&is_it));
                        assert!(
                            hub.is_none_or(|hub| hub.is_halted || hub.must_be_left_alone),
                            "a hub still holds a message of the device"
                        );
                    }
                }
                self.to_forget.retain(|(_, device, _)| *device != number);
                Reply::Done
            }
            _ => unreachable!("{order:?} is answered at once"),
        }
    }

    /// Lets the time do its work: devices show up, resets end. Then tells minos what is new.
    fn tell(&mut self, minos: &mut UsbDecisions, now: Moment) {
        if !self.runs(now) {
            return;
        }
        let number = self.number;
        if core::mem::take(&mut self.breaks) {
            let state = ControllerState {
                is_broken: !self.is_silent,
                status: 0x1000,
                ..self.read_state(now)
            };
            minos.take_news(number, News::Broken(state), now);
            return;
        }
        for (port, one) in (1..).zip(&mut self.ports) {
            if one.shows_up.is_some_and(|time| now >= time)
                && let Some(device) = &mut one.device
            {
                one.shows_up = None;
                one.state |= HAS_DEVICE | DEVICE_NEWS | device.speed_bits();
                if one.is_usb_3 && !one.is_stuck {
                    one.state |= IS_ON;
                    device.on_since = Some(now);
                }
            }
            if one.reset_ends.is_some_and(|time| now >= time) {
                one.reset_ends = None;
                one.state |= RESET_NEWS;
                if let Some(device) = &mut one.device
                    && one.state & HAS_DEVICE != 0
                {
                    one.state |= IS_ON;
                    device.on_since = Some(now);
                }
            }
            if one.state != one.told
                && one.state & (DEVICE_NEWS | RESET_NEWS) != 0
                && now >= *one.news_since.get_or_insert(now) + one.tells_after
            {
                one.news_since = None;
                one.told = one.state;
                let state = PortState(one.state);
                minos.take_news(number, News::Port { port, state }, now);
            }
            if let Some(device) = &mut one.device {
                device.pass_time(now, &mut self.sent);
            }
        }
        if let Some((_, Some(ends), _)) = self.under_way
            && now >= ends
            && let Some((order, _, reply)) = self.under_way.take()
        {
            if let (Order::GiveBack { device, .. }, Reply::Done) = (order, &reply) {
                // Only now is it done with them.
                self.numbers_held.retain(|held| *held != device);
                self.places_held.retain(|(_, number)| *number != device);
            }
            let answer = match &reply {
                Reply::Done => Answer::Done,
                Reply::DeviceNumber(device) => Answer::DeviceNumber(*device),
                Reply::Bytes(bytes) => Answer::Bytes(bytes),
                Reply::Code(code) => Answer::Refused(*code),
                Reply::NotPossible(why) => Answer::NotPossible(*why),
            };
            minos.take_answer(number, answer, now);
        }
        for sent in core::mem::take(&mut self.sent) {
            let news = match &sent {
                Sent::Report(place, bytes) => News::Report {
                    place: *place,
                    bytes,
                },
                Sent::Stopped(place, code) => News::ReadingStopped {
                    place: *place,
                    code: *code,
                },
            };
            minos.take_news(number, news, now);
        }
    }

    /// The keyboard in a port sends a report.
    pub fn send(&mut self, port: u8, report: &[u8]) {
        self.send_behind(&[port], report);
    }

    /// The keyboard behind these ports sends a report.
    pub fn send_behind(&mut self, path: &[u8], report: &[u8]) {
        let device = self.device_behind(path);
        assert!(device.reads && device.keys_stopped.is_none());
        let place = device.place.expect("it has a place");
        self.sent.push(Sent::Report(place, report.to_vec()));
    }

    /// Reading the keyboard in a port goes wrong.
    pub fn stop_reading(&mut self, port: u8, code: u8) {
        let place = self.device(port).place.expect("it has a place");
        self.device_at(place).keys_stopped = Some(false);
        self.sent.push(Sent::Stopped(place, code));
    }

    /// Something inside the controller goes wrong for good.
    pub fn break_down(&mut self) {
        self.breaks = true;
    }

    /// Pulls out what is in a hub's port. The controller only notices that nobody answers.
    pub fn pull_out_of_hub(&mut self, path: &[u8]) -> Device {
        let (port, hub) = path.split_last().expect("a port is named");
        let device = self.hub_behind(hub).pull_out(*port);
        self.nobody_answers(&device);
        device
    }

    /// A device was pulled out with all that is behind it. The controller still has their numbers,
    /// and every message to them breaks.
    fn nobody_answers(&mut self, device: &Device) {
        for (_, one) in device.all() {
            if let Some(place) = one.place {
                self.gone.push(Device {
                    is_gone: true,
                    hub: None,
                    keys_stopped: one.reads.then_some(false),
                    ..one.clone()
                });
                if one.reads {
                    self.sent.push(Sent::Stopped(place, 4));
                }
            }
        }
    }

    /// Plugs something into a hub's port.
    pub fn plug_into_hub(&mut self, path: &[u8], device: &Device, now: Moment) {
        let (port, hub) = path.split_last().expect("a port is named");
        self.hub_behind(hub).plug_in(*port, device, now);
    }

    /// Pulls out what is in a port.
    pub fn pull_out(&mut self, port: u8) -> Device {
        let port = self.port(port);
        port.state = HAS_POWER | DEVICE_NEWS;
        port.shows_up = None;
        port.reset_ends = None;
        let device = port.device.take().expect("a device is plugged in");
        self.nobody_answers(&device);
        device
    }

    /// Plugs something in.
    pub fn plug_in(&mut self, port: u8, device: &Device, now: Moment) {
        let port = self.port(port);
        port.device = Some(device.unplugged());
        port.shows_up = Some(now);
    }

    /// The numbers of the devices the controller knows.
    pub fn numbers_held(&self) -> &[u8] {
        &self.numbers_held
    }

    /// The orders of one kind, with when each was given.
    pub fn orders_like(&self, which: impl Fn(&Order) -> bool) -> Vec<(Moment, Order)> {
        self.orders
            .iter()
            .copied()
            .filter(|(_, order)| which(order))
            .collect()
    }
}

/// Whether an order is this one request to a device, by its second byte.
pub fn is_request(order: &Order, wanted: u8) -> bool {
    matches!(order, Order::Ask { request, .. } | Order::Tell { request, .. }
        if request[1] == wanted && (wanted != 9 || request[0] == 0x21))
}

/// How the PS/2 keyboard answers.
#[derive(Clone, Copy, Debug)]
pub enum Ps2 {
    /// After so long.
    Answers(Moment),
    /// Never.
    Silent,
}

/// The whole PC, with minos's decisions in it.
pub struct Pc {
    /// What is tested.
    pub minos: Box<UsbDecisions>,
    /// The time.
    pub now: Moment,
    /// The USB 3 controllers.
    pub controllers: Vec<Controller>,
    /// The PS/2 keyboard.
    ps2: Ps2,
    /// When it was asked.
    ps2_asked: Option<Moment>,
    /// The memory guards.
    guards: Vec<GuardFacts>,
    /// The key decoder, as the kernel has one.
    decoder: KeyDecoder,
    /// What was typed so far. Enter is `\n`, Backspace `\b`, the arrows `^` and `v`.
    pub typed: String,
    /// When each character came.
    pub typed_at: Vec<Moment>,
    /// Every step under way, in order, each once in a row, with when it began.
    pub steps: Vec<(Moment, String)>,
    /// The test copy's screen, if this is one.
    screen: Option<(TestScreen, shared::text_screen::TextScreen)>,
    /// How long one round of the kernel takes.
    pub round: Moment,
}

impl Pc {
    /// A PC with these USB 3 controllers.
    pub fn new(controllers: Vec<Controller>, ps2: Ps2) -> Pc {
        Pc::with_others(controllers, ps2, &[], &[])
    }

    /// The same, with older controllers and memory guards.
    pub fn with_others(
        mut controllers: Vec<Controller>,
        ps2: Ps2,
        older: &[ControllerFacts],
        guards: &[GuardFacts],
    ) -> Pc {
        let mut minos = Box::new(UsbDecisions::new());
        for (number, controller) in (1..).zip(&mut controllers) {
            controller.number = number;
            minos.add_controller(ControllerFacts {
                place: PciPlace {
                    bus: 0,
                    slot: [0x14, 0x0d][usize::from(number - 1) % 2],
                    function: 0,
                },
                maker: 0x8086,
                device: [0x7a60, 0xa73e][usize::from(number - 1) % 2],
                is_usb_3: true,
            });
        }
        for facts in older {
            minos.add_controller(*facts);
        }
        Pc {
            minos,
            now: 0,
            controllers,
            ps2,
            ps2_asked: None,
            guards: guards.to_vec(),
            decoder: KeyDecoder::new(),
            typed: String::new(),
            typed_at: Vec::new(),
            steps: Vec::new(),
            screen: None,
            round: 1,
        }
    }

    /// Makes it a test copy with a screen of this size.
    pub fn with_screen(mut self, width: u32, height: u32) -> Pc {
        let test = TestScreen::new(width, height);
        let screen = test.text_screen();
        self.screen = Some((test, screen));
        self
    }

    /// The first controller.
    pub fn controller(&mut self) -> &mut Controller {
        &mut self.controllers[0]
    }

    /// One round, as the kernel's main loop makes it.
    pub fn look(&mut self) {
        self.now += self.round;
        let now = self.now;
        for controller in &mut self.controllers {
            controller.tell(&mut self.minos, now);
        }
        if self.ps2_asked.is_none() && self.minos.all_have_stopped() {
            for controller in &self.controllers {
                let is_safe =
                    controller.state == State::CutOff || controller.read_state(now).is_stopped;
                assert!(is_safe, "a controller may still write to memory");
            }
            self.minos.begin_guards();
            self.note_step();
            for guard in &self.guards {
                self.minos.add_guard(*guard);
            }
            self.minos.tell_ps2(Ps2News::Asked, now);
            self.note_step();
            self.ps2_asked = Some(now);
            self.minos.memory_is_ready();
        }
        if let (Ps2::Answers(after), Some(asked)) = (self.ps2, self.ps2_asked)
            && now >= asked + after
        {
            self.ps2 = Ps2::Silent;
            self.minos.tell_ps2(Ps2News::Answered, now);
        }
        for index in 0..self.controllers.len() {
            for _ in 0..8 {
                let number = index as u8 + 1;
                let Some(order) = self.minos.next_order(number, now) else {
                    break;
                };
                self.note_step();
                self.draw();
                self.controllers[index].carry_out(order, &mut self.minos, now);
            }
        }
        self.note_step();
        while let Some((from, codes)) = self.minos.next_key_codes(now) {
            let mut key = None;
            for &code in codes.as_slice() {
                key = self.decoder.decode(code);
            }
            self.minos.key_understood(from, codes, key);
            self.minos.show_caps_lock(self.decoder.is_caps_lock_on());
            if let Some(key) = key {
                self.typed.push(character(key));
                self.typed_at.push(now);
            }
        }
        self.draw();
    }

    /// A PS/2 key sends its codes.
    pub fn send_ps2(&mut self, codes: shared::key_meeting::KeyCodes) {
        let mut key = None;
        for &code in codes.as_slice() {
            key = self.decoder.decode(code);
        }
        self.minos.key_understood(KeySource::Ps2, codes, key);
        self.minos.show_caps_lock(self.decoder.is_caps_lock_on());
        self.draw();
    }

    /// Keeps the step under way, if it is another one.
    fn note_step(&mut self) {
        if let Some(step) = self.minos.step_under_way() {
            let step = step.to_string();
            if self.steps.last().is_none_or(|(_, last)| *last != step) {
                self.steps.push((self.now, step));
            }
        }
    }

    /// Draws the test copy's screen, if there is one.
    fn draw(&mut self) {
        if let Some((_, screen)) = &mut self.screen {
            self.minos.draw(screen, self.now);
        }
    }

    /// Goes on for so long.
    pub fn run_for(&mut self, time: Moment) {
        let end = self.now + time;
        while self.now < end {
            self.look();
        }
    }

    /// Goes on until the prompt may come, and gives the time.
    pub fn run_to_prompt(&mut self) -> Moment {
        while !self.minos.may_prompt_come(self.now) {
            assert!(self.now < 2000, "no prompt after 2 seconds");
            self.look();
        }
        self.now
    }

    /// Goes on until the test copy has finished, and gives the time.
    pub fn run_to_finish(&mut self) -> Moment {
        while !self.minos.has_finished(self.now) {
            assert!(self.now < 30_000, "not finished after 30 seconds");
            self.look();
        }
        self.draw();
        self.now
    }

    /// What the test copy's screen shows.
    pub fn read(&self) -> Reading {
        self.screen.as_ref().expect("it is a test copy").0.read()
    }

    /// The test copy's screen.
    pub fn test_screen(&self) -> &TestScreen {
        &self.screen.as_ref().expect("it is a test copy").0
    }

    /// The steps in words, without the times.
    pub fn step_words(&self) -> Vec<&str> {
        self.steps.iter().map(|(_, step)| step.as_str()).collect()
    }
}

/// What a key types, as one character.
fn character(key: Key) -> char {
    match key {
        Key::Character(character) => character,
        Key::Enter => '\n',
        Key::Backspace => '\u{8}',
        Key::Up => '^',
        Key::Down => 'v',
    }
}

/// A report in the simple form: Shift and its kind, then the keys.
pub fn report(modifiers: u8, keys: &[u8]) -> [u8; 8] {
    let mut report = [0; 8];
    report[0] = modifiers;
    report[2..2 + keys.len()].copy_from_slice(keys);
    report
}

/// The Legion as four public records show it: one controller with 26 ports, both its keyboards,
/// the stick, a camera and Bluetooth.
pub fn legion() -> Controller {
    let camera = Device::new(
        Speed::High,
        (0x30c9, 0x00ac),
        64,
        &[[14, 1, 1], [14, 2, 1], [254, 1, 1]],
    );
    let bluetooth = Device::new(
        Speed::Full,
        (0x8087, 0x0033),
        64,
        &[[224, 1, 1], [224, 1, 1]],
    );
    controller_with(&[
        (1, Device::legion_lights()),
        (6, Device::legion_keyboard()),
        (11, camera),
        (14, bluetooth),
        (17, Device::stick()),
    ])
}

/// A controller like the Legion's, with these devices: 26 ports, 17 and up for USB 3.
pub fn controller_with(devices: &[(u8, Device)]) -> Controller {
    let mut ports = vec![Port::empty(); 26];
    for (port, device) in devices {
        ports[usize::from(*port) - 1] = Port::with(device.clone());
    }
    for port in &mut ports[16..] {
        port.is_usb_3 = true;
    }
    Controller::new(ports)
}
