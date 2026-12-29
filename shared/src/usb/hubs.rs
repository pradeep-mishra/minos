//! USB hubs: what one says about itself and its ports, and what it is told.
//!
//! A hub is a device with ports of its own. The controller cannot look at those, so minos asks the
//! hub, by requests to its control channel, the same way it asks a keyboard what it is. When
//! something changes at one of them, the hub says so through a channel that works like a
//! keyboard's: a report with a bit for each port.
//!
//! The numbers in brackets are sections of the USB 2.0 standard. Chapter 11 is about hubs. A USB 3
//! hub holds a USB 2 hub too, and keyboards hang on that one, so minos knows only this kind.

use super::entries::PortState;
use super::{Moment, PortSet};

/// The kind number of a hub, of its device and of its only part (11.23.1).
pub(super) const HUB: u8 = 9;

/// The kind of piece a hub describes its ports in (table 11-13).
const HUB_PIECE: u8 = 0x29;
/// The part of that piece whose places are fixed. After it come two lists with a bit for each port,
/// which minos has no use for.
const FIXED_BYTES: usize = 7;
/// The whole piece of a hub with 255 ports: two lists of 32 bytes behind the fixed part.
const LONGEST_PIECE: u8 = 71;

/// What a hub says about itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct HubFacts {
    /// How many ports it has. They are numbered from 1.
    pub(super) port_count: u8,
    /// How long it needs between two messages it translates for slower devices, in its own words
    /// ("TT think time"), 0 to 3.
    pub(super) think_time: u8,
    /// How long after its ports are switched on their power is good.
    pub(super) power_time: Moment,
}

impl HubFacts {
    /// Reads the piece (table 11-13). Nothing if it makes no sense. Of one that was cut short, the
    /// fixed part is enough.
    pub(super) fn read(piece: &[u8]) -> Option<HubFacts> {
        let &[length, HUB_PIECE, port_count, traits, _, power_time, _] =
            piece.first_chunk::<FIXED_BYTES>()?
        else {
            return None;
        };
        (usize::from(length) >= FIXED_BYTES).then_some(HubFacts {
            port_count,
            think_time: traits >> 5 & 0b11,
            // Counted in steps of 2 ms.
            power_time: Moment::from(power_time) * 2,
        })
    }
}

/// Asks for the piece in which a hub describes its ports ("GET_DESCRIPTOR", 11.24.2.5).
pub(super) fn ask_for_hub() -> [u8; 8] {
    [0xa0, 6, 0, HUB_PIECE, 0, 0, LONGEST_PIECE, 0]
}

/// Asks for the state of a port, or with port 0 for that of the hub itself ("GET_STATUS",
/// 11.24.2.6 and 11.24.2.7).
pub(super) fn ask_for_state(port: u8) -> [u8; 8] {
    let to_whom = if port == 0 { 0xa0 } else { 0xa3 };
    [to_whom, 0, 0, 0, port, 0, 4, 0]
}

/// What can be switched on at a port ("feature selector", table 11-17).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Switch {
    /// Its power.
    Power = 8,
    /// A reset, which ends by itself.
    Reset = 4,
}

/// Switches something on at a port ("SET_FEATURE", 11.24.2.13).
pub(super) fn switch_on(what: Switch, port: u8) -> [u8; 8] {
    [0x23, 3, what as u8, 0, port, 0, 0, 0]
}

/// Switches a port off: what is in it hears nothing more until the next reset ("CLEAR_FEATURE" of
/// "PORT_ENABLE", 11.24.2.2).
pub(super) fn switch_port_off(port: u8) -> [u8; 8] {
    [0x23, 1, 1, 0, port, 0, 0, 0]
}

/// Tells a hub to forget a message on the control channel of a device behind it ("CLEAR_TT_BUFFER",
/// 11.24.2.3). `device` is the controller's own description of that device, whose last number begins
/// with the address it has on the wire ("USB device address"; 6.2.2 of the controller's standard).
pub fn request_to_forget(device: [u32; 4], from_device: bool) -> [u8; 8] {
    const ADDRESS_PLACE: u32 = 4;
    const FROM_DEVICE: u16 = 1 << 15;
    // The hub's only translator. One that has more uses the first for all, unless told otherwise.
    const TRANSLATOR: u8 = 1;

    let [.., last] = device;
    let direction = if from_device { FROM_DEVICE } else { 0 };
    let [low, high] = ((last as u16 & 0x7f) << ADDRESS_PLACE | direction).to_le_bytes();
    [0x23, 8, low, high, TRANSLATOR, 0, 0, 0]
}

/// Tells the hub that one of its news has been heard ("CLEAR_FEATURE", 11.24.2.1 and 11.24.2.2).
/// `place` is that of its bit in [`HubPortState::news`]. Port 0 stands for the hub itself.
pub(super) fn clear_news(port: u8, place: u8) -> [u8; 8] {
    /// The first number that stands for a change at a port ("C_PORT_CONNECTION").
    const FIRST_AT_PORT: u8 = 16;
    if port == 0 {
        [0x20, 1, place, 0, 0, 0, 0, 0]
    } else {
        [0x23, 1, FIRST_AT_PORT + place, 0, port, 0, 0, 0]
    }
}

