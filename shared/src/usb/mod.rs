//! USB keyboards: everything minos decides about them, without touching any hardware.
//!
//! A USB controller is given orders and answers them. The kernel carries the orders out; which one
//! comes next is decided here, from what was answered and how much time has passed. So wrong, late
//! and missing answers can all be tried on the Mac.
//!
//! This file holds what both sides agree on. The kernel's main loop goes around like this, without
//! pause until the prompt comes, and from then on each time the timer wakes it:
//!
//! 1. It hands over every [`Answer`] and every piece of [`News`] a controller has for minos.
//! 2. It asks for the next [`Order`] of that controller, a few times at most, and carries each out.
//!    In the USB test copy it draws in between, so that a step is on the screen before it is tried.
//! 3. It asks for key codes, and whether the prompt may come.
//!
//! The words in brackets and quotes are the ones of the standard, "xHCI" for short: the
//! "eXtensible Host Controller Interface", version 1.2. A number such as 4.3 is a section of it.

mod controller_steps;
mod descriptions;
mod device_steps;
pub mod entries;
mod findings;
mod hubs;
mod messages;
pub mod register_values;
mod repeating;
mod reports;
mod test_screen;

use core::fmt::{self, Display, Formatter};

use crate::key_decoding::Key;
use crate::key_meeting::KeyCodes;
use crate::text_screen::TextScreen;

use self::controller_steps::{Around, ControllerSteps};
pub use self::hubs::request_to_forget;

use self::entries::{HubsBetween, PortState};
use self::findings::Findings;
use self::reports::Keys;
use self::test_screen::Drawn;

/// The most USB controllers minos looks at. More are left out.
pub const MOST_CONTROLLERS: usize = 8;
/// The most devices on one controller at a time. Each has its own [`Place`].
pub const MOST_PLACES: usize = 64;
/// The most hubs there may be between a controller and a device (USB 2.0, 4.1.1).
pub const MOST_HUBS: usize = 5;
/// The longest answer a device may give, in bytes.
pub const LONGEST_ANSWER: usize = 4096;

/// Looking for keyboards holds the prompt up for this long at most.
const PROMPT_LIMIT: Moment = 2000;
/// How long the PS/2 keyboard may take to answer.
const PS2_LIMIT: Moment = 100;
/// How long nothing must have changed at any port before minos says that there is no keyboard.
const QUIET_BEFORE_NO_KEYBOARD: Moment = 300;
/// How long nothing must have changed at any port before the test copy has finished.
const QUIET_BEFORE_FINISHED: Moment = 2000;
/// When the test copy finishes, whatever is still to be tried.
const FINISH_LIMIT: Moment = 30_000;

/// A moment, in thousandths of a second since the 2 seconds for USB began. It is always given in
/// from outside, never goes back, and is only for waiting: the clock chip alone tells the time.
pub type Moment = u64;

/// One try of a device: a number below [`MOST_PLACES`], counted for each controller by itself. The
/// kernel keeps memory for each. Another device gets the same place only after the controller has
/// confirmed that it let go of the one before ([`Order::GiveBack`]), or after a reset. So nothing
/// late can be written into memory that belongs to somebody else by then.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Place(pub u8);

/// The way from a controller to a port: the number of a port on the controller itself, then, for each
/// hub on the way, that of the port on this hub. All count from 1, and what is not used is 0. In this
/// order a hub comes right before everything behind it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Way([u8; MOST_HUBS + 1]);

impl Way {
    /// To a port on the controller itself.
    pub const fn to_port(port: u8) -> Way {
        let mut ports = [0; MOST_HUBS + 1];
        ports[0] = port;
        Way(ports)
    }

    /// To a port of the hub that is plugged in at the end of this way. None if there would be more
    /// hubs on it than the standard allows.
    pub fn behind(self, port: u8) -> Option<Way> {
        let mut ports = self.0;
        *ports.get_mut(self.length())? = port;
        Some(Way(ports))
    }

    /// How many ports it leads through.
    fn length(self) -> usize {
        self.0.iter().take_while(|port| **port != 0).count()
    }

    /// The port on the controller itself.
    fn first(self) -> u8 {
        self.0[0]
    }

    /// The last port, the one it leads to.
    fn last(self) -> u8 {
        self.0[self.length().saturating_sub(1)]
    }

