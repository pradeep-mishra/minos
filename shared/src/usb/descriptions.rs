//! What a USB device says about itself ("descriptors"), and the requests that ask for it.
//!
//! A device describes itself in short pieces, one after the other. Each begins with its own length
//! and its kind. A keyboard may also be a mouse and have extra keys: then it has several parts
//! ("interfaces"), and each part has its own kind and its own channels.
//!
//! Nothing a device says is trusted. An answer whose pieces run past its end, or that has a piece
//! without a length and would so repeat without end, makes no sense and is refused. So is one that
//! is shorter than it says itself, with one exception: a keyboard whose part came whole is used. If
//! none came, the keyboard may stand in what is missing, so the device is tried again.
//!
//! The numbers in brackets are sections of the USB 2.0 standard.

use super::hubs::HUB;
use super::{LONGEST_ANSWER, Speed};

/// The kind numbers of a keyboard that offers the simple form of data ("boot protocol"): human
/// input, simple form offered, keyboard.
const KEYBOARD: [u8; 3] = [3, 1, 1];
/// The same for a mouse.
const MOUSE: [u8; 3] = [3, 1, 2];
/// The first kind number of everything a person moves or presses ("human interface device", HID).
const HUMAN_INPUT: u8 = 3;

/// The kinds of pieces minos reads ("descriptor types", table 9-5).
mod piece {
    /// The device as a whole.
    pub const DEVICE: u8 = 1;
    /// One way to use it ("configuration").
    pub const SETUP: u8 = 2;
    /// One of its parts ("interface").
    pub const PART: u8 = 4;
    /// One channel of a part ("endpoint").
    pub const CHANNEL: u8 = 5;
}

/// The bytes a device's description begins with, which hold the size of its messages.
pub(super) const FIRST_BYTES: u16 = 8;
/// The whole description of a device (table 9-8).
pub(super) const DEVICE_BYTES: u16 = 18;
/// The head of the description of its parts, which says how long all of it is (table 9-10).
pub(super) const SETUP_HEAD_BYTES: u16 = 9;

/// Asks for the first `length` bytes of the device's description (9.4.3).
pub(super) fn ask_for_device(length: u16) -> [u8; 8] {
    ask_for(piece::DEVICE, length)
}

/// Asks for the first `length` bytes about its parts (9.4.3).
pub(super) fn ask_for_parts(length: u16) -> [u8; 8] {
    ask_for(piece::SETUP, length)
}

/// Asks for the first piece of a kind ("GET_DESCRIPTOR").
fn ask_for(kind: u8, length: u16) -> [u8; 8] {
    let [low, high] = length.to_le_bytes();
    [0x80, 6, 0, kind, 0, 0, low, high]
}

/// The most bytes in one message on the control channel, before the device has said it. For all but
/// the 12 Mb/s devices the standard fixes the number (5.5.3). For those it is a guess, the smallest
/// there is.
pub(super) fn first_message_size(speed: Speed) -> u16 {
    match speed {
        Speed::Low | Speed::Full => 8,
        Speed::High => 64,
        Speed::Super => 512,
    }
}

/// The real size of a message, from the first bytes of the description. Nothing if they make no
/// sense.
pub(super) fn real_message_size(speed: Speed, first_bytes: &[u8]) -> Option<u16> {
    let &[length, piece::DEVICE, _, _, _, _, _, size] = first_bytes else {
        return None;
    };
    if u16::from(length) < DEVICE_BYTES {
        return None;
    }
    match (speed, size) {
        // USB 3 fixes it, and its devices say it in another way, as a power of two.
        (Speed::Super, _) => Some(first_message_size(speed)),
        (Speed::Low, 8) | (Speed::Full | Speed::High, 8 | 16 | 32 | 64) => Some(size.into()),
        _ => None,
    }
}

/// The maker's number and the maker's number for this device, from the whole description.
pub(super) fn maker_and_device(description: &[u8]) -> Option<(u16, u16)> {
    let description: &[u8; DEVICE_BYTES as usize] = description.try_into().ok()?;
    if u16::from(description[0]) < DEVICE_BYTES || description[1] != piece::DEVICE {
        return None;
    }
    let number = |place: usize| u16::from_le_bytes([description[place], description[place + 1]]);
    Some((number(8), number(10)))
}

/// How many bytes to ask for to get all about its parts, from the head of that description. A
/// longer one than minos has room for is read as far as there is room.
pub(super) fn length_of_parts(head: &[u8]) -> Option<u16> {
    let &[length, piece::SETUP, low, high, ..] = head else {
        return None;
    };
    let whole = u16::from_le_bytes([low, high]);
    let makes_sense = u16::from(length) >= SETUP_HEAD_BYTES && whole >= SETUP_HEAD_BYTES;
    makes_sense.then(|| whole.min(LONGEST_ANSWER as u16))
}

/// The kind numbers of a device's parts, in its own order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Kinds {
    /// The kinds, three numbers each ("class", "subclass", "protocol").
    list: [[u8; 3]; Kinds::MOST],
    /// How many there are.
    count: u8,
    /// Whether one of the parts is a keyboard minos can read, remembered or not.
    has_keyboard: bool,
    /// Whether one of them may be a keyboard that minos cannot read.
    may_have_keyboard: bool,
    /// Whether one of them is a hub.
    has_hub: bool,
}

impl Kinds {
    /// The most parts whose kinds are remembered. Real devices have fewer than ten.
    const MOST: usize = 16;
    /// No part is known.
    pub(super) const NONE: Kinds = Kinds {
        list: [[0; 3]; Kinds::MOST],
        count: 0,
        has_keyboard: false,
        may_have_keyboard: false,
        has_hub: false,
    };

