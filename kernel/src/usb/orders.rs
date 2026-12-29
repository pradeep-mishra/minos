//! Carries out the orders `shared::usb` gives for one USB controller, and brings back what the
//! controller answers.
//!
//! An order is carried out in one of three ways. Some only touch the controller's registers and are
//! done at once. Some go into the controller's list of orders ("commands"). And a question to a
//! device goes into the list of that device's control channel ("control transfer"). For the last two
//! the answer comes later, in the controller's list of news ("events"). At most one of them is
//! under way at a time.
//!
//! The numbers in the lists are made in `shared::usb::entries`; the ones in brackets here are
//! sections of the standard, "xHCI 1.2".

use shared::handover::PAGE_SIZE;
use shared::usb::entries::{
    self, CONTROL_CHANNEL, DEVICE_ITSELF, Data, Entry, Event, HubsBetween, KeyChannel, TURN, code,
    control_channel_context, device_context, device_context_with, hub_context,
};
use shared::usb::register_values as values;
use shared::usb::{
    Answer, ControllerState, LONGEST_ANSWER, MOST_PLACES, News, NotPossible, Order, PciPlace,
    Place, PortSet, UsbDecisions, request_to_forget,
};

use super::lists::{self, LIST_LENGTH, NEWS_LENGTH, NewsList, WorkList};
use super::registers::{self, NoWay, Registers, Steering, ability};
use super::taking_over;
use crate::memory::Memory;
use crate::waiting::Waiting;
use crate::{device_window, pci};

/// How many empty reports each keyboard has waiting. So many key changes are kept while minos is
/// busy with a command.
const REPORT_COUNT: usize = 16;
/// The most bytes one of them has room for. The simple form of a keyboard's data takes 8.
const REPORT_ROOM: u16 = 128;
const _: () = assert!(LIST_LENGTH.is_multiple_of(REPORT_COUNT));

/// A USB controller, as the kernel deals with it.
pub struct Controller {
    /// Its number for minos, from 1.
    number: u8,
    /// Where it is on the PCI bus.
    place: PciPlace,
    /// The way to its registers, once it may answer and does.
    registers: Option<Registers>,
    /// Whether minos has ever reset it.
    was_reset: bool,
    /// Whether it has been told that this controller broke, since it was last started.
    is_known_broken: bool,
    /// What it shares with minos. There from its first start on.
    shared: Option<Shared>,
    /// The order that has no answer yet.
    under_way: UnderWay,
}

/// The memory a controller and minos share, and what minos knows about it.
struct Shared {
    /// The first of its pages, and how many there are. A second start uses the same ones.
    pages: u64,
    /// See above.
    page_count: usize,
    /// How many of them, at the end, are the controller's own working pages.
    working_page_count: usize,
    /// Whether the controller understands addresses above 4 GB.
    knows_all_memory: bool,
    /// Bytes in each part of a device's description.
    context_size: usize,
    /// Whether the controller has been started and not been reset since.
    is_started: bool,
    /// The list of orders.
    orders: WorkList,
    /// The list of news.
    news: NewsList,
    /// The places for devices.
    places: &'static mut [DevicePlace],
}

/// What each of a controller's pages is for. The array that names its working pages comes next, and
/// then these pages themselves.
mod page {
    /// Says where the description of each device is ("device context base address array").
    pub const DEVICE_TABLE: u64 = 0;
    /// The list of orders.
    pub const ORDERS: u64 = 1;
    /// The list of news.
    pub const NEWS: u64 = 2;
    /// Says where the list of news is ("event ring segment table").
    pub const NEWS_PIECES: u64 = 3;
    /// What an order says about a device ("input context").
    pub const INPUT: u64 = 4;
    /// The array of working pages ("scratchpad buffer array").
    pub const WORKING_PAGES: u64 = 5;
}

/// A place for a device. Its memory is taken once, when the first device gets it, and then serves
/// every further one.
#[derive(Clone, Copy)]
struct DevicePlace {
    /// The first of its pages, once they were taken.
    pages: Option<u64>,
    /// Whether the controller may still write there: from the first order about a device in it
    /// until the controller has confirmed that it let go, or was reset.
    is_held: bool,
    /// The device, as long as it is listened to.
    device: Option<Device>,
}

impl DevicePlace {
    /// One that no device has had yet.
    const NEW: DevicePlace = DevicePlace {
        pages: None,
        is_held: false,
        device: None,
    };

    /// After a reset the controller has forgotten all devices and writes nowhere (4.2, 5.4.1).
    fn forget_device(&mut self) {
        self.is_held = false;
        self.device = None;
    }
}

/// A device, or rather one try of it.
#[derive(Clone, Copy)]
struct Device {
    /// The number the controller gave it ("slot ID").
    number: u8,
    /// Its place for minos.
    place: Place,
    /// The first of its pages.
    pages: u64,
    /// The list of its control channel.
    control: WorkList,
    /// Whether a question to it was given up on, so that its control channel may still be busy.
    has_open_question: bool,
    /// Its key channel, once that has been opened.
    keys: Option<Keys>,
}

