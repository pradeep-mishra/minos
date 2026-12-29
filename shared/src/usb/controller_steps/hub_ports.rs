//! The ports of hubs, looked after beside the controller's own.
//!
//! The controller tells by itself when something happens at a port of its own. At a hub's port the
//! hub does: its report names the port, and minos then asks for the port's state and tells the hub
//! which news it has heard (USB 2.0, 11.12.3). All of that are questions to the hub, so they take
//! their turn with everything else that takes time. What a state means is decided for both kinds of
//! ports in one place, [`ControllerSteps::port_told`].
//!
//! The numbers in brackets are sections of the USB 2.0 standard, if nothing else is said.

use super::super::entries::{PortState, Translator};
use super::super::hubs::{self, HubFacts, HubPortState, HubState, Switch};
use super::super::{Answer, Moment, Order, Place, PortSet, Speed, Way};
use super::{Around, Cause, ControllerSteps, DeviceSteps, For, Port, Reason, Slot};

/// How many ports of hubs with something in them minos remembers. That is as many as there are
/// places for devices, twice, so that ports that were used before are not forgotten too soon.
pub(super) const MOST_HUB_PORTS: usize = 128;
/// How often in a row a question to a hub may go wrong before minos begins with the hub anew.
const MOST_FAILURES: u8 = 3;
/// While a hub's port is being reset, minos asks for its state again and again, this long after the
/// last time. The hub would say by itself when that is over, but it may take a quarter of a second
/// to do so (11.12.4).
const BETWEEN_LOOKS_AT_RESET: Moment = 10;

/// What is known about a hub's port in which something is or was plugged in.
#[derive(Clone, Copy, Debug)]
pub(super) struct HubPort {
    /// The way there. None if this entry is not used.
    pub(super) way: Option<Way>,
    /// What is known.
    pub(super) port: Port,
}

impl HubPort {
    /// Not used.
    pub(super) const EMPTY: HubPort = HubPort {
        way: None,
        port: Port::UNKNOWN,
    };
}

/// What minos knows about a hub in use.
#[derive(Clone, Copy, Debug)]
pub(super) struct Hub {
    /// How many ports it has.
    port_count: u8,
    /// Whether it talks at 480 Mb/s, and so translates for slower devices.
    translates: bool,
    /// The ports whose state must be asked for. Port 0 stands for the hub itself.
    ports_to_ask: PortSet,
    /// The ports that must be switched off, because the device in them failed.
    ports_to_switch_off: PortSet,
    /// The ports that have lost their power and must get it back.
    ports_to_power: PortSet,
    /// Whether too much flows in the hub as a whole. Until that is over, its ports get no power.
    is_overloaded: bool,
    /// Since when it is in use.
    pub(super) ready_since: Moment,
    /// They are not asked before this moment: the power of its ports is not good yet.
    not_before: Moment,
    /// When it was asked last, and for which port, so that each port and each hub has its turn.
    asked_last: (Moment, u8),
    /// Whether it refused something, so that its control channel must be made usable again.
    must_clear_refusal: bool,
    /// How often in a row a question to it went wrong.
    failures: u8,
}

impl Hub {
    /// A hub that was just made ready. All its ports are asked once, however quiet it is.
    pub(super) fn new(facts: HubFacts, speed: Option<Speed>, now: Moment) -> Hub {
        let mut ports_to_ask = PortSet::EMPTY;
        for port in 1..=facts.port_count {
            ports_to_ask.add(port);
        }
        Hub {
            port_count: facts.port_count,
            translates: speed == Some(Speed::High),
            ports_to_ask,
            ports_to_switch_off: PortSet::EMPTY,
            ports_to_power: PortSet::EMPTY,
            is_overloaded: false,
            ready_since: now,
            // One more, since a moment leaves out parts of a thousandth of a second.
            not_before: now + facts.power_time + 1,
            asked_last: (now, 0),
            must_clear_refusal: false,
            failures: 0,
        }
    }

    /// Whether there is anything to ask or to tell it.
    pub(super) fn is_busy(&self) -> bool {
        !self.ports_to_ask.is_empty()
            || !self.ports_to_switch_off.is_empty()
            || self.must_clear_refusal
            || self.next_port_to_power().is_some()
    }

