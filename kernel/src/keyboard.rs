//! The driver for the built-in (PS/2) keyboard. The timer moves the keyboard's codes into a queue;
//! the main loop takes them out one by one.
//!
//! The keyboard hangs on a small controller, which is spoken to through two ports. It holds what
//! the keyboard has sent until someone reads it. Look for it as the "8042" or "i8042", after the
//! chip that once did this. Looking again and again, as minos does, is called "polling".

use core::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering};

use x86_64::instructions::interrupts;
use x86_64::instructions::port::Port;

/// The port for what is sent to and comes from the keyboard.
const DATA_PORT: u16 = 0x60;
/// The port that tells the controller's state ("status register") when read, and gives it orders
/// ("commands") when written.
const CONTROL_PORT: u16 = 0x64;

/// State: there is something to read.
const SOMETHING_TO_READ: u8 = 1 << 0;
/// State: the controller has not taken the last thing written yet.
const STILL_BUSY: u8 = 1 << 1;
/// State: what there is to read comes from the mouse.
const FROM_MOUSE: u8 = 1 << 5;
/// What a port gives when there is nothing behind it.
const NOTHING_THERE: u8 = 0xff;

/// How often to look at the controller before giving up on it. A real one answers within a few.
const PATIENCE: usize = 10_000;

/// Reads the controller's state.
fn state() -> u8 {
    // SAFETY: reading the state changes nothing.
    unsafe { Port::new(CONTROL_PORT).read() }
}

/// Takes what the controller holds.
fn read_data() -> u8 {
    // SAFETY: this only takes a byte that is waiting for us.
    unsafe { Port::new(DATA_PORT).read() }
}

/// Writes to one of the two ports as soon as the controller is ready. Tells whether it was.
fn write(port: u16, value: u8) -> bool {
    let ready = (0..PATIENCE).any(|_| state() & STILL_BUSY == 0);
    if ready {
        // SAFETY: both ports belong to the keyboard controller, and it is ready.
        unsafe { Port::new(port).write(value) };
    }
    ready
}

/// Prepares the keyboard. A PC without one is noticed after a short count, never waited for.
///
/// Must be called before the timer starts, since both read from the controller. Whether there is a
/// keyboard at all shows later, in [`has_answered`]: nobody waits for that here.
pub fn prepare() {
    /// Order: tell your settings ("configuration byte").
    const READ_SETTINGS: u8 = 0x20;
    /// Order: take new settings.
    const WRITE_SETTINGS: u8 = 0x60;
    /// Order: listen to the keyboard.
    const LISTEN: u8 = 0xae;
    /// Settings: interrupt for the keyboard, and for the mouse. minos looks by itself instead.
    const INTERRUPTS: u8 = 1 << 0 | 1 << 1;
    /// Settings: do not listen to the keyboard.
    const KEYBOARD_OFF: u8 = 1 << 4;
    /// Settings: do not listen to the mouse.
    const MOUSE_OFF: u8 = 1 << 5;
    /// Settings: turn every keyboard's codes into the classic PC numbering ("translation").
    const CLASSIC_CODES: u8 = 1 << 6;
    /// To the keyboard itself: tell me about every key ("enable scanning").
    const REPORT_KEYS: u8 = 0xf4;

    if state() == NOTHING_THERE {
        return;
    }
    drop_waiting_codes();
    if !write(CONTROL_PORT, READ_SETTINGS)
        || !(0..PATIENCE).any(|_| state() & SOMETHING_TO_READ != 0)
    {
        return;
    }
    let settings = read_data() & !(INTERRUPTS | KEYBOARD_OFF) | MOUSE_OFF | CLASSIC_CODES;
    // If one of these fails, the keyboard may still work as the firmware left it.
    let _ = write(CONTROL_PORT, WRITE_SETTINGS)
        && write(DATA_PORT, settings)
        && write(CONTROL_PORT, LISTEN)
        && write(DATA_PORT, REPORT_KEYS);
}