/// What each of a device's pages is for.
mod device_page {
    /// The controller's own description of the device ("device context"), and in the upper half
    /// the keyboard's reports.
    pub const DESCRIPTION: u64 = 0;
    /// The list of the control channel.
    pub const CONTROL: u64 = 1;
    /// The list of the key channel.
    pub const KEYS: u64 = 2;
    /// What goes with a question, or comes back.
    pub const DATA: u64 = 3;
    /// How many there are.
    pub const COUNT: usize = 4;
}
/// Where in the first page the reports begin. The description takes 2 KB at most.
const REPORTS_START: u64 = 2048;
const _: () = assert!(REPORTS_START as usize + REPORT_COUNT * REPORT_ROOM as usize <= 4096);
const _: () = assert!(LONGEST_ANSWER <= PAGE_SIZE as usize);

/// The channel a keyboard's reports come through.
#[derive(Clone, Copy)]
struct Keys {
    /// Its number at the controller.
    channel: u8,
    /// Its list.
    list: WorkList,
    /// How many bytes each report has room for.
    room: u16,
    /// The place in the list of the report that will be filled next.
    oldest: usize,
    /// How many empty reports are waiting: all, or none after reading went wrong.
    waiting: usize,
}

/// The order that has no answer yet.
#[derive(Clone, Copy)]
enum UnderWay {
    /// There is none.
    Nothing,
    /// One in the list of orders.
    Order {
        /// The address of its entry.
        entry: u64,
        /// What to do once it has succeeded.
        then: Then,
    },
    /// A question to a device.
    Question(Question),
    /// One in the list of orders is being taken back.
    TakingBack,
}

/// What to do once an order has succeeded.
#[derive(Clone, Copy)]
enum Then {
    /// Say so.
    Tell,
    /// Tell the number the controller gave.
    TellDeviceNumber,
    /// Hand the empty reports over, and say so.
    HandOverReports(Place),
    /// The controller has let go of a device: its place may be used again.
    FreePlace {
        /// The place, if the device had got one.
        place: Option<Place>,
        /// The number the device had.
        device: u8,
    },
}

/// A question to a device that has no answer yet.
#[derive(Clone, Copy)]
struct Question {
    /// The device.
    place: Place,
    /// The addresses of its entries: the request, its data if there is any, and the end.
    request: u64,
    /// See above.
    data: Option<u64>,
    /// See above.
    end: u64,
    /// How many bytes may come.
    room: usize,
    /// Whether an answer comes at all, or only "understood".
    has_answer: bool,
}

/// Passes on what a controller has to say.
pub struct Teller<'a> {
    /// Who decides what comes next.
    pub decisions: &'a mut UsbDecisions,
    /// The controller's number.
    pub controller: u8,
    /// Tells the time.
    pub waiting: Waiting,
}

impl Teller<'_> {
    /// Passes on how an order ended.
    fn answer(&mut self, answer: Answer) {
        let now = self.waiting.now();
        self.decisions.take_answer(self.controller, answer, now);
    }

    /// Passes on something the controller says by itself.
    fn news(&mut self, news: News) {
        let now = self.waiting.now();
        self.decisions.take_news(self.controller, news, now);
    }
}

impl Controller {
    /// A controller nothing has been done with yet.
    pub fn new(number: u8, place: PciPlace) -> Controller {
        Controller {
            number,
            place,
            registers: None,
            was_reset: false,
            is_known_broken: false,
            shared: None,
            under_way: UnderWay::Nothing,
        }
    }

    /// Its number, from 1.
    pub fn number(&self) -> u8 {
        self.number
    }

    /// Where it is on the PCI bus.
    pub fn place(&self) -> PciPlace {
        self.place
    }

    /// Its state now.
    fn state(&self) -> ControllerState {
        taking_over::state(self.place, self.registers.as_ref(), self.was_reset)
    }

    /// Tells it to stop, if it can be told anything. Used before the PC restarts or goes off.
    pub fn stop(&self) {
        if let Some(registers) = &self.registers
            && self.state().is_ready
        {
            taking_over::stop(registers);
        }
    }

    /// Whether nothing comes from it any more.
    pub fn has_stopped(&self) -> bool {
        let state = self.state();
        state.is_silent || !state.is_ready || state.is_stopped
    }

    // The orders.

    /// Carries an order out, or begins to. The answer goes to `teller`, at once or from
    /// [`Controller::collect_news`]. `memory` is missing as long as none may be handed out.
    pub fn carry_out(&mut self, order: Order, memory: Option<&mut Memory>, teller: &mut Teller) {
        if let Err(problem) = self.try_to_carry_out(order, memory, teller) {
            teller.answer(Answer::NotPossible(problem));
        }
    }

