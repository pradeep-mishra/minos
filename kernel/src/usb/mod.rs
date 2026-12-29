//! The driver for USB controllers, for the sake of the keyboards on them.
//!
//! It works in two halves. What to do next, for every controller, port and device, is decided in
//! the shared library, in `shared::usb`; there it is tested on the Mac. This half knows the
//! hardware: it carries those orders out and brings back what the controllers answer.
//!
//! - `taking_over`: the firmware lets go, and the controller stops
//! - `registers`: the controller's registers
//! - `lists`: the lists in memory both sides work with
//! - `orders`: everything else that is asked of a controller or a device
//!
//! Nothing here interrupts the processor. The main loop calls [`Usb::look`] again and again, and so
//! everything about USB has one owner and needs no lock.

mod lists;
mod orders;
mod registers;
mod taking_over;

use shared::text_screen::TextScreen;
use shared::usb::{ControllerFacts, MOST_CONTROLLERS, Moment, PciPlace, Ps2News, UsbDecisions};

use self::orders::{Controller, Teller};
use crate::memory::Memory;
use crate::waiting::Waiting;
use crate::{IS_USB_TEST_COPY, failure_hook, keyboard, pci};

/// All that is known about USB. It is large, so it has a place of its own instead of one on the
/// stack. Only [`Usb::new`] takes it.
static mut DECISIONS: UsbDecisions = UsbDecisions::new();

/// All USB 3 controllers of this PC.
pub struct Usb {
    /// Decides what comes next.
    decisions: &'static mut UsbDecisions,
    /// The controllers, in the order of their numbers.
    controllers: [Option<Controller>; MOST_CONTROLLERS],
    /// Tells how much time has passed.
    waiting: Waiting,
    /// Whether it has been passed on that the PS/2 keyboard answered.
    has_ps2_answered: bool,
}

impl Usb {
    /// Nothing found yet.
    ///
    /// # Safety
    ///
    /// May only be called once.
    pub unsafe fn new(waiting: Waiting) -> Usb {
        let decisions = &raw mut DECISIONS;
        Usb {
            // SAFETY: the caller promises that this is the only reference there ever is.
            decisions: unsafe { &mut *decisions },
            controllers: [const { None }; MOST_CONTROLLERS],
            waiting,
            has_ps2_answered: false,
        }
    }

    /// Looks for USB controllers on the PCI bus. The USB 3 ones get the first numbers.
    pub fn find_controllers(&mut self) {
        /// The class and the subclass of USB controllers.
        const USB: (u8, u8) = (0x0c, 0x03);
        /// Their manners: the three older kinds ("UHCI", "OHCI", "EHCI"), and USB 3 ("xHCI").
        const OLDER: [u8; 3] = [0x00, 0x10, 0x20];
        const USB_3: u8 = 0x30;

        let mut found = [None; MOST_CONTROLLERS];
        let mut older = [None; MOST_CONTROLLERS];
        for device in pci::devices() {
            if (device.kind.class, device.kind.subclass) != USB {
                continue;
            }
            let list = match device.manner {
                USB_3 => &mut found,
                manner if OLDER.contains(&manner) => &mut older,
                _ => continue,
            };
            if let Some(room) = list.iter_mut().find(|room| room.is_none()) {
                *room = Some(ControllerFacts {
                    place: device.place,
                    maker: device.maker,
                    device: device.device,
                    is_usb_3: device.manner == USB_3,
                });
            }
        }
        let all = found.into_iter().chain(older).flatten();
        for (index, facts) in all.take(MOST_CONTROLLERS).enumerate() {
            self.decisions.add_controller(facts);
            if facts.is_usb_3 {
                self.controllers[index] = Some(Controller::new(index as u8 + 1, facts.place));
            }
        }
    }

    /// Where the USB 3 controllers are on the PCI bus.
    pub fn places_of_usb_3_controllers(&self) -> impl Iterator<Item = PciPlace> {
        self.controllers.iter().flatten().map(Controller::place)
    }

    /// What is known and decided about USB.
    pub fn decisions(&mut self) -> &mut UsbDecisions {
        self.decisions
    }

    /// Thousandths of a second since minos began with USB.
    pub fn now(&self) -> Moment {
        self.waiting.now()
    }

    /// One look at all controllers: takes what they have for minos, and gives them what is next.
    ///
    /// As long as `memory` is missing, no order that needs any can be carried out.
    pub fn look(&mut self, mut memory: Option<&mut Memory>, screen: &mut TextScreen) {
        /// The most orders for one controller in one look, so that waiting for something, which
        /// means asking again and again, does not keep the others from their turn.
        const MOST_ORDERS: usize = 8;

        self.listen_for_ps2();
        for controller in self.controllers.iter_mut().flatten() {
            let number = controller.number();
            let mut teller = Teller {
                controller: number,
                decisions: &mut *self.decisions,
                waiting: self.waiting,
            };
            controller.collect_news(&mut teller);
            for _ in 0..MOST_ORDERS {
                let now = self.waiting.now();
                let Some(order) = teller.decisions.next_order(number, now) else {
                    break;
                };
                show(teller.decisions, self.waiting, screen);
                controller.carry_out(order, memory.as_deref_mut(), &mut teller);
            }
        }
    }

    /// Puts what is known about USB on the screen, in the USB test copy only.
    pub fn show(&mut self, screen: &mut TextScreen) {
        show(self.decisions, self.waiting, screen);
    }

    /// Tells that the PS/2 keyboard has been asked to report its keys. Its answer is listened for
    /// from now on.
    pub fn ps2_was_asked(&mut self) {
        let now = self.waiting.now();
        self.decisions.tell_ps2(Ps2News::Asked, now);
    }

    /// Passes on that the PS/2 keyboard answered, once.
    fn listen_for_ps2(&mut self) {
        if !self.has_ps2_answered && keyboard::has_answered() {
            self.has_ps2_answered = true;
            let now = self.waiting.now();
            self.decisions.tell_ps2(Ps2News::Answered, now);
        }
    }

    /// Stops all controllers, before the PC restarts or goes off, so that none writes into memory
    /// that belongs to somebody else by then.
    pub fn stop_all(&mut self) {
        /// Thousandths of a second for all of them together.
        const PATIENCE: u64 = 100;

        let controllers = || self.controllers.iter().flatten();
        controllers().for_each(Controller::stop);
        self.waiting
            .until(PATIENCE, || controllers().all(Controller::has_stopped));
    }
}

/// In the USB test copy: puts what is known on the screen, and remembers the step under way for the
/// crash screen. Called before each step is tried, so that a PC that stops there still names it.
/// Does nothing in the other copies.
fn show(decisions: &mut UsbDecisions, waiting: Waiting, screen: &mut TextScreen) {
    if IS_USB_TEST_COPY {
        failure_hook::remember_usb_step(decisions.step_under_way());
        decisions.draw(screen, waiting.now());
    }
}
