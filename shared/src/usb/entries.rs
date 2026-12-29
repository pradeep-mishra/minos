//! The numbers minos and a USB controller write for each other: how each is made, and how it is read.
//!
//! A controller and minos talk through lists in memory. What stands in them is fixed by the
//! standard ("xHCI 1.2"), bit by bit. A real controller reads every one of these numbers, while the
//! emulator skips many. So they are made here, where they can be checked on the Mac against the
//! standard; the kernel only puts them in their places. Each part names its section.

use super::Speed;

/// Bytes in an entry of a list ("transfer request block", TRB).
pub const ENTRY_SIZE: usize = 16;
/// The number of a device's control channel at the controller ("device context index", DCI).
pub const CONTROL_CHANNEL: u8 = 1;

/// The answer codes minos has to know (table 6-90). All others only go on the photo.
pub mod code {
    /// All went well.
    pub const SUCCESS: u8 = 1;
    /// Fewer bytes came than there was room for ("short packet"). That is a good answer: a device
    /// may always send less (4.10.1.1).
    pub const FEWER_BYTES: u8 = 13;
}

// The state of a port.

/// The state of a port, as its register gives it ("PORTSC", 5.4.8).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PortState(pub u32);

impl PortState {
    /// A device is plugged in ("CCS").
    const HAS_DEVICE: u32 = 1 << 0;
    /// The port is on ("PED"). Writing 1 switches it off.
    const IS_ON: u32 = 1 << 1;
    /// It is being reset ("PR"). Writing 1 begins that.
    const RESET: u32 = 1 << 4;
    /// It has power ("PP").
    const HAS_POWER: u32 = 1 << 9;
    /// The settings that a write must repeat, or they change: power, the light, and what may wake
    /// the PC ("PP", "PIC", "WCE", "WDE", "WOE").
    const SETTINGS: u32 = Self::HAS_POWER | 0b11 << 14 | 0b111 << 25;
    /// The bits that say what has changed, seven in all, from "CSC" to "CEC". Writing 1 clears one.
    const ALL_NEWS: u32 = 0b111_1111 << 17;
    /// Something was plugged in or pulled out ("CSC").
    const DEVICE_NEWS: u32 = 1 << 17;
    /// A reset has ended ("PRC").
    const RESET_NEWS: u32 = 1 << 21;
    /// Resets a USB 3 port together with its wiring ("warm reset", "WPR").
    const WARM_RESET: u32 = 1 << 31;

    /// Whether a device is plugged in.
    pub fn has_device(self) -> bool {
        self.0 & Self::HAS_DEVICE != 0
    }

    /// Whether the port is on, so that a device in it can be spoken to.
    pub fn is_on(self) -> bool {
        self.0 & Self::IS_ON != 0
    }

    /// Whether a reset is going on.
    pub fn is_being_reset(self) -> bool {
        self.0 & Self::RESET != 0
    }

    /// Whether the port has power.
    pub fn has_power(self) -> bool {
        self.0 & Self::HAS_POWER != 0
    }

    /// Whether a device was plugged in or pulled out since this news was last cleared.
    pub fn has_device_news(self) -> bool {
        self.0 & Self::DEVICE_NEWS != 0
    }

    /// Whether a reset has ended since this news was last cleared.
    pub fn has_reset_news(self) -> bool {
        self.0 & Self::RESET_NEWS != 0
    }

    /// Whether anything has changed since the news were last cleared.
    pub(super) fn has_any_news(self) -> bool {
        self.0 & Self::ALL_NEWS != 0
    }

    /// The same state, but the port is off.
    pub(super) fn switched_off(self) -> PortState {
        PortState(self.0 & !Self::IS_ON)
    }

    /// The controller's own number for how fast the device talks ("port speed").
    pub fn speed_number(self) -> u8 {
        (self.0 >> 10 & 0b1111) as u8
    }

    /// How fast the device talks. For a USB 2 port this is only known once its reset has ended.
    pub fn speed(self) -> Option<Speed> {
        match self.speed_number() {
            0 => None,
            1 => Some(Speed::Full),
            2 => Some(Speed::Low),
            3 => Some(Speed::High),
            _ => Some(Speed::Super),
        }
    }