    /// The way to the hub the last port belongs to. None if that port is the controller's own.
    fn hub(self) -> Option<Way> {
        let last = self.length().checked_sub(1).filter(|last| *last > 0)?;
        let mut ports = self.0;
        ports[last] = 0;
        Some(Way(ports))
    }

    /// Whether it leads through the hub at the end of another way.
    fn is_behind(self, hub: Way) -> bool {
        let length = hub.length();
        self.length() > length && self.0[..length] == hub.0[..length]
    }

    /// The ports on the hubs, as the controller wants them: 4 bits for each, the hub nearest to it
    /// lowest ("route string", 6.2.2, and USB 3.2, 8.9). There is no number above 15 for a port, so
    /// all those have 15.
    fn route(self) -> u32 {
        const HIGHEST: u8 = 15;
        let ports = self.0[1..].iter().zip(0..);
        ports.fold(0, |route, (&port, place)| {
            route | u32::from(port.min(HIGHEST)) << (4 * place)
        })
    }
}

impl Display for Way {
    /// Writes it as Linux does, such as `2.3.1`.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}", self.first())?;
        for port in &self.0[1..self.length().max(1)] {
            write!(formatter, ".{port}")?;
        }
        Ok(())
    }
}

/// A port: a socket for a device, or the wiring to one inside the PC.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PortNumber {
    /// The controller it belongs to, counted from 1.
    pub controller: u8,
    /// The way there from that controller.
    pub way: Way,
}

impl Display for PortNumber {
    /// Writes it as Linux does, such as `1-6`, or behind hubs `1-2.1`.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}-{}", self.controller, self.way)
    }
}

/// How fast a device talks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speed {
    /// 1.5 million bits a second.
    Low,
    /// 12 million bits a second. Most keyboards.
    Full,
    /// 480 million bits a second.
    High,
    /// 5,000 million bits a second or more: USB 3.
    Super,
}

/// Where a device sits on the PCI bus.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct PciPlace {
    /// The bus.
    pub bus: u8,
    /// The slot on the bus, 0 to 31.
    pub slot: u8,
    /// The function in the slot, 0 to 7.
    pub function: u8,
}

impl Display for PciPlace {
    /// Writes it as Linux does, such as `00:14.0`.
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let PciPlace {
            bus,
            slot,
            function,
        } = self;
        write!(formatter, "{bus:02x}:{slot:02x}.{function}")
    }
}

/// A USB controller, as found on the PCI bus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ControllerFacts {
    /// Where it is.
    pub place: PciPlace,
    /// Its maker's number.
    pub maker: u16,
    /// The maker's number for this device.
    pub device: u16,
    /// Whether it is a USB 3 controller ("xHCI"). The kernel takes no orders for any other.
    pub is_usb_3: bool,
}