    /// The next port to give its power back. Too much may flow in the hub as a whole, and that must
    /// be over first (11.12.5). So the hub itself is asked before: port 0.
    fn next_port_to_power(&self) -> Option<u8> {
        self.ports_to_power
            .first()
            .filter(|_| !self.is_overloaded && !self.ports_to_ask.contains(0))
    }

    /// The next port to ask for its state: the first after the one asked last, or else the first.
    /// The hub itself comes before its ports, unless it was the last.
    fn next_port(&self) -> Option<u8> {
        let (_, last) = self.asked_last;
        if last != 0 && self.ports_to_ask.contains(0) {
            return Some(0);
        }
        let mut ports = self.ports_to_ask.iter();
        ports
            .find(|port| *port > last)
            .or_else(|| self.ports_to_ask.first())
    }
}

/// A look at a hub's port that is not over: its state is known, and the hub is being told which news
/// have been heard. Only then does the state count, so that nothing new is taken for old.
#[derive(Clone, Copy, Debug)]
pub(super) struct Look {
    /// The hub.
    pub(super) hub: Place,
    /// Its port, or 0 for the hub itself.
    port: u8,
    /// The port's state.
    state: PortState,
    /// Whether there were any news.
    had_news: bool,
    /// The news the hub has not been told of yet.
    news_left: u16,
    /// Whether the port has lost its power and may have it back. Of the hub itself: whether too much
    /// flows.
    is_without_power: bool,
}

/// What a hub is asked or told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HubQuestion {
    /// The state of a port.
    State(u8),
    /// That one of the news of the look under way has been heard, by the place of its bit.
    ClearNews(u8),
    /// To give a port its power back.
    PowerAgain(u8),
    /// To switch a port off.
    SwitchOff(u8),
    /// To reset the port of the device being tried.
    ResetPort,
    /// Nothing: the controller is told to make its control channel usable again.
    ClearRefusal,
    /// To forget a message it was translating when that broke.
    ForgetMessage,
}

impl ControllerSteps {
    // What is known about ports, whosever they are.

    /// What is known about a port.
    pub(super) fn port(&self, way: Way) -> Port {
        if way.hub().is_none() {
            return self.ports[usize::from(way.first())];
        }
        self.hub_ports
            .iter()
            .find(|entry| entry.way == Some(way))
            .map_or(Port::UNKNOWN, |entry| entry.port)
    }

    /// A port, to change what is known about it. None if it is a hub's and nothing was ever plugged
    /// in there.
    pub(super) fn port_mut(&mut self, way: Way) -> Option<&mut Port> {
        if way.hub().is_none() {
            return Some(&mut self.ports[usize::from(way.first())]);
        }
        self.hub_ports
            .iter_mut()
            .find(|entry| entry.way == Some(way))
            .map(|entry| &mut entry.port)
    }

    /// All ports that something is known about, the controller's own first.
    pub(super) fn known_ports(&self) -> impl Iterator<Item = (Way, &Port)> {
        let own = (0..=self.port_count).zip(&self.ports).skip(1);
        let of_hubs = self.hub_ports.iter();
        own.map(|(port, known)| (Way::to_port(port), known))
            .chain(of_hubs.filter_map(|entry| Some((entry.way?, &entry.port))))
    }

    /// Makes room for a hub's port in which something is plugged in now. If all is full, the port
    /// that has been empty for the longest time is forgotten. With a device in each, there is no room
    /// for one more, and it is not used.
    fn remember_hub_port(&mut self, way: Way) {
        if self.port_mut(way).is_some() {
            return;
        }
        let entry = self
            .hub_ports
            .iter_mut()
            .filter(|entry| entry.way.is_none() || !entry.port.state.has_device())
            .min_by_key(|entry| entry.way.map(|_| entry.port.left_at));
        if let Some(entry) = entry {
            *entry = HubPort {
                way: Some(way),
                port: Port::UNKNOWN,
            };
        }
    }

    // What is known about hubs.

    /// The place of the hub at the end of a way, while it is in use.
    pub(super) fn hub_at(&self, way: Way) -> Option<Place> {
        let is_it = |slot: &Slot| slot.way == way && slot.hub.is_some();
        let index = self.slots.iter().position(is_it)?;
        Some(Place(index as u8))
    }