    /// This state, with the news of an earlier one still marked in it.
    pub fn with_news_of(self, earlier: PortState) -> PortState {
        PortState(self.0 | earlier.0 & Self::ALL_NEWS)
    }

    // What to write. A port's register is dangerous to write back as it was read: some bits that
    // read 1 mean "do it" when written. So a write holds the settings, and what it is for.

    /// What to write to clear all news at once. Any left over would keep the port from ever telling
    /// anything again (4.19.2).
    pub fn to_clear_news(self) -> u32 {
        self.0 & Self::SETTINGS | Self::ALL_NEWS
    }

    /// What to write to begin a reset. A USB 3 port gets the deeper one, since it only needs help
    /// at all when its wiring got stuck (4.19.5.1).
    pub fn to_reset(self, is_usb_3: bool) -> u32 {
        let kind = if is_usb_3 {
            Self::WARM_RESET
        } else {
            Self::RESET
        };
        self.0 & Self::SETTINGS | kind
    }

    /// What to write to give the port power.
    pub fn to_switch_power_on(self) -> u32 {
        self.0 & Self::SETTINGS | Self::HAS_POWER
    }
}

/// The controller's own number for a speed (table 7-13). For USB 3 there are several, and the port
/// says which.
pub fn speed_number(speed: Speed, port: PortState) -> u8 {
    match speed {
        Speed::Full => 1,
        Speed::Low => 2,
        Speed::High => 3,
        Speed::Super => port.speed_number().max(4),
    }
}

// What a controller says about itself.

/// How many whole pages of memory a controller wants for its own work ("scratchpad buffers", 4.20).
/// `parameters` is its register "HCSPARAMS2" (5.3.4), where the number stands in two pieces.
pub fn working_page_count(parameters: u32) -> usize {
    let upper = parameters >> 21 & 0b1_1111;
    let lower = parameters >> 27;
    (upper << 5 | lower) as usize
}

/// The size of a device's descriptions in memory ("context"), by the controller's register
/// "HCCPARAMS1" (5.3.6): 32 bytes for each part of it, or 64 with the upper half unused (6.2.1).
pub fn context_size(parameters: u32) -> usize {
    const LARGE: u32 = 1 << 2;
    if parameters & LARGE != 0 { 64 } else { 32 }
}

// Entries of the lists.

/// One entry of a list. Its last number holds the turn bit, which the kernel puts in when it writes
/// the entry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Entry(pub [u32; 4]);

/// The turn bit ("cycle bit"): whose turn an entry is. An entry counts once its bit has the value
/// that belongs to this round through the list (4.9.2).
pub const TURN: u32 = 1;

/// Which way data goes with a request to a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Data {
    /// The device answers with this many bytes at most.
    In(u16),
    /// This many bytes go to the device.
    Out(u16),
    /// None.
    None,
}

/// The kinds of entries ("TRB type", table 6-91), in place inside an entry's last number.
mod kind {
    /// Reports from a keyboard ("Normal").
    pub const REPORT: u32 = 1 << 10;
    /// The request itself ("Setup Stage").
    pub const REQUEST: u32 = 2 << 10;
    /// What goes with it or comes back ("Data Stage").
    pub const DATA: u32 = 3 << 10;
    /// The other side's "understood" ("Status Stage").
    pub const UNDERSTOOD: u32 = 4 << 10;
    /// Leads back to the start of the list ("Link").
    pub const LINK: u32 = 6 << 10;
    /// Order: give me a device number ("Enable Slot").
    pub const NEW_NUMBER: u32 = 9 << 10;
    /// Order: take a device number back ("Disable Slot").
    pub const NUMBER_BACK: u32 = 10 << 10;
    /// Order: give a device its address ("Address Device").
    pub const ADDRESS: u32 = 11 << 10;
    /// Order: open or close channels ("Configure Endpoint").
    pub const CHANNELS: u32 = 12 << 10;
    /// Order: correct what is known of a device ("Evaluate Context").
    pub const CORRECT: u32 = 13 << 10;
    /// Order: end a channel's halt ("Reset Endpoint").
    pub const END_HALT: u32 = 14 << 10;
    /// Order: stop a channel ("Stop Endpoint").
    pub const STOP: u32 = 15 << 10;
    /// Order: read a channel's list from another place on ("Set TR Dequeue Pointer").
    pub const READ_ON_FROM: u32 = 16 << 10;
}