/// What minos can tell a controller to do. Orders to a device go through its controller too.
///
/// The orders above [`Order::AskForDeviceNumber`] are answered at once, all but
/// [`Order::TakeBack`]. The others take time, and only one of them is under way at any moment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Order {
    /// Let it answer, and let it reach memory: two settings on the PCI bus.
    AllowAccess,
    /// Ask the firmware to let go of it. [`ControllerState::firmware_holds_it`] tells when it has.
    AskFirmwareToLetGo,
    /// Take it, whether or not the firmware has let go, and switch off the firmware's own
    /// interrupts for it ("SMI"). Belongs after [`Order::AskFirmwareToLetGo`] in both cases.
    Take,
    /// Read its state. Answered by [`Answer::State`].
    ReadState,
    /// Stop it. [`ControllerState::is_stopped`] tells when it has.
    Stop,
    /// Take away its access to memory, for good.
    CutOff,
    /// Reset it. It has ended once [`ControllerState::is_resetting`] is over; only then does
    /// [`ControllerState::is_ready`] count (5.4.1). The kernel itself leaves the controller alone
    /// for the first 1 ms. This also drops whatever order was under way.
    Reset,
    /// Give it its lists and start it. Answered by [`Answer::Started`].
    SetUpAndStart,
    /// Read the state of all ports. Answered by [`Answer::Ports`]. Allowed as soon as the
    /// controller is ready, before the reset too.
    ReadAllPorts,
    /// Reset a port. Done means only that it has begun; the end comes as [`News::Port`].
    ResetPort {
        /// Its number, from 1.
        port: u8,
    },
    /// Take note of a port's news, or it sends no more. Answered by [`Answer::Port`].
    ClearPortNews {
        /// Its number, from 1.
        port: u8,
    },
    /// Take back the order under way, which then gets no answer of its own any more. Besides the
    /// orders answered at once, this is the only one allowed while another is under way. For an
    /// order to the controller itself the answer comes once it has let go of it (4.6.1.2). A
    /// question to a device is only forgotten, which is answered at once; its control channel must
    /// then be left alone.
    TakeBack,
    /// Ask the controller for a number for a new device ("Enable Slot"). Answered by
    /// [`Answer::DeviceNumber`].
    AskForDeviceNumber {
        /// The controller's own port that it hangs on. The standard ties the kind of number to it.
        port: u8,
    },
    /// Give the device an address, and make its control channel ("Address Device").
    GiveAddress {
        /// A free place.
        place: Place,
        /// The number the controller gave it.
        device: u8,
        /// The controller's own port that it hangs on, straight or behind hubs.
        port: u8,
        /// The hubs in between.
        hubs: HubsBetween,
        /// How fast it talks.
        speed: Speed,
        /// The most bytes in one message on its control channel, as far as known.
        message_size: u16,
    },
    /// Correct the size of a message on its control channel ("Evaluate Context").
    SetMessageSize {
        /// The device.
        place: Place,
        /// The size the device itself gave.
        size: u16,
    },
    /// Ask the device something. Answered by [`Answer::Bytes`].
    Ask {
        /// The device.
        place: Place,
        /// The request. Its last two bytes say how many bytes may come, [`LONGEST_ANSWER`] at
        /// most.
        request: [u8; 8],
    },
    /// Tell the device something.
    Tell {
        /// The device.
        place: Place,
        /// The request. Its last two bytes say how many bytes go with it: 0 or 1.
        request: [u8; 8],
        /// What goes with it, if anything.
        byte: Option<u8>,
    },
    /// Tell a hub to forget a message of a device behind it that broke while the hub was translating
    /// it ("CLEAR_TT_BUFFER"; USB 2.0, 11.17.5). Else the hub may keep the room for it for good. The
    /// kernel puts the request together, because only the controller knows the device's address.
    ForgetMessage {
        /// The hub.
        hub: Place,
        /// The device. Its number must not have been given back yet.
        device: Place,
        /// Which way the message went.
        from_device: bool,
    },
    /// Make the control channel usable again after the device refused or a message went wrong
    /// ("Reset Endpoint").
    ClearRefusal {
        /// The device.
        place: Place,
    },
    /// Open the channel its keys come through ("Configure Endpoint").
    OpenKeyChannel {
        /// The device.
        place: Place,
        /// The channel as the device names it, such as `0x81` ("endpoint address").
        channel: u8,
        /// The most bytes in one message: the lower 11 bits of "wMaxPacketSize".
        size: u16,
        /// How many further messages may follow at once, 0 to 2: bits 11 and 12 of
        /// "wMaxPacketSize". Only a device of high speed has any.
        burst: u8,
        /// How often the device wants to be asked, as it says it itself ("bInterval").
        interval: u8,
        /// How fast it talks, which decides what the interval means.
        speed: Speed,
    },
    /// Tell the controller that a device is a hub, and what it has to know to reach the devices
    /// behind it ("Configure Endpoint" once more). Comes before any of them gets an address.
    SayItIsHub {
        /// The hub.
        place: Place,
        /// How many ports it has.
        port_count: u8,
        /// How long it needs between two messages it translates, as it says it itself ("TT think
        /// time"). Always 0 for a hub of 12 Mb/s, which translates nothing.
        think_time: u8,
    },
    /// Hand over the empty reports, which the controller fills as keys are pressed. From here on
    /// [`News::Report`] comes, and the kernel hands each report over again by itself.
    HandOverReports {
        /// The device.
        place: Place,
    },
    /// Make the key channel usable again and hand over the empty reports anew. If the device
    /// itself must be told that its refusal is over, that comes before this.
    ClearKeyChannel {
        /// The device.
        place: Place,
    },
    /// Give the device's number back ("Disable Slot"), which also closes its key channel. Only
    /// [`Answer::Done`] says that the controller is done with the memory of its place (4.6.4), and
    /// only then may the place be used again.
    GiveBack {
        /// The device, if it got as far as having a place.
        place: Option<Place>,
        /// The number the controller gave it.
        device: u8,
    },
}