    /// Does the work of [`Controller::carry_out`]. Fails when an order could not even be given.
    fn try_to_carry_out(
        &mut self,
        order: Order,
        memory: Option<&mut Memory>,
        teller: &mut Teller,
    ) -> Result<(), NotPossible> {
        // Three orders need no way to the registers.
        match order {
            Order::AllowAccess => {
                self.allow_access()?;
                teller.answer(Answer::Done);
                return Ok(());
            }
            Order::ReadState => {
                teller.answer(Answer::State(self.state()));
                return Ok(());
            }
            Order::CutOff => {
                pci::cut_off_from_memory(self.place);
                teller.answer(Answer::Done);
                return Ok(());
            }
            _ => {}
        }
        let registers = self.registers.ok_or(NotPossible::Silent)?;
        match order {
            Order::AskFirmwareToLetGo => taking_over::ask_firmware_to_let_go(&registers),
            Order::Take => taking_over::take(&registers),
            Order::Stop => taking_over::stop(&registers),
            Order::Reset => self.reset(&registers, teller.waiting),
            Order::SetUpAndStart => {
                self.set_up_and_start(&registers, memory)?;
                let port_count = registers.port_count();
                let mut usb_3_ports = PortSet::EMPTY;
                for port in 1..=port_count {
                    if taking_over::port_kind(&registers, port).is_usb_3 {
                        usb_3_ports.add(port);
                    }
                }
                teller.answer(Answer::Started {
                    port_count,
                    usb_3_ports,
                });
                return Ok(());
            }
            Order::ReadAllPorts => {
                let mut ports = [Default::default(); u8::MAX as usize];
                for (port, state) in (1..=registers.port_count()).zip(&mut ports) {
                    *state = registers.port(port);
                }
                let count = usize::from(registers.port_count());
                teller.answer(Answer::Ports(&ports[..count]));
                return Ok(());
            }
            Order::ResetPort { port } => {
                let is_usb_3 = taking_over::port_kind(&registers, port).is_usb_3;
                registers.write_port(port, registers.port(port).to_reset(is_usb_3));
            }
            Order::ClearPortNews { port } => {
                let before = registers.port(port);
                registers.write_port(port, before.to_clear_news());
                let state = registers.port(port).with_news_of(before);
                teller.answer(Answer::Port(state));
                return Ok(());
            }
            Order::TakeBack => return self.take_back(&registers, teller),
            Order::HandOverReports { place } => {
                self.started()?.hand_over_reports(place, &registers)?;
            }
            Order::Ask { place, request } => {
                let [.., low, high] = request;
                let data = match u16::from_le_bytes([low, high]) {
                    0 => Data::None,
                    length if usize::from(length) <= LONGEST_ANSWER => Data::In(length),
                    _ => return Err(NotPossible::Senseless),
                };
                return self.ask(&registers, place, request, data, true);
            }
            Order::Tell {
                place,
                request,
                byte,
            } => {
                let [.., low, high] = request;
                let data = match (u16::from_le_bytes([low, high]), byte) {
                    (0, None) => Data::None,
                    (1, Some(byte)) => {
                        let device = self.started()?.device(place)?;
                        lists::write_numbers(device.page(device_page::DATA), &[byte.into()]);
                        Data::Out(1)
                    }
                    _ => return Err(NotPossible::Senseless),
                };
                return self.ask(&registers, place, request, data, false);
            }
            Order::ForgetMessage {
                hub,
                device,
                from_device,
            } => {
                let description = self.started()?.description(device)?;
                let request = request_to_forget(description, from_device);
                return self.ask(&registers, hub, request, Data::None, false);
            }
            _ => return self.give_order(order, &registers, memory),
        }
        // What only touched registers is done by now.
        teller.answer(Answer::Done);
        Ok(())
    }

    /// Lets the controller answer and reach memory, and finds the way to its registers.
    fn allow_access(&mut self) -> Result<(), NotPossible> {
        // The firmware may have put its own settings back when it ended, so this comes before the
        // first register is read (5.2).
        pci::allow_access(self.place);
        let real_address = pci::registers_address(self.place).ok_or(NotPossible::Senseless)?;
        let base = device_window::open_for_controller(usize::from(self.number - 1), real_address)
            .ok_or(NotPossible::Senseless)?;
        self.registers = Some(Registers::find(base).map_err(|problem| match problem {
            NoWay::Silent => NotPossible::Silent,
            NoWay::Senseless => NotPossible::Senseless,
        })?);
        Ok(())
    }

    /// Begins a reset, and forgets all that was under way.
    fn reset(&mut self, registers: &Registers, waiting: Waiting) {
        /// Thousandths of a second in which a controller must not be touched at all after this
        /// order. Intel's may otherwise stop the whole PC, as the makers of Linux found out.
        const REST: u64 = 1;

        taking_over::reset(registers);
        waiting.rest(REST);
        self.was_reset = true;
        self.under_way = UnderWay::Nothing;
        if let Some(shared) = &mut self.shared {
            shared.is_started = false;
            shared
                .places
                .iter_mut()
                .for_each(DevicePlace::forget_device);
        }
    }