/// Tell when this entry is done ("interrupt on completion", IOC). minos sees that in the
/// controller's list; nothing interrupts.
const TELL: u32 = 1 << 5;
/// Tell when fewer bytes came than there was room for ("interrupt on short packet", ISP).
const TELL_FEWER: u32 = 1 << 2;
/// Data goes from the device to the PC ("DIR").
const FROM_DEVICE: u32 = 1 << 16;

/// Splits an address into the two halves the entries hold.
fn halves(address: u64) -> [u32; 2] {
    [address as u32, (address >> 32) as u32]
}

impl Entry {
    /// The last entry of a list: go back to its start, where the turn changes ("toggle cycle",
    /// 6.4.4.1).
    pub fn link(start: u64) -> Entry {
        const TURN_CHANGES: u32 = 1 << 1;
        let [low, high] = halves(start);
        Entry([low, high, 0, kind::LINK | TURN_CHANGES])
    }

    /// The first entry of a question: the request's 8 bytes, which stand in the entry itself
    /// (6.4.1.2.1).
    ///
    /// The "transfer type" tells the controller whether data follows and which way: 3 when an
    /// answer comes in, 2 when data goes out, 0 without data. A real controller goes by it (4.3
    /// step 7, 4.11.2.2); the emulator looks into the request instead.
    pub fn request(request: [u8; 8], data: Data) -> Entry {
        const STANDS_IN_ENTRY: u32 = 1 << 6;
        const LENGTH: u32 = 8;
        let [a, b, c, d, e, f, g, h] = request;
        let transfer_type = match data {
            Data::None => 0,
            Data::Out(_) => 2,
            Data::In(_) => 3,
        };
        Entry([
            u32::from_le_bytes([a, b, c, d]),
            u32::from_le_bytes([e, f, g, h]),
            LENGTH,
            kind::REQUEST | STANDS_IN_ENTRY | transfer_type << 16,
        ])
    }

    /// The second entry of a question: where the data is or goes (6.4.1.2.2). None when there is no
    /// data.
    pub fn data(address: u64, data: Data) -> Option<Entry> {
        let [low, high] = halves(address);
        let (length, direction) = match data {
            Data::None => return None,
            Data::In(length) => (length, FROM_DEVICE | TELL_FEWER),
            Data::Out(length) => (length, 0),
        };
        Some(Entry([low, high, length.into(), kind::DATA | direction]))
    }

    /// The last entry of a question: "understood", which goes the other way than the data, and
    /// towards the PC when there was none (6.4.1.2.3, table 4-7).
    pub fn understood(data: Data) -> Entry {
        let direction = match data {
            Data::In(_) => 0,
            Data::Out(_) | Data::None => FROM_DEVICE,
        };
        Entry([0, 0, 0, kind::UNDERSTOOD | direction | TELL])
    }

    /// Room for one report of a keyboard (6.4.1.1).
    pub fn report(address: u64, length: u16) -> Entry {
        let [low, high] = halves(address);
        Entry([low, high, length.into(), kind::REPORT | TELL | TELL_FEWER])
    }

    /// Asks for a number for a new device (6.4.3.2). `port_kind` is the number the controller
    /// itself gives for ports of this kind ("slot type").
    pub fn new_device_number(port_kind: u8) -> Entry {
        Entry([
            0,
            0,
            0,
            kind::NEW_NUMBER | u32::from(port_kind & 0x1f) << 16,
        ])
    }

    /// Gives a device number back (6.4.3.3).
    pub fn device_number_back(device: u8) -> Entry {
        Entry([0, 0, 0, kind::NUMBER_BACK | for_device(device)])
    }