/// How an order ended. Exactly one comes for each order, unless it was taken back or a reset came
/// in between. An order that takes time may never be answered: then minos takes it back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer<'a> {
    /// It was carried out, or has begun where the order says so.
    Done,
    /// The controller's state, asked for by [`Order::ReadState`].
    State(ControllerState),
    /// It is set up and told to start. [`ControllerState::is_stopped`] tells when it runs.
    Started {
        /// How many ports it has. They are numbered from 1.
        port_count: u8,
        /// Which of them are for USB 3 devices. A socket for these has a second port, for older
        /// ones.
        usb_3_ports: PortSet,
    },
    /// The state of every port, port 1 first.
    Ports(&'a [PortState]),
    /// The state of one port, after its news has been cleared. The news that was cleared is still
    /// marked in it, since some of it may have come after the kernel last told of it.
    Port(PortState),
    /// The number the controller gave a new device, from 1.
    DeviceNumber(u8),
    /// What the device answered: only the bytes that really came, perhaps none. Fewer than asked
    /// for ("short packet", code 13) is a good answer.
    Bytes(&'a [u8]),
    /// It went wrong. The number is the controller's own for what happened ("completion code",
    /// table 6-90).
    Refused(u8),
    /// The kernel could not even give the order.
    NotPossible(NotPossible),
}

/// Why the kernel could not carry an order out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotPossible {
    /// There is no memory left.
    NoMemory,
    /// The controller cannot reach the memory that is left: it only knows addresses below 4 GB.
    MemoryOutOfReach,
    /// What the controller says about itself makes no sense, or the order does not.
    Senseless,
    /// The controller does not answer: its registers read all ones.
    Silent,
}

/// What a controller has for minos without being asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum News<'a> {
    /// Something changed at a port. It sends no more until [`Order::ClearPortNews`].
    Port {
        /// Its number, from 1.
        port: u8,
        /// Its state now.
        state: PortState,
    },
    /// A keyboard sent a report, or a hub did about its ports.
    Report {
        /// The device.
        place: Place,
        /// The bytes that really came.
        bytes: &'a [u8],
    },
    /// Nothing more comes from a keyboard or a hub: reading it went wrong.
    ReadingStopped {
        /// The device.
        place: Place,
        /// The controller's own number for what happened.
        code: u8,
    },
    /// The controller says that it is broken, or it no longer answers. Told once for each start.
    Broken(ControllerState),
}

/// The state of a controller, with the raw values behind it for the test copy.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ControllerState {
    /// Its registers read all ones: nothing answers there. The rest then means nothing.
    pub is_silent: bool,
    /// The firmware still holds it.
    pub firmware_holds_it: bool,
    /// A reset is still going on ("HCRST"). Until it ends, nothing else here counts but
    /// [`ControllerState::is_silent`].
    pub is_resetting: bool,
    /// It is ready to take orders ("Controller Not Ready" is over), and no reset is going on.
    pub is_ready: bool,
    /// It has stopped.
    pub is_stopped: bool,
    /// It says that something inside it went wrong for good.
    pub is_broken: bool,
    /// The register that takes orders ("USBCMD"). 0 while the controller is not ready before its
    /// first reset, since only its state may be touched then.
    pub command: u32,
    /// The register that tells its state ("USBSTS").
    pub status: u32,
    /// Its settings on the PCI bus.
    pub pci_command: u16,
    /// Its state on the PCI bus.
    pub pci_status: u16,
}

/// A set of ports.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PortSet([u64; 4]);

impl PortSet {
    /// A set with nothing in it.
    pub const EMPTY: PortSet = PortSet([0; 4]);

    /// Adds a port.
    pub fn add(&mut self, port: u8) {
        self.0[usize::from(port / 64)] |= 1 << (port % 64);
    }

    /// Whether a port is in it.
    pub fn contains(&self, port: u8) -> bool {
        self.0[usize::from(port / 64)] & 1 << (port % 64) != 0
    }

    /// Takes a port out.
    fn remove(&mut self, port: u8) {
        self.0[usize::from(port / 64)] &= !(1 << (port % 64));
    }

    /// Whether nothing is in it.
    fn is_empty(self) -> bool {
        self.first().is_none()
    }