/// The state of a hub's port ("wPortStatus" and "wPortChange", tables 11-21 and 11-22).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct HubPortState {
    /// How it is.
    state: u16,
    /// What has changed since that was last cleared, one bit for each.
    pub(super) news: u16,
}

impl HubPortState {
    /// A device is plugged in.
    const HAS_DEVICE: u16 = 1 << 0;
    /// More flows than may flow.
    const TOO_MUCH_CURRENT: u16 = 1 << 3;
    /// The port has power.
    const HAS_POWER: u16 = 1 << 8;
    /// The device in it talks at 1.5 Mb/s.
    const IS_LOW: u16 = 1 << 9;
    /// It talks at 480 Mb/s. With neither bit it is 12 Mb/s.
    const IS_HIGH: u16 = 1 << 10;
    /// The changes there are: of the device, the port being on, its sleep, its current, its reset.
    const ALL_NEWS: u16 = 0b1_1111;

    /// Reads the four bytes a hub answers with. Nothing if there are not four.
    pub(super) fn read(bytes: &[u8]) -> Option<HubPortState> {
        let &[state_low, state_high, news_low, news_high] = bytes else {
            return None;
        };
        Some(HubPortState {
            state: u16::from_le_bytes([state_low, state_high]),
            // Bits without a meaning cannot be cleared, so they must not count.
            news: u16::from_le_bytes([news_low, news_high]) & Self::ALL_NEWS,
        })
    }

    /// Whether the port has lost its power and may have it again. A hub takes it away when too much
    /// flows, and only minos can give it back (11.12.5).
    pub(super) fn wants_power(self) -> bool {
        self.state & (Self::HAS_POWER | Self::TOO_MUCH_CURRENT) == 0
    }

    /// The same state as the register of a controller's own port would hold it. So whatever is
    /// decided about a port need not know which of the two it is, and the test copy shows both in
    /// the same form.
    pub(super) fn as_port_state(self) -> PortState {
        /// For each bit of a hub's port its place there, and its place in a controller's register
        /// (5.4.8 of the controller's standard). The lower four say how the port is.
        const STATE_PLACES: [(u32, u32); 5] = [(0, 0), (1, 1), (3, 3), (4, 4), (8, 9)];
        /// The same for what has changed: the device, the port being on, the current, the reset.
        const NEWS_PLACES: [(u32, u32); 4] = [(0, 17), (1, 18), (3, 20), (4, 21)];
        /// Where the register holds the speed.
        const SPEED_PLACE: u32 = 10;

        let moved = |bits: u16, places: &[(u32, u32)]| {
            places
                .iter()
                .fold(0, |all, (from, to)| all | u32::from(bits >> from & 1) << to)
        };
        let speed = match self.state {
            state if state & Self::HAS_DEVICE == 0 => 0,
            state if state & Self::IS_LOW != 0 => 2,
            state if state & Self::IS_HIGH != 0 => 3,
            _ => 1,
        };
        PortState(
            moved(self.state, &STATE_PLACES)
                | moved(self.news, &NEWS_PLACES)
                | speed << SPEED_PLACE,
        )
    }
}

/// The state of a hub itself ("wHubStatus" and "wHubChange", tables 11-19 and 11-20).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct HubState {
    /// Whether more flows than may flow in all its ports together. Then none of them has power.
    pub(super) has_too_much_current: bool,
    /// What has changed since that was last cleared, one bit for each.
    pub(super) news: u16,
}

impl HubState {
    /// More flows than may flow. The bit has the same place in the state and in the news.
    const TOO_MUCH_CURRENT: u16 = 1 << 1;
    /// The changes there are: of its own power, and of the current.
    const ALL_NEWS: u16 = 0b11;

    /// Reads the four bytes a hub answers with. Nothing if there are not four.
    pub(super) fn read(bytes: &[u8]) -> Option<HubState> {
        let &[state_low, state_high, news_low, news_high] = bytes else {
            return None;
        };
        Some(HubState {
            has_too_much_current: u16::from_le_bytes([state_low, state_high])
                & Self::TOO_MUCH_CURRENT
                != 0,
            // Bits without a meaning cannot be cleared, so they must not count.
            news: u16::from_le_bytes([news_low, news_high]) & Self::ALL_NEWS,
        })
    }
}

/// The ports a hub's report names (11.12.4). Bit 0 stands for the hub itself, here port 0.
pub(super) fn ports_in_report(bytes: &[u8], port_count: u8) -> PortSet {
    let mut ports = PortSet::EMPTY;
    for port in 0..=port_count {
        let byte = bytes.get(usize::from(port / 8)).copied().unwrap_or(0);
        if byte & 1 << (port % 8) != 0 {
            ports.add(port);
        }
    }
    ports
}