    /// Gives a device its address, as the description at `input` says (6.4.3.4).
    pub fn give_address(input: u64, device: u8) -> Entry {
        let [low, high] = halves(input);
        Entry([low, high, 0, kind::ADDRESS | for_device(device)])
    }

    /// Opens a channel, as the description at `input` says (6.4.3.5).
    pub fn open_channel(input: u64, device: u8) -> Entry {
        let [low, high] = halves(input);
        Entry([low, high, 0, kind::CHANNELS | for_device(device)])
    }

    /// Corrects the size of a message on the control channel, as the description at `input` says
    /// (6.4.3.6).
    pub fn correct(input: u64, device: u8) -> Entry {
        let [low, high] = halves(input);
        Entry([low, high, 0, kind::CORRECT | for_device(device)])
    }

    /// Ends the halt of a channel (6.4.3.7).
    pub fn end_halt(device: u8, channel: u8) -> Entry {
        Entry([
            0,
            0,
            0,
            kind::END_HALT | for_device(device) | for_channel(channel),
        ])
    }

    /// Stops a channel, whatever it is waiting for (6.4.3.8).
    pub fn stop_channel(device: u8, channel: u8) -> Entry {
        Entry([
            0,
            0,
            0,
            kind::STOP | for_device(device) | for_channel(channel),
        ])
    }

    /// Makes the controller go on at another place of a channel's list (6.4.3.9). `turn` is the
    /// turn bit the entry there will have.
    pub fn read_on_from(address: u64, turn: u32, device: u8, channel: u8) -> Entry {
        let [low, high] = halves(address);
        Entry([
            low | turn,
            high,
            0,
            kind::READ_ON_FROM | for_device(device) | for_channel(channel),
        ])
    }
}

/// Names a device in an entry's last number ("slot ID").
fn for_device(device: u8) -> u32 {
    u32::from(device) << 24
}

/// Names one of its channels ("endpoint ID").
fn for_channel(channel: u8) -> u32 {
    u32::from(channel) << 16
}

// What the controller writes into its own list.

/// What an entry of the controller's list tells ("event", 6.4.2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Something came or went on a channel ("Transfer Event").
    Transfer {
        /// The entry it is about, by its address.
        entry: u64,
        /// How it ended.
        code: u8,
        /// How many bytes of the room in that entry were not used.
        left_over: u32,
        /// The device's number.
        device: u8,
        /// The channel.
        channel: u8,
    },
    /// An order has ended ("Command Completion Event").
    Order {
        /// The order's entry, by its address.
        entry: u64,
        /// How it ended.
        code: u8,
        /// The device it was about, or the new number.
        device: u8,
    },
    /// Something changed at a port ("Port Status Change Event").
    Port {
        /// The port's number, from 1.
        port: u8,
    },
    /// Anything else, which minos has no use for.
    Other,
}

impl Event {
    /// Reads an entry of the controller's list.
    pub fn read(Entry([low, high, status, control]): Entry) -> Event {
        let address = u64::from(high) << 32 | u64::from(low);
        let code = (status >> 24) as u8;
        let device = (control >> 24) as u8;
        match control >> 10 & 0x3f {
            32 => Event::Transfer {
                entry: address,
                code,
                left_over: status & 0xff_ffff,
                device,
                channel: (control >> 16 & 0x1f) as u8,
            },
            33 => Event::Order {
                entry: address,
                code,
                device,
            },
            34 => Event::Port {
                port: (low >> 24) as u8,
            },
            _ => Event::Other,
        }
    }
}

/// Says where a list of news is that is in one piece, and how many entries it has ("event ring
/// segment table entry", 6.5).
pub fn news_piece(start: u64, length: u16) -> [u32; 4] {
    let [low, high] = halves(start);
    [low, high, length.into(), 0]
}

/// How many bytes really came: the room there was, less what was left over (4.10.1.1). A controller
/// that says more was left over than there was room gets 0.
pub fn bytes_that_came(room: usize, left_over: u32) -> usize {
    room.saturating_sub(left_over as usize)
}

// Descriptions of a device.