/// Throws away what was typed before minos was ready.
fn drop_waiting_codes() {
    for _ in 0..PATIENCE {
        if state() & SOMETHING_TO_READ == 0 {
            return;
        }
        read_data();
    }
}

/// Codes there is room for. A person types far fewer before the main loop comes back to them.
const QUEUE_LENGTH: usize = 256;

/// Codes that wait for the main loop. The timer only adds at one end and the main loop only takes
/// from the other, so neither ever has to wait for the other.
struct Queue {
    /// The codes, in a ring ("ring buffer"): after the last place comes the first again.
    codes: [AtomicU8; QUEUE_LENGTH],
    /// How many codes were ever added. Only the timer changes it.
    added: AtomicUsize,
    /// How many codes were ever taken. Only the main loop changes it.
    taken: AtomicUsize,
}

/// The one queue, between the timer and the main loop.
static QUEUE: Queue = Queue {
    codes: [const { AtomicU8::new(0) }; QUEUE_LENGTH],
    added: AtomicUsize::new(0),
    taken: AtomicUsize::new(0),
};

impl Queue {
    /// Adds a code at the end. When the queue is full, the code is lost.
    fn add(&self, code: u8) {
        let added = self.added.load(Ordering::Relaxed);
        if added - self.taken.load(Ordering::Acquire) < QUEUE_LENGTH {
            self.codes[added % QUEUE_LENGTH].store(code, Ordering::Relaxed);
            // Only now may the main loop see the code.
            self.added.store(added + 1, Ordering::Release);
        }
    }

    /// Whether no code is waiting.
    fn is_empty(&self) -> bool {
        self.taken.load(Ordering::Relaxed) == self.added.load(Ordering::Acquire)
    }

    /// Takes the oldest code, if there is one.
    fn take(&self) -> Option<u8> {
        let taken = self.taken.load(Ordering::Relaxed);
        if taken == self.added.load(Ordering::Acquire) {
            return None;
        }
        let code = self.codes[taken % QUEUE_LENGTH].load(Ordering::Relaxed);
        self.taken.store(taken + 1, Ordering::Release);
        Some(code)
    }
}

/// Whether the keyboard itself has said that it understood the order to report its keys.
static HAS_ANSWERED: AtomicBool = AtomicBool::new(false);

/// Whether there is a keyboard. The controller alone, which many PCs have without one, says nothing
/// to the order [`prepare`] gives; only a keyboard answers it.
pub fn has_answered() -> bool {
    HAS_ANSWERED.load(Ordering::Relaxed)
}

/// Moves everything the keyboard has sent into the queue. Only the timer calls this.
pub fn collect_codes() {
    /// The keyboard's own "understood" to an order ("ACK"), which is no key.
    const UNDERSTOOD: u8 = 0xfa;
    /// More than the controller ever holds, so that a broken one cannot keep us here.
    const MOST_AT_ONCE: usize = 32;

    for _ in 0..MOST_AT_ONCE {
        let state = state();
        if state == NOTHING_THERE || state & SOMETHING_TO_READ == 0 {
            return;
        }
        let code = read_data();
        if state & FROM_MOUSE != 0 {
            continue;
        }
        if code == UNDERSTOOD {
            HAS_ANSWERED.store(true, Ordering::Relaxed);
        } else {
            QUEUE.add(code);
        }
    }
}

/// Gives the next code from the keyboard, oldest first, if there is one.
///
/// The codes are the classic PC numbering ("scan code set 1").
pub fn take_code() -> Option<u8> {
    QUEUE.take()
}

/// Lets the processor sleep until the timer wakes it, unless a code is waiting already.
pub fn sleep_until_next_look() {
    // With interrupts off, no code can arrive between looking and falling asleep, where it would
    // lie unnoticed until the next tick.
    interrupts::disable();
    if QUEUE.is_empty() {
        interrupts::enable_and_hlt();
    } else {
        interrupts::enable();
    }
}