    /// The lowest port in it.
    fn first(self) -> Option<u8> {
        self.iter().next()
    }

    /// Its ports, the lowest first.
    fn iter(self) -> impl Iterator<Item = u8> {
        (0..=u8::MAX).filter(move |&port| self.contains(port))
    }
}

/// A memory guard ("IOMMU"), and what became of it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuardFacts {
    /// The address of its registers.
    pub address: u64,
    /// Its state before minos touched it.
    pub before: GuardState,
    /// What became of it.
    pub result: GuardResult,
}

/// The state of a memory guard. Printed as on the test copy, such as `c0000000/0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GuardState {
    /// Its own account of what is switched on ("global status").
    pub status: u32,
    /// Whether it also keeps a part of memory from every device ("protected memory").
    pub protects_memory: bool,
}

impl Display for GuardState {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let GuardState {
            status,
            protects_memory,
        } = self;
        write!(formatter, "{status:08x}/{}", u8::from(*protects_memory))
    }
}

/// What became of a memory guard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuardResult {
    /// It is on, and minos is about to switch it off.
    AboutToBeSwitchedOff,
    /// It was off already.
    Off,
    /// It was on, and minos switched it off.
    SwitchedOff,
    /// It is on: it did not obey. This is its state after the try.
    StillOn(GuardState),
    /// It guards nothing but graphics, so minos leaves it alone.
    GraphicsOnly,
    /// It guards no USB controller, so minos leaves it alone.
    NotForUsb,
}

/// What the kernel tells about the PS/2 keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ps2News {
    /// It is about to be asked to report its keys.
    Asked,
    /// It said that it understood.
    Answered,
}

/// Where a key came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeySource {
    /// The PS/2 keyboard.
    Ps2,
    /// A USB keyboard.
    Usb {
        /// Its controller, from 1.
        controller: u8,
        /// Its place there.
        place: Place,
    },
}

/// What minos is trying at a moment. Printed as `<where>: <step>`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Step {
    /// What it is tried on.
    pub subject: StepSubject,
    /// The step in words.
    pub words: &'static str,
}

/// What a step is tried on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepSubject {
    /// A controller, by its number from 1.
    Controller(u8),
    /// The memory guards.
    MemoryGuard,
    /// The PS/2 keyboard.
    Ps2,
    /// One port, and the device in it.
    Port(PortNumber),
    /// All ports together.
    AllPorts,
}

impl Display for Step {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self.subject {
            StepSubject::Controller(number) => write!(formatter, "Controller {number}")?,
            StepSubject::MemoryGuard => formatter.write_str("Memory guard")?,
            StepSubject::Ps2 => formatter.write_str("PS/2")?,
            StepSubject::Port(port) => write!(formatter, "Port {port}")?,
            StepSubject::AllPorts => formatter.write_str("All ports")?,
        }
        write!(formatter, ": {}", self.words)
    }
}

/// A message about keyboards on the opening screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Message {
    /// There is no keyboard minos can use.
    NoKeyboard,
    /// A USB keyboard could not be made ready.
    KeyboardFailed,
    /// A USB device failed before it said what it is.
    DeviceFailed,
    /// A USB controller could not be started.
    ControllerFailed,
}

/// All that minos knows about USB, and what it does next. The kernel has one, in memory of its own
/// from the first moment on, so [`UsbDecisions::new`] must stay `const`.
#[derive(Debug)]
pub struct UsbDecisions {
    /// The steps of each controller, in the order they were found.
    controllers: [ControllerSteps; MOST_CONTROLLERS],
    /// How many of them there are.
    controller_count: u8,
    /// What was found so far.
    findings: Findings,
    /// The keys of all USB keyboards.
    keys: Keys,
    /// Whether the kernel can hand out memory.
    memory_is_ready: bool,
    /// The step tried last.
    last_step: Option<Step>,
    /// When the kernel looked after USB last.
    last_look: Moment,
    /// What the test copy's screen shows.
    drawn: Drawn,
}

