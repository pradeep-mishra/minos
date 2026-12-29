//! Where the keys of all keyboards meet, the built-in (PS/2) one's and those of the USB ones, on
//! their way to the prompt. All go through one decoder, so Shift, Caps Lock and the rest work the
//! same on each, and Shift held on one counts for a key pressed on another.

use shared::key_decoding::{Key, KeyDecoder};
use shared::key_meeting::{KeyCodes, KeyMeeting};
use shared::usb::KeySource;

use crate::keyboard;
use crate::usb::Usb;

/// The one place all keys pass.
pub struct Keys {
    /// Puts the PS/2 keyboard's codes together to whole keys.
    meeting: KeyMeeting,
    /// Turns codes into keys.
    decoder: KeyDecoder,
}

impl Keys {
    /// Nothing is held down.
    pub fn new() -> Keys {
        Keys {
            meeting: KeyMeeting::new(),
            decoder: KeyDecoder::new(),
        }
    }

    /// The next key that means something, if one is there. [`Usb::look`] must have come right
    /// before the first call, since a held USB key only repeats once all reports have been read.
    pub fn next(&mut self, usb: &mut Usb) -> Option<Key> {
        while let Some((from, codes)) = self.next_codes(usb) {
            // Only the last of several codes can complete a key.
            let mut key = None;
            for &code in codes.as_slice() {
                key = self.decoder.decode(code);
            }
            usb.decisions().key_understood(from, codes, key);
            // A PS/2 keyboard may have switched it as well. The light is on the USB ones.
            usb.decisions()
                .show_caps_lock(self.decoder.is_caps_lock_on());
            if key.is_some() {
                return key;
            }
        }
        None
    }

    /// All codes of the next key that went down, came up or repeats, from whichever keyboard.
    fn next_codes(&mut self, usb: &mut Usb) -> Option<(KeySource, KeyCodes)> {
        while let Some(code) = keyboard::take_code() {
            if let Some(codes) = self.meeting.add_ps2_code(code) {
                return Some((KeySource::Ps2, codes));
            }
        }
        let now = usb.now();
        usb.decisions().next_key_codes(now)
    }
}