    /// Makes the lists, tells the controller where they are, and starts it (4.2).
    fn set_up_and_start(
        &mut self,
        registers: &Registers,
        memory: Option<&mut Memory>,
    ) -> Result<(), NotPossible> {
        if self.shared.is_none() {
            let memory = memory.ok_or(NotPossible::NoMemory)?;
            self.shared = Some(Shared::take(registers, memory)?);
        }
        let shared = self.shared.as_mut().ok_or(NotPossible::NoMemory)?;
        shared.begin_anew();

        let counts = registers.ability(ability::COUNTS);
        let device_count = values::device_count(counts, MOST_PLACES);
        registers.write(Steering::DeviceCount, device_count);
        registers.write_address(Steering::DeviceTable, shared.page(page::DEVICE_TABLE));
        let orders = values::order_list(shared.orders.start());
        registers.write_address(Steering::OrderList, orders);
        // The address of the pieces comes last: it makes the list count (4.9.4).
        registers.write_news(registers::News::PieceCount, 1);
        let read_up_to = values::news_read_up_to(shared.page(page::NEWS));
        registers.write_news_address(registers::News::ReadUpTo, read_up_to);
        registers.write_news_address(registers::News::Pieces, shared.page(page::NEWS_PIECES));

        // No interrupts: minos looks into the list of news by itself, which 4.2 allows.
        let before = registers.read(Steering::Command);
        registers.write(Steering::Command, values::to_run(before));
        shared.is_started = true;
        self.is_known_broken = false;

        // After a reset every port has power (4.3). This is for one that has not.
        for port in 1..=registers.port_count() {
            let state = registers.port(port);
            if !state.has_power() {
                registers.write_port(port, state.to_switch_power_on());
            }
        }
        Ok(())
    }

    /// What is shared with the controller, if it has been started.
    fn started(&mut self) -> Result<&mut Shared, NotPossible> {
        self.shared
            .as_mut()
            .filter(|shared| shared.is_started)
            .ok_or(NotPossible::Senseless)
    }

    /// Puts an order into the controller's list. Its answer comes with the news.
    fn give_order(
        &mut self,
        order: Order,
        registers: &Registers,
        memory: Option<&mut Memory>,
    ) -> Result<(), NotPossible> {
        let shared = self.started()?;
        let input = shared.page(page::INPUT);
        let (entry, then) = match order {
            Order::AskForDeviceNumber { port } => {
                let kind = taking_over::port_kind(registers, port);
                let entry = Entry::new_device_number(kind.number);
                (shared.orders.add(entry), Then::TellDeviceNumber)
            }
            Order::GiveAddress {
                place,
                device,
                port,
                hubs,
                speed,
                message_size,
            } => {
                let memory = memory.ok_or(NotPossible::NoMemory)?;
                let speed = entries::speed_number(speed, registers.port(port));
                shared.add_device(memory, place, device)?;
                shared.describe_new_device(place, speed, (port, hubs), message_size)?;
                let entry = Entry::give_address(input, device);
                (shared.orders.add(entry), Then::Tell)
            }
            Order::SetMessageSize { place, size } => {
                let device = shared.device(place)?;
                let context = control_channel_context(size, device.control.start());
                let number = device.number;
                shared.begin_input(entries::PARTS_TO_CORRECT);
                shared.write_input(CONTROL_CHANNEL, &context);
                (shared.orders.add(Entry::correct(input, number)), Then::Tell)
            }
            Order::SayItIsHub {
                place,
                port_count,
                think_time,
            } => {
                let current = shared.description(place)?;
                let number = shared.device(place)?.number;
                shared.begin_input(entries::PARTS_OF_HUB);
                let context = hub_context(current, port_count, think_time);
                shared.write_input(DEVICE_ITSELF, &context);
                let entry = Entry::open_channel(input, number);
                (shared.orders.add(entry), Then::Tell)
            }
            Order::ClearRefusal { place } => {
                let device = shared.device_mut(place)?;
                let number = device.number;
                // The controller reads nothing of a halted channel's list, so it can begin anew.
                device.control = WorkList::begin(device.page(device_page::CONTROL));
                let list = device.control.start();
                let entry = shared.restart_channel(number, CONTROL_CHANNEL, list);
                (entry, Then::Tell)
            }
            Order::OpenKeyChannel {
                place,
                channel,
                size,
                burst,
                interval,
                speed,
            } => {
                let number = shared.device(place)?.number;
                shared.describe_key_channel(
                    place,
                    KeyChannel {
                        channel,
                        size,
                        burst,
                        interval,
                        speed,
                    },
                )?;
                (
                    shared.orders.add(Entry::open_channel(input, number)),
                    Then::Tell,
                )
            }
            Order::ClearKeyChannel { place } => {
                let device = shared.device_mut(place)?;
                let number = device.number;
                let page = device.page(device_page::KEYS);
                let keys = device.keys.as_mut().ok_or(NotPossible::Senseless)?;
                keys.list = WorkList::begin(page);
                keys.waiting = 0;
                let (channel, list) = (keys.channel, keys.list.start());
                let entry = shared.restart_channel(number, channel, list);
                (entry, Then::HandOverReports(place))
            }
            Order::GiveBack { place, device } => {
                let entry = shared.give_back(place, device);
                (entry, Then::FreePlace { place, device })
            }
            _ => return Err(NotPossible::Senseless),
        };
        self.under_way = UnderWay::Order { entry, then };
        registers.ring(0, 0);
        Ok(())
    }