/// The part of an order's description that is the device itself, not one of its channels.
pub const DEVICE_ITSELF: u8 = 0;

/// Which parts of an order's description count ("add context flags", 6.2.5.1): a bit for each. Of a
/// new device it is the device itself and its control channel (4.3.3).
pub const PARTS_OF_NEW_DEVICE: u32 = 1 << DEVICE_ITSELF | 1 << CONTROL_CHANNEL;
/// To correct the size of its messages it is the control channel alone (4.6.7).
pub const PARTS_TO_CORRECT: u32 = 1 << CONTROL_CHANNEL;

/// To open a channel it is that one, and the device itself, whose last channel changes (4.6.6).
pub fn parts_to_open(channel: u8) -> u32 {
    1 << DEVICE_ITSELF | 1 << channel
}

/// Where a part stands in an order's description, in bytes from its start. Before the parts comes
/// one of the same size that says which of them count (6.2.5).
pub fn place_in_input(part: u8, context_size: usize) -> usize {
    (usize::from(part) + 1) * context_size
}

/// What the controller must know to open a device's key channel, besides where its list is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyChannel {
    /// The channel as the device names it, such as `0x81` ("endpoint address").
    pub channel: u8,
    /// The most bytes in one message.
    pub size: u16,
    /// How many further messages may follow at once, 0 to 2. Only fast devices have any.
    pub burst: u8,
    /// How often the device wants to be asked, as it says it itself ("bInterval").
    pub interval: u8,
    /// How fast it talks.
    pub speed: Speed,
}

impl KeyChannel {
    /// The channel's number at the controller: 3 for `0x81` ("device context index", 4.5.1). Each
    /// number of a device stands for two channels there, one out and one in.
    pub fn number(self) -> u8 {
        (self.channel & 0xf) * 2 + (self.channel >> 7)
    }

    /// The most bytes that can come each time the device is asked. The controller keeps so much of
    /// the wire's time free ("Max ESIT Payload", 4.14.2, 6.2.3.8); 0 would keep none.
    pub fn most_at_once(self) -> u16 {
        self.size.saturating_mul(u16::from(self.burst) + 1)
    }

    /// The time between two looks, as the controller wants it: the power of two that, times 125
    /// millionths of a second, gives it (6.2.3.6, table 6-12). Slower devices give theirs in
    /// thousandths of a second, faster ones as such a power already, counted from 1.
    pub fn time_between_looks(self) -> u8 {
        match self.speed {
            Speed::Low | Speed::Full => {
                let eighths = u32::from(self.interval.max(1)) * 8;
                (eighths.ilog2() as u8).clamp(3, 10)
            }
            Speed::High | Speed::Super => self.interval.clamp(1, 16) - 1,
        }
    }

    /// The description of this channel ("endpoint context", 6.2.3). `list` is where its list
    /// starts, and `room` how many bytes each entry there has room for.
    pub fn context(self, list: u64, room: u16) -> [u32; 5] {
        const REPORTS_FROM_DEVICE: u32 = 7;
        let most_at_once = u32::from(self.most_at_once());
        channel_context(ChannelNumbers {
            kind: REPORTS_FROM_DEVICE,
            size: self.size,
            burst: self.burst,
            interval: self.time_between_looks(),
            list,
            usual_length: room,
            most_at_once,
        })
    }
}

/// The description of a device's control channel (6.2.3). `size` is the most bytes in one message.
pub fn control_channel_context(size: u16, list: u64) -> [u32; 5] {
    const BOTH_WAYS: u32 = 4;
    /// What the standard asks for on every control channel (6.2.3).
    const USUAL_LENGTH: u16 = 8;
    channel_context(ChannelNumbers {
        kind: BOTH_WAYS,
        size,
        burst: 0,
        interval: 0,
        list,
        usual_length: USUAL_LENGTH,
        most_at_once: 0,
    })
}