impl UsbDecisions {
    /// Nothing found yet.
    #[expect(
        clippy::new_without_default,
        reason = "only the kernel makes one, once"
    )]
    pub const fn new() -> UsbDecisions {
        UsbDecisions {
            controllers: [ControllerSteps::NOT_USED; MOST_CONTROLLERS],
            controller_count: 0,
            findings: Findings::new(),
            keys: Keys::new(),
            memory_is_ready: false,
            last_step: None,
            last_look: 0,
            drawn: Drawn::NOTHING,
        }
    }

    // What the kernel tells once.

    /// Adds a controller. The first gets number 1. The USB 3 ones come first. Never more than
    /// [`MOST_CONTROLLERS`] in all.
    pub fn add_controller(&mut self, facts: ControllerFacts) {
        let index = usize::from(self.controller_count);
        let Some(steps) = self.controllers.get_mut(index) else {
            return;
        };
        self.controller_count += 1;
        if facts.is_usb_3 {
            steps.begin(self.controller_count);
        }
        self.findings.add_controller(index, facts);
    }

    /// The kernel is about to look at the memory guards.
    pub fn begin_guards(&mut self) {
        self.last_step = Some(Step {
            subject: StepSubject::MemoryGuard,
            words: "switching it off",
        });
    }

    /// Adds a memory guard. One that has to be switched off is added twice: before that, as
    /// [`GuardResult::AboutToBeSwitchedOff`], and again once it is known what became of it.
    pub fn add_guard(&mut self, facts: GuardFacts) {
        self.findings.add_guard(facts);
    }

    /// How many guards the PC has besides those that were added. minos has not looked at them,
    /// because there were too many or because they cannot be reached.
    pub fn add_guards_left_out(&mut self, count: usize) {
        self.findings.guards_left_out += count;
    }

    /// Tells about the PS/2 keyboard. A PC without that part never answers. By now all guards are
    /// known.
    pub fn tell_ps2(&mut self, news: Ps2News, now: Moment) {
        self.findings.know_all_guards();
        match news {
            Ps2News::Asked => {
                self.findings.ps2.asked = Some(now);
                self.last_step = Some(Step {
                    subject: StepSubject::Ps2,
                    words: "asking the keyboard",
                });
            }
            Ps2News::Answered => self.findings.ps2_answered(),
        }
    }

    /// The kernel can hand out memory from here on. Until this is called, a controller that has
    /// stopped gets no further order.
    pub fn memory_is_ready(&mut self) {
        self.findings.know_all_guards();
        self.memory_is_ready = true;
    }

    // The orders.

    /// The next order for a controller, if there is one. Also asked while an order is under way,
    /// since its time may be over.
    pub fn next_order(&mut self, controller: u8, now: Moment) -> Option<Order> {
        self.last_look = now;
        let memory_is_ready = self.memory_is_ready;
        let (steps, mut around) = self.steps_of(controller, now)?;
        let step_before = steps.step();
        let order = steps.next_order(memory_is_ready, &mut around);
        let step = steps.step();
        // With several controllers side by side, the one that did something last is shown: if the
        // PC stops there, it was this.
        if order.is_some() || step != step_before {
            self.last_step = Some(step);
        }
        order
    }

    /// How the order under way ended.
    pub fn take_answer(&mut self, controller: u8, answer: Answer, now: Moment) {
        if let Some((steps, mut around)) = self.steps_of(controller, now) {
            steps.take_answer(answer, &mut around);
        }
    }

    /// Something a controller has to say by itself.
    pub fn take_news(&mut self, controller: u8, news: News, now: Moment) {
        if let Some((steps, mut around)) = self.steps_of(controller, now) {
            steps.take_news(news, &mut around);
        }
    }

    /// The steps of a controller, and what they need from outside.
    fn steps_of(
        &mut self,
        controller: u8,
        now: Moment,
    ) -> Option<(&mut ControllerSteps, Around<'_>)> {
        let index = usize::from(controller).checked_sub(1)?;
        let steps = self.controllers.get_mut(index)?;
        let around = Around {
            now,
            findings: &mut self.findings,
            keys: &mut self.keys,
        };
        Some((steps, around))
    }

    /// Whether every USB 3 controller has stopped or been cut off, so that none writes to memory
    /// any more.
    pub fn all_have_stopped(&self) -> bool {
        self.controllers.iter().all(ControllerSteps::has_stopped)
    }

    // The keys.

    /// The next key codes from a USB keyboard, repeats of a held key included. All reports that
    /// are there must have been handed over before.
    pub fn next_key_codes(&mut self, now: Moment) -> Option<(KeySource, KeyCodes)> {
        self.keys.next_codes(now)
    }

    /// Tells what minos understood from some codes, of either kind of keyboard.
    pub fn key_understood(&mut self, from: KeySource, codes: KeyCodes, key: Option<Key>) {
        match from {
            KeySource::Ps2 => self.findings.ps2_codes(codes, key),
            KeySource::Usb { controller, place } => {
                let way = usize::from(controller)
                    .checked_sub(1)
                    .and_then(|index| self.controllers.get(index))
                    .and_then(|steps| steps.keyboard_way(place));
                if let Some(way) = way {
                    let port = PortNumber { controller, way };
                    self.findings.usb_codes(port, codes, key);
                }
            }
        }
    }

    /// Tells whether Caps Lock is on. The light for it follows on every USB keyboard.
    pub fn show_caps_lock(&mut self, is_on: bool) {
        for steps in &mut self.controllers {
            steps.show_caps_lock(is_on);
        }
    }

    // The prompt.

    /// Whether the prompt may come: all has been tried, or the 2 seconds are over.
    pub fn may_prompt_come(&mut self, now: Moment) -> bool {
        if now >= PROMPT_LIMIT {
            return true;
        }
        let has_keyboard =
            || self.findings.ps2.keyboard.is_some() || self.findings.ready_keyboards() > 0;
        self.controllers_are_all_tried(now)
            && (has_keyboard()
                || self.ps2_is_settled(now) && self.ports_are_quiet(QUIET_BEFORE_NO_KEYBOARD, now))
    }

    /// Whether everything was tried on every controller.
    fn controllers_are_all_tried(&self, now: Moment) -> bool {
        self.memory_is_ready && self.controllers.iter().all(|steps| steps.is_all_tried(now))
    }

    /// Whether the PS/2 keyboard has answered, or had its time to.
    fn ps2_is_settled(&self, now: Moment) -> bool {
        let ps2 = &self.findings.ps2;
        ps2.keyboard.is_some() || ps2.asked.is_some_and(|asked| now >= asked + PS2_LIMIT)
    }

    /// Whether nothing has changed at any port for so long. A PC without a USB 3 controller that
    /// runs has no ports.
    fn ports_are_quiet(&self, time: Moment, now: Moment) -> bool {
        self.controllers
            .iter()
            .filter(|steps| steps.runs())
            .all(|steps| now >= steps.last_port_news() + time)
    }

    /// The message that belongs on the opening screen, if any.
    pub fn opening_message(&self) -> Option<Message> {
        self.findings.message()
    }

    // The USB test copy.

    /// Whether everything was tried, so that minos only listens for devices that come late.
    fn is_all_tried(&self, now: Moment) -> bool {
        self.controllers_are_all_tried(now)
            && self.ps2_is_settled(now)
            && !self.controllers.iter().any(ControllerSteps::is_taking_back)
    }

    /// Whether all was tried and no order is under way, so that there is no step to show. The light
    /// of a keyboard, for one, is set long after all was tried.
    fn is_between_steps(&self, now: Moment) -> bool {
        self.is_all_tried(now)
            && !self
                .controllers
                .iter()
                .any(ControllerSteps::has_order_under_way)
    }

    /// Whether the test copy has finished looking: all is tried and no port has changed for 2
    /// seconds, or the 30 seconds are over.
    pub fn has_finished(&self, now: Moment) -> bool {
        self.findings.is_finished()
            || now >= FINISH_LIMIT
            || self.is_all_tried(now) && self.ports_are_quiet(QUIET_BEFORE_FINISHED, now)
    }

    /// Draws the test copy's one screen: only what has changed since the last time.
    pub fn draw(&mut self, screen: &mut TextScreen, now: Moment) {
        self.last_look = now;
        if !self.findings.is_finished() && self.has_finished(now) {
            self.findings.finish();
        }
        let step = if self.findings.is_finished() {
            None
        } else if self.is_between_steps(now) {
            Some(Step {
                subject: StepSubject::AllPorts,
                words: "listening for late devices",
            })
        } else {
            self.last_step
        };
        self.drawn.draw(screen, &mut self.findings, step);
    }

    /// The step under way, for the crash screen. None once all has been tried, unless an order is
    /// under way all the same.
    pub fn step_under_way(&self) -> Option<Step> {
        self.last_step
            .filter(|_| !self.is_between_steps(self.last_look))
    }
}