    /// Puts a question into the list of a device's control channel (4.11.2.2).
    fn ask(
        &mut self,
        registers: &Registers,
        place: Place,
        request: [u8; 8],
        data: Data,
        has_answer: bool,
    ) -> Result<(), NotPossible> {
        let device = self.started()?.device_mut(place)?;
        let number = device.number;
        let first = Entry::request(request, data);
        let last = Entry::understood(data);
        let (request, data_entry, end) = match Entry::data(device.page(device_page::DATA), data) {
            Some(middle) => {
                let [first, middle, last] = device.control.add_together([first, middle, last]);
                (first, Some(middle), last)
            }
            None => {
                let [first, last] = device.control.add_together([first, last]);
                (first, None, last)
            }
        };
        self.under_way = UnderWay::Question(Question {
            place,
            request,
            data: data_entry,
            end,
            room: match data {
                Data::In(length) => length.into(),
                Data::Out(_) | Data::None => 0,
            },
            has_answer,
        });
        registers.ring(number, CONTROL_CHANNEL);
        Ok(())
    }

    /// Takes back the order under way.
    fn take_back(&mut self, registers: &Registers, teller: &mut Teller) -> Result<(), NotPossible> {
        match self.under_way {
            UnderWay::Order { .. } => {
                // While the list is being worked on, only the order to give up counts. Should it
                // have come to rest in this very moment, the address counts too, so it is right.
                let list = self.started()?.orders.start();
                let give_up = values::order_list_to_give_up(list);
                registers.write_address(Steering::OrderList, give_up);
                self.under_way = UnderWay::TakingBack;
            }
            UnderWay::Question(Question { place, .. }) => {
                self.started()?.device_mut(place)?.has_open_question = true;
                self.under_way = UnderWay::Nothing;
                teller.answer(Answer::Done);
            }
            UnderWay::TakingBack => {}
            UnderWay::Nothing => teller.answer(Answer::Done),
        }
        Ok(())
    }

    // The news.

    /// Reads all the controller has written since the last time, and passes it on.
    pub fn collect_news(&mut self, teller: &mut Teller) {
        /// The most entries to read in one look, so that a device that floods the list cannot hold
        /// minos up.
        const MOST_AT_ONCE: usize = 256;

        let Some(registers) = self.registers else {
            return;
        };
        if self.started().is_err() {
            return;
        }
        let state = self.state();
        if (state.is_silent || state.is_broken) && !self.is_known_broken {
            self.is_known_broken = true;
            teller.news(News::Broken(state));
        }
        if state.is_silent {
            return;
        }
        // Looked at before the news is read: what the controller wrote before it came to rest is
        // then certain to be in the list.
        let is_at_rest = !values::is_working_on_orders(registers.read(Steering::OrderList));

        let mut has_read = false;
        for _ in 0..MOST_AT_ONCE {
            let Some(entry) = self.next_news() else {
                break;
            };
            has_read = true;
            match Event::read(entry) {
                Event::Port { port } => {
                    let state = registers.port(port);
                    teller.news(News::Port { port, state });
                }
                Event::Order {
                    entry,
                    code,
                    device,
                } => self.end_order(entry, code, device, &registers, teller),
                Event::Transfer {
                    entry,
                    code,
                    left_over,
                    device,
                    channel,
                } => {
                    if channel == CONTROL_CHANNEL {
                        self.end_question(entry, code, left_over, device, teller);
                    } else if let Some(shared) = &mut self.shared {
                        let ended = Transfer {
                            entry,
                            code,
                            left_over,
                        };
                        shared.take_report(device, channel, ended, &registers, teller);
                    }
                }
                Event::Other => {}
            }
        }
        if has_read && let Some(shared) = &self.shared {
            // Only with something read: the same place must not be written twice (5.5.2.3.3).
            let up_to = values::news_read_up_to(shared.news.next_address());
            registers.write_news_address(registers::News::ReadUpTo, up_to);
        }
        if matches!(self.under_way, UnderWay::TakingBack) && is_at_rest {
            self.begin_orders_anew(&registers);
            teller.answer(Answer::Done);
        }
    }

    /// The next entry of the list of news.
    fn next_news(&mut self) -> Option<Entry> {
        self.shared.as_mut()?.news.take()
    }

    /// After an order was taken back: whatever is left in the list of orders must never be carried
    /// out, so the list begins anew.
    fn begin_orders_anew(&mut self, registers: &Registers) {
        self.under_way = UnderWay::Nothing;
        if let Some(shared) = &mut self.shared {
            shared.orders = WorkList::begin(shared.page(page::ORDERS));
            let list = values::order_list(shared.orders.start());
            registers.write_address(Steering::OrderList, list);
        }
    }