/// The parts of a channel's description.
struct ChannelNumbers {
    /// What sort of channel it is ("EP type", table 6-9).
    kind: u32,
    /// The most bytes in one message.
    size: u16,
    /// Further messages at once.
    burst: u8,
    /// The time between two looks.
    interval: u8,
    /// Where its list starts.
    list: u64,
    /// The usual length of what one entry describes ("Average TRB Length").
    usual_length: u16,
    /// The most bytes at one look.
    most_at_once: u32,
}

/// Puts a channel's description together.
fn channel_context(numbers: ChannelNumbers) -> [u32; 5] {
    /// How often a message that goes wrong is tried ("CErr"): the most there is, 3.
    const TRIES: u32 = 3 << 1;
    let ChannelNumbers {
        kind,
        size,
        burst,
        interval,
        list,
        usual_length,
        most_at_once,
    } = numbers;
    let [low, high] = halves(list);
    [
        u32::from(interval) << 16 | most_at_once >> 16 << 24,
        TRIES | kind << 3 | u32::from(burst) << 8 | u32::from(size) << 16,
        // A new list always starts with turn 1.
        low | TURN,
        high,
        u32::from(usual_length) | (most_at_once & 0xffff) << 16,
    ]
}

/// To say that a device is a hub it is the device itself alone (4.6.6).
pub const PARTS_OF_HUB: u32 = 1 << DEVICE_ITSELF;

/// The hubs between the controller and a device, as the controller wants to know them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HubsBetween {
    /// The port on each of them, 4 bits for each, the hub nearest to the controller lowest ("route
    /// string"). 0 if there is none.
    pub route: u32,
    /// The hub that translates for the device, if one has to.
    pub translator: Option<Translator>,
}

/// A hub that translates. The wire to a hub of 480 Mb/s only ever carries that speed. So for a
/// slower device behind it the hub itself takes each message, and passes it on at the slower speed
/// ("transaction translator", TT; USB 2.0, 11.14). The controller must know which hub does that, and
/// where on it the slow part begins.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Translator {
    /// The number the controller gave the hub ("TT Hub Slot ID").
    pub device: u8,
    /// The port on that hub that the device hangs on, straight or behind slower hubs ("TT Port
    /// Number").
    pub port: u8,
}

/// The description of a new device ("slot context", 6.2.2): its speed, the way to it, and the number
/// of its last channel ("context entries").
///
/// The bit for a hub with one translator for each port ("Multi-TT") stays 0, also for a device behind
/// one: such a hub has one for all until it is told otherwise (USB 2.0, 11.23.1), and minos never
/// does that.
pub fn device_context(speed_number: u8, port: u8, hubs: HubsBetween, last_channel: u8) -> [u32; 4] {
    let translator = hubs.translator.map_or(0, |translator| {
        u32::from(translator.device) | u32::from(translator.port) << 8
    });
    [
        hubs.route | u32::from(speed_number) << 20 | u32::from(last_channel) << 27,
        u32::from(port) << 16,
        translator,
        0,
    ]
}

/// The description of a device that turned out to be a hub (6.2.2): what the controller itself holds,
/// and with it that it is one, how many ports it has, and how long it needs between two messages it
/// translates.
pub fn hub_context(current: [u32; 4], port_count: u8, think_time: u8) -> [u32; 4] {
    const IS_HUB: u32 = 1 << 26;
    const PORT_COUNT_PLACE: u32 = 24;
    const THINK_TIME_PLACE: u32 = 16;
    let [first, second, third, _] = current;
    [
        first | IS_HUB,
        second & !(0xff << PORT_COUNT_PLACE) | u32::from(port_count) << PORT_COUNT_PLACE,
        third & !(0b11 << THINK_TIME_PLACE) | u32::from(think_time & 0b11) << THINK_TIME_PLACE,
        0,
    ]
}

/// The same description with another last channel. `current` is what the controller itself holds.
/// Its last number belongs to the controller alone, and goes back empty.
pub fn device_context_with(current: [u32; 4], last_channel: u8) -> [u32; 4] {
    const LAST_CHANNEL: u32 = 0x1f << 27;
    let [first, second, third, _] = current;
    [
        first & !LAST_CHANNEL | u32::from(last_channel) << 27,
        second,
        third,
        0,
    ]
}