    /// What is known about the hub in a place, while it is in use.
    fn hub_mut(&mut self, place: Place) -> Option<&mut Hub> {
        self.slots[usize::from(place.0)].hub.as_mut()
    }

    /// The hub that translates for a slower device in a port: the nearest one on the way back that
    /// talks at 480 Mb/s itself. From there on everything is slow (11.14). None if there is none:
    /// then the controller's own port talks as slowly as the device.
    pub(super) fn translator_for(&self, way: Way) -> Option<Translator> {
        let mut port = way;
        while let Some(hub) = port.hub() {
            let slot = &self.slots[usize::from(self.hub_at(hub)?.0)];
            if slot.hub.is_some_and(|hub| hub.translates) {
                return Some(Translator {
                    device: slot.device,
                    port: port.last(),
                });
            }
            port = hub;
        }
        None
    }

    /// Whether anything still has to be asked of a hub or told to one.
    pub(super) fn has_busy_hub(&self) -> bool {
        self.look.is_some()
            || self
                .slots
                .iter()
                .any(|slot| slot.hub.is_some_and(|hub| hub.is_busy()))
    }

    /// A hub's report names the ports with news.
    pub(super) fn hub_reports(&mut self, place: Place, bytes: &[u8], now: Moment) {
        let Some(hub) = self.hub_mut(place) else {
            return;
        };
        let named = hubs::ports_in_report(bytes, hub.port_count);
        for port in named.iter() {
            hub.ports_to_ask.add(port);
        }
        if !named.is_empty() {
            self.last_port_news = now;
        }
    }

    /// Asks a hub for the state of one of its ports when its turn comes.
    pub(super) fn ask_hub_about(&mut self, way: Way) {
        if let Some(place) = way.hub().and_then(|hub| self.hub_at(hub))
            && let Some(hub) = self.hub_mut(place)
        {
            hub.ports_to_ask.add(way.last());
        }
    }

    /// The device in a port has failed. If the port is a hub's, it must be switched off, or the
    /// device would go on listening on a wire it shares with others: to the address it had, which
    /// another device may get next, or to address 0, on which every new one is spoken to.
    pub(super) fn switch_hub_port_off(&mut self, way: Way) {
        if let Some(place) = way.hub().and_then(|hub| self.hub_at(hub))
            && let Some(hub) = self.hub_mut(place)
        {
            hub.ports_to_switch_off.add(way.last());
        }
    }

    // The next order.

    /// What must be told to a hub before anything else goes on.
    pub(super) fn next_duty_of_hub(&mut self) -> Option<(Order, For)> {
        let places = || (0..).map(Place).zip(&self.slots);
        let refused = places().find(|(_, slot)| slot.hub.is_some_and(|hub| hub.must_clear_refusal));
        if let Some((place, _)) = refused {
            let order = Order::ClearRefusal { place };
            return Some((order, For::Hub(place, HubQuestion::ClearRefusal)));
        }

        // A device's message broke while a hub was translating it. The hub may still hold it, and
        // must be told to forget it. That needs the device's address, so it comes before its number
        // goes back.
        let broken = places().find_map(|(place, slot)| {
            let translator = slot.translator.filter(|_| slot.broken_messages > 0)?;
            Some((place, translator, slot.broken_messages == 2))
        });
        if let Some((device, translator, from_device)) = broken {
            self.slots[usize::from(device.0)].broken_messages -= 1;
            let hub = places_of(&self.slots)
                .find(|(_, slot)| slot.device == translator.device && slot.hub.is_some());
            if let Some((hub, _)) = hub {
                let order = Order::ForgetMessage {
                    hub,
                    device,
                    from_device,
                };
                return Some((order, For::Hub(hub, HubQuestion::ForgetMessage)));
            }
        }

        if let Some(look) = self.look {
            let news = look.news_left.trailing_zeros() as u8;
            let request = hubs::clear_news(look.port, news);
            return Some(tell_hub(look.hub, HubQuestion::ClearNews(news), request));
        }

        let mut hubs = places_of(&self.slots).filter_map(|(place, slot)| Some((place, slot.hub?)));
        hubs.find_map(|(place, hub)| {
            let (question, request) = if let Some(port) = hub.ports_to_switch_off.first() {
                (HubQuestion::SwitchOff(port), hubs::switch_port_off(port))
            } else {
                let port = hub.next_port_to_power()?;
                let request = hubs::switch_on(Switch::Power, port);
                (HubQuestion::PowerAgain(port), request)
            };
            Some(tell_hub(place, question, request))
        })
    }