    /// An order has ended. One that nobody waits for is ignored.
    fn end_order(
        &mut self,
        entry: u64,
        code: u8,
        device: u8,
        registers: &Registers,
        teller: &mut Teller,
    ) {
        let UnderWay::Order { entry: own, then } = self.under_way else {
            return;
        };
        if entry != own {
            return;
        }
        self.under_way = UnderWay::Nothing;
        if code != code::SUCCESS {
            teller.answer(Answer::Refused(code));
            return;
        }
        match then {
            Then::Tell => teller.answer(Answer::Done),
            // The number is a place in tables of ours, so it is checked before use.
            Then::TellDeviceNumber if (1..=MOST_PLACES).contains(&usize::from(device)) => {
                teller.answer(Answer::DeviceNumber(device));
            }
            Then::TellDeviceNumber => teller.answer(Answer::NotPossible(NotPossible::Senseless)),
            Then::FreePlace { place, device } => {
                if let Some(shared) = &mut self.shared {
                    shared.free_place(place, device);
                }
                teller.answer(Answer::Done);
            }
            Then::HandOverReports(place) => {
                let result = self
                    .started()
                    .and_then(|shared| shared.hand_over_reports(place, registers));
                teller.answer(match result {
                    Ok(()) => Answer::Done,
                    Err(problem) => Answer::NotPossible(problem),
                });
            }
        }
    }

    /// Something came on a device's control channel. What nobody waits for is ignored.
    fn end_question(
        &mut self,
        entry: u64,
        code: u8,
        left_over: u32,
        device: u8,
        teller: &mut Teller,
    ) {
        let UnderWay::Question(question) = &mut self.under_way else {
            return;
        };
        let Some(asked) = self
            .shared
            .as_ref()
            .and_then(|shared| shared.device(question.place).ok())
            .filter(|asked| asked.number == device)
        else {
            return;
        };
        let is_data = question.data == Some(entry);
        if !is_data && entry != question.request && entry != question.end {
            return;
        }
        if !matches!(code, code::SUCCESS | code::FEWER_BYTES) {
            self.under_way = UnderWay::Nothing;
            teller.answer(Answer::Refused(code));
        } else if is_data {
            // Fewer bytes came than there was room for. "Understood" still follows.
            question.room = entries::bytes_that_came(question.room, left_over);
        } else if entry == question.end {
            let (room, has_answer) = (question.room, question.has_answer);
            let data = asked.page(device_page::DATA);
            self.under_way = UnderWay::Nothing;
            if has_answer {
                // SAFETY: the question has ended, so the controller is done with this page, and
                // the next question comes only after this answer has been taken. `room` is no more
                // than was asked for, which `try_to_carry_out` has limited to a page.
                teller.answer(Answer::Bytes(unsafe { lists::bytes(data, room) }));
            } else {
                teller.answer(Answer::Done);
            }
        }
    }
}

/// How something in a device's list ended.
struct Transfer {
    /// The entry's address.
    entry: u64,
    /// The controller's number for what happened.
    code: u8,
    /// How many bytes of its room were not used.
    left_over: u32,
}

impl Shared {
    /// Takes the memory a controller needs.
    fn take(registers: &Registers, memory: &mut Memory) -> Result<Shared, NotPossible> {
        /// Bytes of an address in the array of working pages.
        const ADDRESS_SIZE: usize = 8;

        if !values::has_ordinary_pages(registers.read(Steering::PageSizes)) {
            return Err(NotPossible::Senseless);
        }
        let kinds = registers.ability(ability::KINDS);
        let knows_all_memory = values::knows_all_memory(kinds);
        let working_page_count = entries::working_page_count(registers.ability(ability::MEMORY));
        let array_pages = (working_page_count * ADDRESS_SIZE).div_ceil(PAGE_SIZE as usize);
        let page_count = page::WORKING_PAGES as usize + array_pages + working_page_count;
        let pages = lists::take_pages(memory, page_count, knows_all_memory)?;
        let places = memory
            .take(MOST_PLACES, DevicePlace::NEW)
            .ok_or(NotPossible::NoMemory)?;
        Ok(Shared {
            pages,
            page_count,
            working_page_count,
            knows_all_memory,
            context_size: entries::context_size(kinds),
            is_started: false,
            orders: WorkList::begin(pages + page::ORDERS * PAGE_SIZE),
            news: NewsList::begin(pages + page::NEWS * PAGE_SIZE),
            places,
        })
    }

    /// The address of one of the pages.
    fn page(&self, number: u64) -> u64 {
        self.pages + number * PAGE_SIZE
    }

    /// Puts everything into the state a controller expects at its start. It must have been reset.
    fn begin_anew(&mut self) {
        for number in 0..self.page_count as u64 {
            lists::empty_page(self.page(number));
        }
        self.places.iter_mut().for_each(DevicePlace::forget_device);
        self.orders = WorkList::begin(self.page(page::ORDERS));
        self.news = NewsList::begin(self.page(page::NEWS));
        let piece = entries::news_piece(self.page(page::NEWS), NEWS_LENGTH as u16);
        lists::write_numbers(self.page(page::NEWS_PIECES), &piece);
        // The working pages: the device table's first entry leads to an array, and that to each
        // of them (4.20, 6.6).
        if self.working_page_count > 0 {
            let array = self.page(page::WORKING_PAGES);
            let first = self.page((self.page_count - self.working_page_count) as u64);
            for index in 0..self.working_page_count as u64 {
                lists::write_address(array + index * 8, first + index * PAGE_SIZE);
            }
            lists::write_address(self.page(page::DEVICE_TABLE), array);
        }
    }

