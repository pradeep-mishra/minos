//! The hub side of a played device: ports of its own, and the requests of USB 2.0, chapter 11, by
//! which they are looked after. It is as strict as the rest: what a real hub would not stand stops
//! the test.

use shared::usb::{Moment, Speed};

use super::Device;

/// What a hub's port says about itself (table 11-21).
const HAS_DEVICE: u16 = 1 << 0;
const IS_ON: u16 = 1 << 1;
const TOO_MUCH_CURRENT: u16 = 1 << 3;
const IS_BEING_RESET: u16 = 1 << 4;
const HAS_POWER: u16 = 1 << 8;
const IS_LOW: u16 = 1 << 9;
const IS_HIGH: u16 = 1 << 10;
/// What has changed (table 11-22).
const DEVICE_NEWS: u16 = 1 << 0;
const ON_NEWS: u16 = 1 << 1;
const CURRENT_NEWS: u16 = 1 << 3;
const RESET_NEWS: u16 = 1 << 4;
/// Too much flows in the hub as a whole: in its state, and in its news (tables 11-19 and 11-20).
const HUB_CURRENT: u16 = 1 << 1;

/// The part of a device that makes it a hub.
#[derive(Clone, Debug)]
pub struct Hub {
    /// How it describes its ports (table 11-13).
    pub description: Vec<u8>,
    /// Its ports, port 1 first.
    pub ports: Vec<HubPort>,
    /// How often it looks whether there is something to report. At most 255 ms (table 11-12).
    pub reports_every: Moment,
    /// How long the reset of a port takes, 10 to 20 ms by the standard. None: it never ends.
    pub reset_takes: Option<Moment>,
    /// How long after its ports have lost their power it says that too much flows. Then the report
    /// that names the ports comes before the one about the hub itself.
    pub reports_itself_after: Moment,
    /// Since when it could.
    own_news_since: Option<Moment>,
    /// How often the controller asks it, as minos has told it.
    pub(super) asked_every: Moment,
    /// When it may report next.
    next_report: Moment,
    /// Its own state, and what has changed ("wHubStatus" and "wHubChange").
    state: u16,
    news: u16,
}

/// One of them.
#[derive(Clone, Debug, Default)]
pub struct HubPort {
    /// What is plugged in.
    pub device: Option<Device>,
    /// Its state, and what has changed.
    state: u16,
    news: u16,
    /// When what is plugged in shows.
    shows_up: Option<Moment>,
    /// When the reset under way ends.
    reset_ends: Option<Moment>,
}

impl Hub {
    /// One that behaves well, with these devices in its ports.
    pub fn new(devices: Vec<Option<Device>>) -> Hub {
        let count = devices.len();
        // Power for each port by itself, 8 bit times to think, 100 ms until power is good; then a bit
        // for each port, twice.
        let list = vec![0; count / 8 + 1];
        let mut description = vec![
            7 + 2 * list.len() as u8,
            0x29,
            count as u8,
            0x09,
            0,
            50,
            100,
        ];
        description.extend(&list);
        description.extend(list.iter().map(|_| 0xff));
        let ports = devices.into_iter().map(|device| HubPort {
            device,
            ..HubPort::default()
        });
        Hub {
            description,
            ports: ports.collect(),
            reports_every: 32,
            reset_takes: Some(15),
            reports_itself_after: 0,
            own_news_since: None,
            asked_every: 0,
            next_report: 0,
            state: 0,
            news: 0,
        }
    }

    /// The same hub, after it lost its power or was reset: no port has power.
    pub(super) fn unplugged(&self) -> Hub {
        let ports = self.ports.iter().map(|port| HubPort {
            device: port.device.as_ref().map(Device::unplugged),
            ..HubPort::default()
        });
        Hub {
            ports: ports.collect(),
            own_news_since: None,
            asked_every: 0,
            next_report: 0,
            state: 0,
            news: 0,
            ..self.clone()
        }
    }

    /// One of its ports. A request that names another one is refused.
    fn port(&mut self, port: u8) -> Result<&mut HubPort, u8> {
        let index = usize::from(port).checked_sub(1).ok_or(6)?;
        self.ports.get_mut(index).ok_or(6)
    }

    /// Its answer to a question, or a refusal.
    pub(super) fn answer(&mut self, request: [u8; 8]) -> Result<Vec<u8>, u8> {
        let length = usize::from(u16::from_le_bytes([request[6], request[7]]));
        match request {
            [0xa0, 6, 0, 0x29, 0, 0, ..] => {
                let length = length.min(self.description.len());
                Ok(self.description[..length].to_vec())
            }
            [0xa0, 0, 0, 0, 0, 0, 4, 0] => {
                Ok([self.state.to_le_bytes(), self.news.to_le_bytes()].concat())
            }
            [0xa3, 0, 0, 0, port, 0, 4, 0] => {
                let port = self.port(port)?;
                Ok([port.state.to_le_bytes(), port.news.to_le_bytes()].concat())
            }
            _ => Err(6),
        }
    }