    /// Those that are known.
    pub(super) fn as_slice(&self) -> &[[u8; 3]] {
        &self.list[..self.count.into()]
    }

    /// Whether one of the parts is a keyboard minos can read.
    pub(super) fn has_keyboard(&self) -> bool {
        self.has_keyboard
    }

    /// Whether one of the parts may be a keyboard that minos cannot read. Of human input only a
    /// mouse is sure to be none.
    pub(super) fn may_have_keyboard(&self) -> bool {
        self.may_have_keyboard
    }

    /// Whether one of the parts is a hub.
    pub(super) fn has_hub(&self) -> bool {
        self.has_hub
    }

    /// Adds one, to the list only if there is room.
    fn add(&mut self, kind: [u8; 3]) {
        self.has_keyboard |= kind == KEYBOARD;
        self.may_have_keyboard |= kind[0] == HUMAN_INPUT && kind != MOUSE;
        self.has_hub |= kind[0] == HUB;
        if let Some(room) = self.list.get_mut(usize::from(self.count)) {
            *room = kind;
            self.count += 1;
        }
    }
}

/// The part of a device that minos reads: a keyboard, or a hub with its news about its ports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct KeyPart {
    /// The part's number, which requests to it name.
    pub(super) part: u8,
    /// The channel its keys or its news come through ("interrupt IN endpoint"), such as `0x81`.
    pub(super) channel: u8,
    /// The most bytes in one message there.
    pub(super) size: u16,
    /// How many further messages may follow at once.
    pub(super) burst: u8,
    /// How often it wants to be asked, in its own words ("bInterval").
    pub(super) interval: u8,
}

/// What a device says about its parts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Parts {
    /// The kinds of all of them.
    pub(super) kinds: Kinds,
    /// The first that is a keyboard minos can read, with a channel for its keys. Of a device without
    /// any, the first that is a hub, with a channel for its news.
    pub(super) key_part: Option<KeyPart>,
    /// The number of the setup they belong to ("configuration value"). Choosing it switches the
    /// device on.
    pub(super) setup: u8,
}

impl Parts {
    /// Reads what came: the head, then the parts, each followed by what belongs to it (9.6.3).
    /// Nothing if it makes no sense.
    pub(super) fn read(description: &[u8]) -> Option<Parts> {
        let asked_for = usize::from(length_of_parts(description)?);
        let is_short = description.len() < asked_for;
        let mut parts = Parts {
            kinds: Kinds::NONE,
            key_part: None,
            setup: *description.get(5)?,
        };
        let mut hub_part = None;
        // The part whose channels come next, while it is a keyboard or a hub.
        let mut part_read = None;
        let mut part_number = 0;
        let mut rest = description;
        while let Some(&length) = rest.first() {
            let Some((piece, after)) = rest
                .split_at_checked(length.into())
                .filter(|(piece, _)| piece.len() >= 2)
            else {
                // Only one that is not all there may end in mid-piece: it came too short, or was too
                // long to be read whole.
                let was_cut = is_short || description.len() == LONGEST_ANSWER;
                if was_cut && length >= 2 {
                    break;
                }
                return None;
            };
            match piece[1] {
                piece::PART => {
                    let &[_, _, number, form, _, class, subclass, protocol, _, ..] = piece else {
                        return None;
                    };
                    // A part may have other forms ("alternate settings"), but starts in the first.
                    let kind = [class, subclass, protocol];
                    part_read = (form == 0 && (kind == KEYBOARD || class == HUB)).then_some(kind);
                    part_number = number;
                    if form == 0 {
                        parts.kinds.add(kind);
                    }
                }
                piece::CHANNEL => {
                    let &[_, _, channel, sort, low, high, interval, ..] = piece else {
                        return None;
                    };
                    let room = match part_read {
                        Some(KEYBOARD) => &mut parts.key_part,
                        Some(_) => &mut hub_part,
                        None => &mut None,
                    };
                    if room.is_none() {
                        let size = u16::from_le_bytes([low, high]);
                        *room = key_channel(part_number, channel, sort, size, interval);
                    }
                }
                _ => {}
            }
            rest = after;
        }
        if !parts.kinds.has_keyboard() {
            parts.key_part = hub_part;
        }
        // What is missing may be the keyboard.
        (!is_short || parts.key_part.is_some()).then_some(parts)
    }
}

/// Makes a [`KeyPart`] of a channel, if keys or a hub's news come through it: it leads to the PC, and
/// it is one the device is asked on again and again ("interrupt", 9.6.6).
fn key_channel(part: u8, channel: u8, sort: u8, size: u16, interval: u8) -> Option<KeyPart> {
    /// Set in a channel's name when it leads to the PC.
    const TO_PC: u8 = 0x80;
    /// The bits of its name that are its number. The control channel has number 0.
    const NUMBER: u8 = 0x0f;
    /// The sort of a channel, and the one that is asked again and again.
    const SORT: u8 = 0b11;
    const ASKED_AGAIN_AND_AGAIN: u8 = 0b11;
    /// The part of the size that is the size, and where the further messages stand.
    const SIZE: u16 = 0x7ff;
    const BURST_PLACE: u32 = 11;

    let burst = size >> BURST_PLACE & 0b11;
    let is_for_keys = channel & TO_PC != 0
        && channel & NUMBER != 0
        && sort & SORT == ASKED_AGAIN_AND_AGAIN
        && size & SIZE != 0
        && burst < 0b11;
    is_for_keys.then_some(KeyPart {
        part,
        channel,
        size: size & SIZE,
        burst: burst as u8,
        interval,
    })
}