    /// The device at a place.
    fn device(&self, place: Place) -> Result<&Device, NotPossible> {
        self.places
            .get(usize::from(place.0))
            .and_then(|place| place.device.as_ref())
            .ok_or(NotPossible::Senseless)
    }

    /// The device at a place, to change it.
    fn device_mut(&mut self, place: Place) -> Result<&mut Device, NotPossible> {
        self.places
            .get_mut(usize::from(place.0))
            .and_then(|place| place.device.as_mut())
            .ok_or(NotPossible::Senseless)
    }

    /// What the controller itself has written down about a device, without its channels.
    fn description(&self, place: Place) -> Result<[u32; 4], NotPossible> {
        let device = self.device(place)?;
        Ok(lists::read_numbers(device.page(device_page::DESCRIPTION)))
    }

    /// Gets a place ready for a new device. The first time its pages are taken; from then on the
    /// same ones are emptied and used again. Refused as long as the controller has not confirmed
    /// that it let go of the device before, whatever `shared::usb` thinks: it could still write
    /// there.
    fn add_device(
        &mut self,
        memory: &mut Memory,
        place: Place,
        number: u8,
    ) -> Result<(), NotPossible> {
        let room = self
            .places
            .get_mut(usize::from(place.0))
            .filter(|room| !room.is_held && (1..=MOST_PLACES).contains(&usize::from(number)))
            .ok_or(NotPossible::Senseless)?;
        let pages = match room.pages {
            Some(pages) => {
                for page in 0..device_page::COUNT as u64 {
                    lists::empty_page(pages + page * PAGE_SIZE);
                }
                pages
            }
            None => lists::take_pages(memory, device_page::COUNT, self.knows_all_memory)?,
        };
        room.pages = Some(pages);
        room.is_held = true;
        room.device = Some(Device {
            number,
            place,
            pages,
            control: WorkList::begin(pages + device_page::CONTROL * PAGE_SIZE),
            has_open_question: false,
            keys: None,
        });
        // From here on the controller finds its description of the device (4.5.1).
        let description = pages + device_page::DESCRIPTION * PAGE_SIZE;
        lists::write_address(self.device_table_entry(number), description);
        Ok(())
    }

    /// The controller has confirmed that it let go of a device (4.6.4). Its description must not be
    /// found any more, and only now may another device get its place.
    fn free_place(&mut self, place: Option<Place>, number: u8) {
        lists::write_address(self.device_table_entry(number), 0);
        if let Some(room) = place.and_then(|place| self.places.get_mut(usize::from(place.0))) {
            room.is_held = false;
        }
    }

    /// Where the device table says where a device's description is.
    fn device_table_entry(&self, number: u8) -> u64 {
        self.page(page::DEVICE_TABLE) + u64::from(number) * 8
    }

    // What an order says about a device: first which parts count, then the parts.

    /// Begins it. `parts` has a bit for each part that counts, bit 0 for the device itself and the
    /// others for its channels ("add context flags", 6.2.5.1).
    fn begin_input(&self, parts: u32) {
        let input = self.page(page::INPUT);
        lists::empty_page(input);
        lists::write_numbers(input, &[0, parts]);
    }

    /// Writes one part: 0 is the device itself, the others are its channels.
    fn write_input(&self, part: u8, numbers: &[u32]) {
        let place = entries::place_in_input(part, self.context_size);
        lists::write_numbers(self.page(page::INPUT) + place as u64, numbers);
    }

    /// Says what a new device is like (4.3.3).
    fn describe_new_device(
        &self,
        place: Place,
        speed_number: u8,
        (port, hubs): (u8, HubsBetween),
        message_size: u16,
    ) -> Result<(), NotPossible> {
        let list = self.device(place)?.control.start();
        self.begin_input(entries::PARTS_OF_NEW_DEVICE);
        let device = device_context(speed_number, port, hubs, CONTROL_CHANNEL);
        self.write_input(DEVICE_ITSELF, &device);
        self.write_input(
            CONTROL_CHANNEL,
            &control_channel_context(message_size, list),
        );
        Ok(())
    }

    /// Says what a device's key channel is like, and remembers it (4.6.6).
    fn describe_key_channel(
        &mut self,
        place: Place,
        channel: KeyChannel,
    ) -> Result<(), NotPossible> {
        /// The bit for "from the device to the PC" in the device's name for a channel.
        const FROM_DEVICE: u8 = 1 << 7;

        let number = channel.number();
        // Only a channel of its own that leads to the PC can bring keys.
        if channel.channel & FROM_DEVICE == 0 || number <= CONTROL_CHANNEL || channel.size == 0 {
            return Err(NotPossible::Senseless);
        }
        let device = self.device_mut(place)?;
        let list = WorkList::begin(device.page(device_page::KEYS));
        let room = channel.most_at_once().min(REPORT_ROOM);
        device.keys = Some(Keys {
            channel: number,
            list,
            room,
            oldest: 0,
            waiting: 0,
        });
        let current = self.description(place)?;
        self.begin_input(entries::parts_to_open(number));
        self.write_input(DEVICE_ITSELF, &device_context_with(current, number));
        self.write_input(number, &channel.context(list.start(), room));
        Ok(())
    }