    /// Does what it is told, or refuses.
    pub(super) fn obey(&mut self, request: [u8; 8], now: Moment) -> Result<(), u8> {
        let reset_takes = self.reset_takes;
        match request {
            // Its translator forgets a message. The controller has looked at this one already.
            [0x23, 8, _, _, 1, 0, 0, 0] => {}
            // Of its own two news, the second is about the current (table 11-17).
            [0x20, 1, 1, 0, 0, 0, 0, 0] => {
                assert_ne!(self.news & HUB_CURRENT, 0, "clears what has not changed");
                self.news &= !HUB_CURRENT;
            }
            [0x23, 3, 8, 0, port, 0, 0, 0] => {
                assert_eq!(
                    self.state & HUB_CURRENT,
                    0,
                    "power for port {port} while the hub draws too much (11.12.5)"
                );
                let port = self.port(port)?;
                if port.state & HAS_POWER == 0 {
                    port.state |= HAS_POWER;
                    port.shows_up = port.device.as_ref().map(|_| now + 90);
                }
            }
            [0x23, 3, 4, 0, port, 0, 0, 0] => {
                let port = self.port(port)?;
                // Without a device the hub does nothing (11.24.2.13).
                if port.state & HAS_DEVICE != 0 {
                    port.state = port.state & !IS_ON | IS_BEING_RESET;
                    port.reset_ends = reset_takes.map(|time| now + time);
                    port.device = port.device.as_ref().map(Device::unplugged);
                }
            }
            [0x23, 1, 1, 0, port, 0, 0, 0] => {
                let port = self.port(port)?;
                // That ends a reset under way, too (11.5.1.4).
                port.state &= !(IS_ON | IS_BEING_RESET);
                port.reset_ends = None;
                port.device = port.device.as_ref().map(Device::unplugged);
            }
            [0x23, 1, news @ 16..=20, 0, port, 0, 0, 0] => {
                let bit = 1 << (news - 16);
                let port = self.port(port)?;
                assert_ne!(
                    port.news & bit,
                    0,
                    "{request:?} clears what has not changed"
                );
                port.news &= !bit;
            }
            _ => return Err(6),
        }
        Ok(())
    }

    /// Lets the time do its work. Gives the report, if the hub has something to say and somebody
    /// listens: a bit for each port with news (11.12.4).
    pub(super) fn pass_time(&mut self, now: Moment, has_listener: bool) -> Option<Vec<u8>> {
        let mut report = vec![0; self.ports.len() / 8 + 1];
        if self.news == 0 {
            self.own_news_since = None;
        } else if now >= *self.own_news_since.get_or_insert(now) + self.reports_itself_after {
            report[0] = 1; // Bit 0 stands for the hub itself.
        }
        for (port, one) in (1..).zip(&mut self.ports) {
            if one.shows_up.is_some_and(|time| now >= time)
                && let Some(device) = &one.device
            {
                one.shows_up = None;
                one.news |= DEVICE_NEWS;
                one.state |= HAS_DEVICE
                    | match device.speed {
                        Speed::Low => IS_LOW,
                        Speed::High => IS_HIGH,
                        _ => 0,
                    };
            }
            if one.reset_ends.is_some_and(|time| now >= time) {
                one.reset_ends = None;
                one.news |= RESET_NEWS;
                one.state = one.state & !IS_BEING_RESET | IS_ON;
                if let Some(device) = &mut one.device {
                    device.on_since = Some(now);
                }
            }
            if one.news != 0 {
                report[port / 8] |= 1 << (port % 8);
            }
        }
        let has_news = report.iter().any(|byte| *byte != 0);
        (has_news && has_listener && now >= self.next_report).then(|| {
            self.next_report = now + self.reports_every.max(self.asked_every);
            report
        })
    }

    /// Something is plugged in.
    pub(super) fn plug_in(&mut self, port: u8, device: &Device, now: Moment) {
        let port = self.port(port).expect("the hub has this port");
        port.device = Some(device.unplugged());
        port.shows_up = (port.state & HAS_POWER != 0).then_some(now);
    }

    /// Something is pulled out.
    pub(super) fn pull_out(&mut self, port: u8) -> Device {
        let port = self.port(port).expect("the hub has this port");
        if port.state & HAS_DEVICE != 0 {
            port.news |= DEVICE_NEWS;
        }
        port.state &= HAS_POWER;
        port.shows_up = None;
        port.reset_ends = None;
        port.device.take().expect("a device is plugged in")
    }

    /// The hub switches a port off by itself, because what is in it disturbs the others (11.8.1).
    pub fn switches_off(&mut self, port: u8) {
        let port = self.port(port).expect("the hub has this port");
        port.state &= !IS_ON;
        port.news |= ON_NEWS;
        port.device = port.device.as_ref().map(Device::unplugged);
    }

    /// Too much flows at a port: the hub takes its power (11.12.5).
    pub fn draws_too_much(&mut self, port: u8) {
        let port = self.port(port).expect("the hub has this port");
        port.state = TOO_MUCH_CURRENT;
        port.news |= CURRENT_NEWS | DEVICE_NEWS;
        port.device = port.device.as_ref().map(Device::unplugged);
    }

    /// Too much flows in all ports together: the hub takes the power from each.
    pub fn hub_draws_too_much(&mut self) {
        self.state |= HUB_CURRENT;
        self.news |= HUB_CURRENT;
        for port in &mut self.ports {
            if port.state & HAS_DEVICE != 0 {
                port.news |= DEVICE_NEWS;
            }
            port.state = 0;
            port.reset_ends = None;
            port.shows_up = None;
            port.device = port.device.as_ref().map(Device::unplugged);
        }
    }

    /// That is over.
    pub fn hub_draws_no_more(&mut self) {
        self.state &= !HUB_CURRENT;
        self.news |= HUB_CURRENT;
    }

    /// That is over. The power stays off until the hub is told to switch it on.
    pub fn draws_no_more(&mut self, port: u8) {
        let port = self.port(port).expect("the hub has this port");
        port.state &= !TOO_MUCH_CURRENT;
        port.news |= CURRENT_NEWS;
    }
}