    /// The next hub to ask about a port. The one that has not been asked for the longest time comes
    /// first.
    pub(super) fn next_look_at_hub(&mut self, now: Moment) -> Option<(Order, For)> {
        if let Some(steps) = &self.trying
            && steps.is_port_being_reset()
            && let Some(place) = steps.way.hub().and_then(|hub| self.hub_at(hub))
        {
            let port = steps.way.last();
            if let Some(hub) = self.hub_mut(place)
                && now >= hub.asked_last.0 + BETWEEN_LOOKS_AT_RESET
            {
                hub.ports_to_ask.add(port);
            }
        }
        let (place, hub, port) = (0..)
            .map(Place)
            .zip(&mut self.slots)
            .filter_map(|(place, slot)| {
                let hub = slot.hub.as_mut().filter(|hub| hub.not_before <= now)?;
                let port = hub.next_port()?;
                Some((place, hub, port))
            })
            .min_by_key(|(_, hub, _)| hub.asked_last.0)?;
        hub.asked_last = (now, port);
        let order = Order::Ask {
            place,
            request: hubs::ask_for_state(port),
        };
        Some((order, For::Hub(place, HubQuestion::State(port))))
    }

    /// Resets the port of the device being tried, if it is one of a hub.
    pub(super) fn reset_hub_port(&self, way: Way) -> Option<(Order, For)> {
        let place = self.hub_at(way.hub()?)?;
        let request = hubs::switch_on(Switch::Reset, way.last());
        Some(tell_hub(place, HubQuestion::ResetPort, request))
    }

    // The answers.

    /// How a question to a hub ended.
    pub(super) fn go_on_with_hub(
        &mut self,
        place: Place,
        question: HubQuestion,
        answer: Answer,
        around: &mut Around,
    ) {
        if question == HubQuestion::ResetPort {
            self.answer_try(answer, around);
        }
        let way = self.slots[usize::from(place.0)].way;
        let look = self.look.take_if(|look| look.hub == place);
        let Some(hub) = self.hub_mut(place) else {
            return; // It was pulled out meanwhile.
        };
        let problem = match (question, answer) {
            // A hub need not know such a message, and there is nothing else to do about it.
            (HubQuestion::ForgetMessage, Answer::Refused(_)) => {
                hub.must_clear_refusal = true;
                self.look = look;
                return;
            }
            (HubQuestion::ClearRefusal, Answer::Refused(code)) => {
                return self.hub_failed(place, Cause::of_code(code), around);
            }
            (_, Answer::Refused(code)) => {
                hub.must_clear_refusal = true;
                Some(Cause::of_code(code))
            }
            (_, Answer::NotPossible(why)) => {
                return self.hub_failed(place, Reason::of_kernel(why).into(), around);
            }
            (HubQuestion::State(0), Answer::Bytes(bytes)) => match HubState::read(bytes) {
                Some(told) => {
                    self.look = Some(Look {
                        hub: place,
                        port: 0,
                        state: PortState::default(),
                        had_news: told.news != 0,
                        news_left: told.news,
                        is_without_power: told.has_too_much_current,
                    });
                    None
                }
                None => Some(Reason::Senseless.into()),
            },
            (HubQuestion::State(port), Answer::Bytes(bytes)) => match HubPortState::read(bytes) {
                Some(told) => {
                    self.look = Some(Look {
                        hub: place,
                        port,
                        state: told.as_port_state(),
                        had_news: told.news != 0,
                        news_left: told.news,
                        is_without_power: told.wants_power(),
                    });
                    None
                }
                None => Some(Reason::Senseless.into()),
            },
            (HubQuestion::ClearNews(bit), _) => {
                self.look = look.map(|look| Look {
                    news_left: look.news_left & !(1 << bit),
                    ..look
                });
                None
            }
            (HubQuestion::PowerAgain(port), _) => {
                hub.ports_to_power.remove(port);
                self.look = look;
                None
            }
            (HubQuestion::SwitchOff(port), _) => {
                hub.ports_to_switch_off.remove(port);
                let port = way.behind(port);
                if let Some(known) = port.and_then(|port| self.port_mut(port)) {
                    known.state = known.state.switched_off();
                }
                self.look = look;
                None
            }
            (HubQuestion::ClearRefusal, _) => {
                hub.must_clear_refusal = false;
                self.look = look;
                None
            }
            (HubQuestion::State(_), _) => Some(Reason::Senseless.into()),
            (HubQuestion::ResetPort | HubQuestion::ForgetMessage, _) => {
                self.look = look;
                None
            }
        };
        if let Some(cause) = problem {
            // A look that was broken off is begun anew: what it asked about is still to be asked.
            if let Some(hub) = self.hub_mut(place) {
                hub.failures += 1;
                if hub.failures > MOST_FAILURES {
                    self.hub_failed(place, cause, around);
                } else if let Some(look) = look {
                    hub.ports_to_ask.add(look.port);
                }
            }
            return;
        }
        self.end_look(around);
    }