    /// Orders the controller to end a channel's halt and go on at the start of its new list (4.6.8,
    /// 4.6.10). Both orders go into the list at once; the second one's answer counts. If there was
    /// no halt, only the first is refused.
    fn restart_channel(&mut self, device: u8, channel: u8, list: u64) -> u64 {
        let [_, last] = self.orders.add_together([
            Entry::end_halt(device, channel),
            Entry::read_on_from(list, TURN, device, channel),
        ]);
        last
    }

    /// Orders the controller to forget a device. Its channels must be at rest before that (4.6.4),
    /// so those that may still be waiting for something are stopped first. Only the last order's
    /// answer counts. From now on nothing that still comes from the device is listened to.
    fn give_back(&mut self, place: Option<Place>, number: u8) -> u64 {
        let device = place
            .and_then(|place| self.places.get_mut(usize::from(place.0)))
            .and_then(|room| room.device.take());
        if let Some(device) = device {
            if device.has_open_question {
                self.orders
                    .add(Entry::stop_channel(number, CONTROL_CHANNEL));
            }
            if let Some(keys) = device.keys {
                self.orders.add(Entry::stop_channel(number, keys.channel));
            }
        }
        self.orders.add(Entry::device_number_back(number))
    }

    // Reports from keyboards.

    /// Hands all of a keyboard's empty reports to the controller.
    fn hand_over_reports(
        &mut self,
        place: Place,
        registers: &Registers,
    ) -> Result<(), NotPossible> {
        let device = self.device_mut(place)?;
        let (number, reports) = (device.number, device.reports());
        let keys = device.keys.as_mut().ok_or(NotPossible::Senseless)?;
        if keys.waiting > 0 {
            return Err(NotPossible::Senseless);
        }
        keys.oldest = keys.list.next();
        for _ in 0..REPORT_COUNT {
            keys.hand_over_one(reports);
        }
        keys.waiting = REPORT_COUNT;
        registers.ring(number, keys.channel);
        Ok(())
    }

    /// Something came on a key channel: passes the report on, and hands it over again.
    fn take_report(
        &mut self,
        number: u8,
        channel: u8,
        ended: Transfer,
        registers: &Registers,
        teller: &mut Teller,
    ) {
        let Some(device) = self
            .places
            .iter_mut()
            .filter_map(|room| room.device.as_mut())
            .find(|device| device.number == number)
        else {
            return;
        };
        let (place, reports) = (device.place, device.reports());
        let Some(keys) = device.keys.as_mut().filter(|keys| keys.channel == channel) else {
            return;
        };
        if keys.waiting == 0 {
            return;
        }
        if !matches!(ended.code, code::SUCCESS | code::FEWER_BYTES) {
            keys.waiting = 0;
            let code = ended.code;
            teller.news(News::ReadingStopped { place, code });
            return;
        }
        // Some controllers tell the same twice. Only a report that is really waiting counts.
        let Some(filled) = keys.list.place(ended.entry) else {
            return;
        };
        let ahead = (filled + LIST_LENGTH - keys.oldest) % LIST_LENGTH;
        if ahead >= keys.waiting {
            return;
        }
        let count = entries::bytes_that_came(keys.room.into(), ended.left_over);
        // SAFETY: the controller has filled this report and is done with it. It is handed over
        // again only below, once it has been read.
        let bytes = unsafe { lists::bytes(report_address(reports, filled), count) };
        teller.news(News::Report { place, bytes });
        // Reports are filled in order. Should one have been left out, it is handed over again too.
        for _ in 0..=ahead {
            keys.hand_over_one(reports);
        }
        keys.oldest = (filled + 1) % LIST_LENGTH;
        registers.ring(number, channel);
    }
}

impl Device {
    /// The address of one of its pages.
    fn page(&self, number: u64) -> u64 {
        self.pages + number * PAGE_SIZE
    }

    /// Where its reports begin.
    fn reports(&self) -> u64 {
        self.page(device_page::DESCRIPTION) + REPORTS_START
    }
}

impl Keys {
    /// Adds one empty report at the end of the list.
    fn hand_over_one(&mut self, reports: u64) {
        let address = report_address(reports, self.list.next());
        self.list.add(Entry::report(address, self.room));
    }
}

/// Where the report is that belongs to a place in the list. As long as only [`REPORT_COUNT`] are
/// waiting, no two of them share one.
fn report_address(reports: u64, place: usize) -> u64 {
    reports + (place % REPORT_COUNT * usize::from(REPORT_ROOM)) as u64
}