    /// Ends the look under way, if the hub has been told everything: now the port's state counts.
    fn end_look(&mut self, around: &mut Around) {
        let is_over = |look: &mut Look| look.news_left == 0;
        let Some(look) = self.look.take_if(is_over) else {
            return;
        };
        let has_news = look.had_news;
        let Some(hub) = self.hub_mut(look.hub) else {
            return;
        };
        hub.failures = 0;
        // Something may have changed after the state was read and before the hub was told that this is
        // known. Then the hub has forgotten it, so the port is looked at once more.
        if !has_news {
            hub.ports_to_ask.remove(look.port);
        } else if look.port == 0 {
            // Too much current in the hub as a whole takes the power from all its ports (11.12.5).
            for port in 1..=hub.port_count {
                hub.ports_to_ask.add(port);
            }
        }
        if look.port == 0 {
            hub.is_overloaded = look.is_without_power;
        } else if look.is_without_power {
            hub.ports_to_power.add(look.port);
            hub.ports_to_ask.add(0);
        } else {
            hub.ports_to_power.remove(look.port);
        }
        let way = self.slots[usize::from(look.hub.0)].way;
        if let Some(port) = way.behind(look.port).filter(|_| look.port != 0) {
            if has_news {
                self.last_port_news = around.now;
            }
            if look.state.has_device() {
                self.remember_hub_port(port);
            }
            self.port_told(port, look.state, around);
        }
    }

    /// A hub is silent, or refuses again and again. Whatever is behind it is as good as pulled out,
    /// and the hub itself is tried anew, as often as any device.
    pub(super) fn hub_failed(&mut self, place: Place, cause: Cause, around: &mut Around) {
        let way = self.slots[usize::from(place.0)].way;
        self.everything_behind_left(way, around);
        self.hub_gives_up(place, cause, around);
    }

    /// Everything behind a hub is gone.
    pub(super) fn everything_behind_left(&mut self, hub: Way, around: &mut Around) {
        for index in 0..self.slots.len() {
            let slot = &self.slots[index];
            if slot.device != 0 && slot.way.is_behind(hub) {
                self.end_slot(Place(index as u8), around);
            }
        }
        for entry in &mut self.hub_ports {
            if entry.way.is_some_and(|way| way.is_behind(hub)) {
                *entry = HubPort::EMPTY;
            }
        }
        around
            .findings
            .everything_behind_left(self.port_number(hub));
        let is_behind = |steps: &DeviceSteps| steps.way.is_behind(hub);
        if self.trying.as_ref().is_some_and(is_behind) {
            self.is_tried_one_gone = true;
        }
    }
}

/// All places, each with what is known about it.
fn places_of(slots: &[Slot]) -> impl Iterator<Item = (Place, &Slot)> {
    (0..).map(Place).zip(slots)
}

/// An order that tells a hub something, and whom it is for.
fn tell_hub(place: Place, question: HubQuestion, request: [u8; 8]) -> (Order, For) {
    let order = Order::Tell {
        place,
        request,
        byte: None,
    };
    (order, For::Hub(place, question))
}
