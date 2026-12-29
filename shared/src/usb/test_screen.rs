//! The one screen of the USB test copy: everything minos found on USB, for a photo.
//!
//! Its words and places are laid down in the project's design. Each row has a fixed place and
//! nothing scrolls. The screen is made of the findings each time anything in them has changed, but
//! only the letters that differ are drawn, so nothing flickers.

use core::fmt::{self, Display, Formatter};

use super::findings::{
    ControllerFinding, ControllerResult, DeviceFinding, DeviceResult, Findings, KeyboardFinding,
    Understood,
};
use super::{ControllerState, GuardResult, PortNumber, PortSet, Speed, Step};
use crate::key_decoding::Key;
use crate::text_screen::{FixedRow, Ink, TextScreen};

/// The columns of the upper part, counted from the text column: the rows about the PC.
mod upper {
    /// What the row is about comes first; then what is known.
    pub const VALUE: u32 = 13;
    /// The numbers of a controller, or the state of a guard.
    pub const NUMBERS: u32 = 22;
    /// How far it came.
    pub const RESULT: u32 = 33;
}

/// The columns of the table of devices.
mod devices {
    /// The device's numbers. In a second row, what else there is to say.
    pub const NUMBERS: u32 = 9;
    /// How fast it talks.
    pub const SPEED: u32 = 20;
    /// The kinds of its parts.
    pub const KINDS: u32 = 26;
    /// How far it came.
    pub const RESULT: u32 = 46;
}

/// The longest name of a port that stands in the same row as what follows. One cell stays empty.
const LONGEST_NAME: u32 = devices::NUMBERS - 1;
const _: () = assert!(devices::NUMBERS == keyboards::TIMES);

/// The columns of the table of keyboards.
mod keyboards {
    /// How often data came.
    pub const TIMES: u32 = 9;
    /// The numbers of the last key.
    pub const NUMBERS: u32 = 20;
    /// What minos understood.
    pub const UNDERSTOOD: u32 = 49;
}

/// The three rows at the end and the empty one above them. Their place is kept free from the start,
/// so that no other row moves when they come.
const LAST_ROWS: u32 = 4;

/// What the screen shows, as far as the findings do not tell it.
#[derive(Debug)]
pub(super) struct Drawn {
    /// The step that stands behind `Now`.
    step: Option<Step>,
    /// What the last rows say, once they are there.
    end: Option<End>,
}

/// What the last rows say. It stays as it was when minos had finished.
#[derive(Clone, Copy, Debug)]
struct End {
    /// How many USB keyboards were ready.
    usb_keyboards: usize,
    /// Whether there was any keyboard, so that pressing a key makes sense.
    has_keyboard: bool,
}

impl Drawn {
    /// Nothing yet.
    pub(super) const NOTHING: Drawn = Drawn {
        step: None,
        end: None,
    };

    /// Draws what has changed. `step` is what minos is trying now.
    pub(super) fn draw(
        &mut self,
        screen: &mut TextScreen,
        findings: &mut Findings,
        step: Option<Step>,
    ) {
        if !findings.has_changed && self.step == step {
            return;
        }
        findings.has_changed = false;
        self.step = step;
        if findings.is_finished() && self.end.is_none() {
            let usb_keyboards = findings.ready_keyboards();
            self.end = Some(End {
                usb_keyboards,
                has_keyboard: usb_keyboards > 0 || findings.ps2.keyboard.is_some(),
            });
        }

        let mut page = Page {
            screen,
            next_row: 0,
        };
        page.title();
        page.now(step, findings.is_finished());
        page.controllers(findings);
        page.guards(findings);
        page.ps2(findings);
        let is_all_tried = findings.is_finished()
            || step.is_some_and(|step| step.subject == super::StepSubject::AllPorts);
        page.devices(findings, is_all_tried);
        page.keyboards(findings);
        page.end(self.end);
    }
}

/// The screen, being written from top to bottom.
struct Page<'a> {
    /// The screen.
    screen: &'a mut TextScreen,
    /// The row that is written next.
    next_row: u32,
}

impl Page<'_> {
    /// Begins the next row.
    fn row(&mut self) -> FixedRow<'_> {
        self.marked_row(false)
    }

    /// Begins the next row, with a `>` before it if something failed there or is being tried.
    fn marked_row(&mut self, is_marked: bool) -> FixedRow<'_> {
        self.next_row += 1;
        self.screen.row(self.next_row - 1, is_marked)
    }

    /// Leaves the next row empty.
    fn blank_row(&mut self) {
        self.row();
    }

    /// How many rows are left.
    fn rows_left(&self) -> u32 {
        self.screen.row_count().saturating_sub(self.next_row)
    }

    /// Which copy of minos this is.
    fn title(&mut self) {
        self.row()
            .put(Ink::Typed, "minos")
            .put(Ink::Text, " USB test copy");
        self.blank_row();
    }

    /// The step being tried. It is written before the step is, so if the PC stops there, it is the
    /// last thing on the screen.
    fn now(&mut self, step: Option<Step>, is_finished: bool) {
        let mut row = self.marked_row(step.is_some());
        row.put(Ink::Quiet, "Now").at(upper::VALUE);
        if let Some(step) = step {
            row.put(Ink::Mark, step);
        } else if is_finished {
            row.put(Ink::Text, "Finished");
        }
        drop(row);
        self.blank_row();
    }

    /// The USB controllers.
    fn controllers(&mut self, findings: &Findings) {
        let mut has_usb_3 = false;
        for (number, finding) in findings.controllers() {
            has_usb_3 |= finding.facts.is_usb_3;
            self.controller(number, finding);
        }
        if !has_usb_3 {
            self.row()
                .put(Ink::Text, "This PC has no USB 3 controller.");
        }
    }

    /// One controller.
    fn controller(&mut self, number: u8, finding: &ControllerFinding) {
        let ControllerFinding {
            facts,
            result,
            used_before,
            used_after,
            raw_state,
        } = finding;
        let has_failed = matches!(result, ControllerResult::Failed(_));
        let mut row = self.marked_row(has_failed);
        row.put(Ink::Quiet, format_args!("Controller {number}"))
            .at(upper::VALUE)
            .put(Ink::Text, facts.place)
            .at(upper::NUMBERS)
            .put(Ink::Text, Numbers(facts.maker, facts.device))
            .at(upper::RESULT);
        match result {
            _ if !facts.is_usb_3 => {
                row.put(Ink::Text, "A kind minos does not use");
            }
            ControllerResult::None => {}
            ControllerResult::Ready { port_count } => {
                row.put(Ink::Text, format_args!("Ready, {port_count} ports"));
            }
            ControllerResult::Failed(_) => {
                row.put(Ink::Mark, "Failed");
            }
        }
        drop(row);

        match result {
            ControllerResult::None => {}
            ControllerResult::Ready { .. } => self.ports_in_use(*used_before, *used_after),
            ControllerResult::Failed(failure) => {
                let (step, reason) = (failure.step, failure.reason.words());
                self.row()
                    .at(upper::VALUE)
                    .put(Ink::Mark, format_args!("{step}: {reason}."));
            }
        }
        if let Some(state) = raw_state {
            let ControllerState {
                command,
                status,
                pci_command,
                pci_status,
                ..
            } = state;
            self.row().at(upper::VALUE).put(
                Ink::Text,
                format_args!(
                    "command {command:08x}, status {status:08x}, \
                     PCI {pci_command:04x} {pci_status:04x}"
                ),
            );
        }
    }

    /// The ports with something plugged in, before the controller's reset and since. A long list
    /// goes on in further rows.
    fn ports_in_use(&mut self, before: PortSet, after: PortSet) {
        let mut words = port_words("In use before:", before)
            .chain(port_words("After:", after))
            .peekable();
        while words.peek().is_some() {
            let width = self.screen.text_width();
            let mut row = self.row();
            let mut column = upper::VALUE;
            row.at(column);
            while let Some(word) = words.next_if(|word| column + word.length() <= width) {
                // One cell stays empty between two words.
                column += word.length() + 1;
                row.put(Ink::Text, word).at(column);
            }
            // On no screen is a row too narrow for a single word, but if it were, this would never
            // end.
            if column == upper::VALUE {
                return;
            }
        }
    }

    /// The memory guards, once they are known.
    fn guards(&mut self, findings: &Findings) {
        /// How many guards are shown whatever they guard.
        const MOST_SHOWN: usize = 2;
        const LABEL: &str = "Memory guard";

        let count = findings.guards().count();
        let not_looked_at = findings.guards_left_out;
        if count + not_looked_at == 0 {
            let mut row = self.row();
            row.put(Ink::Quiet, LABEL).at(upper::VALUE);
            if findings.are_guards_known {
                row.put(Ink::Text, "This PC has none");
            }
            return;
        }

        let shows_all = count <= MOST_SHOWN;
        let is_for_usb =
            |result| !matches!(result, GuardResult::GraphicsOnly | GuardResult::NotForUsb);
        let mut label = LABEL;
        let mut not_for_usb = 0;
        for guard in findings.guards() {
            if !shows_all && !is_for_usb(guard.result) {
                not_for_usb += 1;
                continue;
            }
            let (ink, words) = match guard.result {
                GuardResult::AboutToBeSwitchedOff => (Ink::Text, ""),
                GuardResult::Off => (Ink::Text, "Off"),
                GuardResult::SwitchedOff => (Ink::Text, "Was on, switched off"),
                GuardResult::StillOn(_) => (Ink::Mark, "On, could not be switched off"),
                GuardResult::GraphicsOnly => (Ink::Text, "Graphics only, left alone"),
                GuardResult::NotForUsb => (Ink::Text, "Not for USB, left alone"),
            };
            self.marked_row(ink == Ink::Mark)
                .put(Ink::Quiet, core::mem::take(&mut label))
                .at(upper::VALUE)
                .put(Ink::Text, format_args!("{:08x}", guard.address))
                .at(upper::NUMBERS)
                .put(Ink::Text, guard.before)
                .at(upper::RESULT)
                .put(ink, words);
            if let GuardResult::StillOn(after) = guard.result {
                self.row()
                    .at(upper::VALUE)
                    .put(Ink::Text, format_args!("now {after}"));
            }
        }
        if not_for_usb > 0 {
            let is = if not_for_usb == 1 { "is" } else { "are" };
            self.row()
                .put(Ink::Quiet, core::mem::take(&mut label))
                .at(upper::VALUE)
                .put(
                    Ink::Text,
                    format_args!("{not_for_usb} more {is} not for USB."),
                );
        }
        // Nothing is known about these, not even whether a USB controller stands behind one.
        if not_looked_at > 0 {
            let was = if not_looked_at == 1 { "was" } else { "were" };
            let more = if count == 0 { "" } else { " more" };
            self.row().put(Ink::Quiet, label).at(upper::VALUE).put(
                Ink::Text,
                format_args!("{not_looked_at}{more} {was} not looked at."),
            );
        }
    }

    /// Whether the PS/2 keyboard answers.
    fn ps2(&mut self, findings: &Findings) {
        let mut row = self.row();
        row.put(Ink::Quiet, "PS/2").at(upper::VALUE);
        if findings.ps2.keyboard.is_some() {
            row.put(Ink::Text, "Answers");
        } else if findings.is_finished() {
            row.put(Ink::Text, "Does not answer");
        }
    }

    /// The table of devices. Without a controller that runs there is none.
    fn devices(&mut self, findings: &Findings, is_all_tried: bool) {
        let has_ready_controller = findings
            .controllers()
            .any(|(_, one)| matches!(one.result, ControllerResult::Ready { .. }));
        if !has_ready_controller {
            return;
        }
        self.blank_row();
        self.row()
            .put(Ink::Quiet, "Port")
            .at(devices::NUMBERS)
            .put(Ink::Quiet, "Device")
            .at(devices::SPEED)
            .put(Ink::Quiet, "Speed")
            .at(devices::KINDS)
            .put(Ink::Quiet, "Kinds")
            .at(devices::RESULT)
            .put(Ink::Quiet, "Result");
        if findings.devices().next().is_none() {
            if is_all_tried {
                self.row().put(Ink::Text, "Nothing is plugged into USB.");
            }
            return;
        }

        let room = self
            .rows_left()
            .saturating_sub(keyboard_table_rows(findings) + LAST_ROWS);
        let choice = Choice::new(findings, room);
        for device in findings.devices() {
            if choice.shows(device) {
                self.device(device, findings.is_finished());
            }
        }
        match choice.left_out {
            0 => {}
            1 => {
                self.row().put(Ink::Quiet, "1 more device is left out.");
            }
            count => {
                self.row().put(
                    Ink::Quiet,
                    format_args!("{count} more devices are left out."),
                );
            }
        }
    }

    /// Writes the name of a port into a row of its own, if it is too long to stand in the one that is
    /// written next. Gives what stands there.
    fn long_name(&mut self, ink: Ink, name: Option<PortNumber>, is_marked: bool) -> bool {
        let long = name.filter(|name| length(name) > LONGEST_NAME);
        if let Some(name) = long {
            self.marked_row(is_marked).put(ink, name);
        }
        long.is_some()
    }

    /// One device.
    fn device(&mut self, device: &DeviceFinding, is_finished: bool) {
        let failure = match device.result {
            DeviceResult::Failed { failure, .. } => Some(failure),
            _ => None,
        };
        let late = if device.is_late { ", late" } else { "" };
        let mut kinds = device.kinds.as_slice();

        let is_marked = failure.is_some();
        let has_own_row = self.long_name(Ink::Text, Some(device.port), is_marked);
        let mut row = self.marked_row(is_marked && !has_own_row);
        if !has_own_row {
            row.put(Ink::Text, device.port);
        }
        row.at(devices::NUMBERS);
        if let Some((maker, number)) = device.numbers {
            row.put(Ink::Text, Numbers(maker, number));
        }
        row.at(devices::SPEED)
            .put(Ink::Text, device.speed.map_or("", speed_in_words))
            .at(devices::KINDS)
            .put(Ink::Text, KindsInOneRow(take_kinds_for_one_row(&mut kinds)))
            .at(devices::RESULT);
        match device.result {
            DeviceResult::None if is_finished => row.put(Ink::Text, "Not reached in time"),
            DeviceResult::None => &mut row,
            DeviceResult::Ready => row.put(Ink::Text, format_args!("Ready as a keyboard{late}")),
            DeviceResult::NoKeyboard => row.put(Ink::Text, format_args!("No keyboard{late}")),
            DeviceResult::MayBeKeyboard => {
                row.put(Ink::Text, format_args!("May be a keyboard{late}"))
            }
            DeviceResult::Hub { port_count } => {
                let ports = if port_count == 1 { "port" } else { "ports" };
                row.put(
                    Ink::Text,
                    format_args!("A hub with {port_count} {ports}{late}"),
                )
            }
            DeviceResult::Failed { failure, port } => {
                row.put(Ink::Mark, "Failed");
                if let Some(code) = failure.code {
                    row.put(Ink::Mark, format_args!(" {code}"));
                }
                row.put(Ink::Mark, format_args!(", port {:08x}", port.0))
            }
        };
        drop(row);

        while !kinds.is_empty() {
            let in_this_row = take_kinds_for_one_row(&mut kinds);
            self.row()
                .at(devices::KINDS)
                .put(Ink::Text, KindsInOneRow(in_this_row));
        }
        if let Some(failure) = failure {
            let (step, reason) = (failure.step, failure.reason.words());
            self.row()
                .at(devices::NUMBERS)
                .put(Ink::Mark, format_args!("{step}: {reason}{late}."));
        } else if device.result == DeviceResult::MayBeKeyboard {
            self.row().at(devices::NUMBERS).put(
                Ink::Text,
                "It does not offer the simple form of data that minos reads.",
            );
        }
    }

    /// The table of keyboards: the PS/2 one first, then every USB one that was ready.
    fn keyboards(&mut self, findings: &Findings) {
        self.blank_row();
        self.row()
            .put(Ink::Quiet, "Keyboard")
            .at(keyboards::TIMES)
            .put(Ink::Quiet, "Data came")
            .at(keyboards::NUMBERS)
            .put(Ink::Quiet, "Last numbers")
            .at(keyboards::UNDERSTOOD)
            .put(Ink::Quiet, "minos understood");
        if let Some(keyboard) = &findings.ps2.keyboard {
            self.keyboard(None, keyboard);
        }
        for device in findings.devices() {
            if let Some(keyboard) = &device.keyboard
                && self.rows_left() >= LAST_ROWS + name_rows(device.port)
            {
                self.keyboard(Some(device.port), keyboard);
            }
        }
        if keyboard_rows(findings) == 0 {
            let words = if findings.is_finished() {
                "No keyboard is ready."
            } else {
                ""
            };
            self.row().put(Ink::Text, words);
        }
    }

    /// What came from one keyboard. The one without a port is the PS/2 one.
    fn keyboard(&mut self, port: Option<PortNumber>, keyboard: &KeyboardFinding) {
        let KeyboardFinding {
            times,
            understood,
            failure,
            ..
        } = keyboard;
        let is_marked = failure.is_some();
        let has_own_row = self.long_name(Ink::Typed, port, is_marked);
        let mut row = self.marked_row(is_marked && !has_own_row);
        match port {
            None => _ = row.put(Ink::Typed, "PS/2"),
            Some(_) if has_own_row => {}
            Some(port) => _ = row.put(Ink::Typed, port),
        }
        row.at(keyboards::TIMES);
        if *times == 0 && failure.is_none() {
            row.put(Ink::Text, "no key data has arrived yet");
            return;
        }
        let unit = if *times == 1 { "time" } else { "times" };
        row.put(Ink::Typed, format_args!("{times} {unit}"))
            .at(keyboards::NUMBERS);
        if let Some(reason) = failure {
            row.put(
                Ink::Mark,
                format_args!("Reading failed: {}.", reason.words()),
            );
        } else {
            row.put(Ink::Typed, LastNumbers(keyboard))
                .at(keyboards::UNDERSTOOD)
                .put(Ink::Typed, understood);
        }
    }

    /// The last rows, once minos has finished, and nothing on all others.
    fn end(&mut self, end: Option<End>) {
        self.blank_row();
        if let Some(End {
            usb_keyboards,
            has_keyboard,
        }) = end
        {
            self.row().put(
                Ink::Text,
                format_args!("minos has finished looking. USB keyboards ready: {usb_keyboards}."),
            );
            if has_keyboard {
                self.row()
                    .put(Ink::Text, "Photograph this screen, press the ")
                    .put(Ink::Typed, "A")
                    .put(Ink::Text, " key 3 times, photograph it again.");
            } else {
                self.row().put(Ink::Text, "Photograph this screen.");
            }
            self.row().put(
                Ink::Text,
                "To switch this PC off, hold the power button until it goes dark.",
            );
        }
        while self.rows_left() > 0 {
            self.blank_row();
        }
    }
}

/// How many rows the keyboards in the lower table take.
fn keyboard_rows(findings: &Findings) -> u32 {
    let usb: u32 = findings
        .devices()
        .filter(|device| device.keyboard.is_some())
        .map(|device| name_rows(device.port))
        .sum();
    u32::from(findings.ps2.keyboard.is_some()) + usb
}

/// How many rows the name of a port takes, with whatever stands beside or under it: 1, or 2 if it is
/// long.
fn name_rows(port: PortNumber) -> u32 {
    1 + u32::from(length(port) > LONGEST_NAME)
}

/// How many rows that table takes, with the empty one above it and its heads.
fn keyboard_table_rows(findings: &Findings) -> u32 {
    2 + keyboard_rows(findings).max(1)
}

/// How many rows a device takes.
fn rows_of(device: &DeviceFinding) -> u32 {
    let mut kinds = device.kinds.as_slice();
    let mut rows = name_rows(device.port);
    take_kinds_for_one_row(&mut kinds);
    while !kinds.is_empty() {
        take_kinds_for_one_row(&mut kinds);
        rows += 1;
    }
    let has_words_below = matches!(
        device.result,
        DeviceResult::Failed { .. } | DeviceResult::MayBeKeyboard
    );
    rows + u32::from(has_words_below)
}

/// Which devices are shown when there is not room for all.
struct Choice {
    /// For each rank, the first port whose device is left out: that one and all after it.
    cuts: [Option<PortNumber>; Choice::RANKS],
    /// How many are left out.
    left_out: usize,
}

impl Choice {
    /// How many ranks there are.
    const RANKS: usize = 6;

    /// What makes room first has the lowest rank. Failures and keyboards go last.
    fn rank(device: &DeviceFinding) -> usize {
        match device.result {
            DeviceResult::NoKeyboard => 0,
            DeviceResult::None => 1,
            DeviceResult::Hub { .. } => 2,
            DeviceResult::MayBeKeyboard => 3,
            DeviceResult::Failed { .. } => 4,
            DeviceResult::Ready => 5,
        }
    }

    /// Leaves out as few as it takes to fit all others, and the row that counts them, into `room`.
    fn new(findings: &Findings, room: u32) -> Choice {
        let mut choice = Choice {
            cuts: [None; Choice::RANKS],
            left_out: 0,
        };
        let mut rows: u32 = findings.devices().map(rows_of).sum();
        while rows + u32::from(choice.left_out > 0) > room {
            let shown = findings.devices().filter(|device| choice.shows(device));
            // Of the lowest rank that is still shown, the last one.
            let Some(device) =
                shown.min_by_key(|device| (Choice::rank(device), core::cmp::Reverse(device.port)))
            else {
                break;
            };
            choice.cuts[Choice::rank(device)] = Some(device.port);
            choice.left_out += 1;
            rows -= rows_of(device);
        }
        choice
    }

    /// Whether a device is shown.
    fn shows(&self, device: &DeviceFinding) -> bool {
        self.cuts[Choice::rank(device)].is_none_or(|cut| device.port < cut)
    }
}

/// How fast a device talks.
fn speed_in_words(speed: Speed) -> &'static str {
    match speed {
        Speed::Low => "low",
        Speed::Full => "full",
        Speed::High => "high",
        Speed::Super => "super",
    }
}

/// How many letters some text has.
fn length(words: impl Display) -> u32 {
    let mut length = 0;
    crate::text_screen::write_each(words, |_| length += 1);
    length
}

/// Takes as many kinds from the front of a list as fit side by side into their column.
fn take_kinds_for_one_row<'a>(kinds: &mut &'a [[u8; 3]]) -> &'a [[u8; 3]] {
    // One cell stays empty before the next column.
    const WIDTH: u32 = devices::RESULT - devices::KINDS - 1;
    let mut count = kinds.len();
    while count > 1 && length(KindsInOneRow(&kinds[..count])) > WIDTH {
        count -= 1;
    }
    let (taken, rest) = kinds.split_at(count);
    *kinds = rest;
    taken
}

/// Kinds of parts side by side, such as `3.1.1 3.0.0`.
struct KindsInOneRow<'a>(&'a [[u8; 3]]);

impl Display for KindsInOneRow<'_> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        for (place, [class, subclass, protocol]) in self.0.iter().enumerate() {
            let gap = if place == 0 { "" } else { " " };
            write!(formatter, "{gap}{class}.{subclass}.{protocol}")?;
        }
        Ok(())
    }
}

/// The maker's number and the maker's number for the device, as Linux writes them: `048d:c106`.
struct Numbers(u16, u16);

impl Display for Numbers {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:04x}:{:04x}", self.0, self.1)
    }
}

/// The words of a list of ports, with its heading.
fn port_words(heading: &'static str, ports: PortSet) -> impl Iterator<Item = PortWord> {
    let last = ports.iter().last();
    let none = last.is_none().then_some(PortWord::Text("none."));
    let words = ports.iter().map(move |port| PortWord::Port {
        port,
        is_last: Some(port) == last,
    });
    [PortWord::Text(heading)]
        .into_iter()
        .chain(words)
        .chain(none)
}

/// A word of the row that lists the ports in use.
enum PortWord {
    /// A word as it is.
    Text(&'static str),
    /// A port.
    Port {
        /// Its number.
        port: u8,
        /// Whether it ends its list.
        is_last: bool,
    },
}

impl PortWord {
    /// How many letters it has.
    fn length(&self) -> u32 {
        length(self)
    }
}

impl Display for PortWord {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        match self {
            PortWord::Text(words) => formatter.write_str(words),
            PortWord::Port { port, is_last } => {
                write!(formatter, "{port}{}", if *is_last { "." } else { "" })
            }
        }
    }
}

/// The numbers of the last key pressed: the first eight, and how many more came with them.
struct LastNumbers<'a>(&'a KeyboardFinding);

impl Display for LastNumbers<'_> {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        let KeyboardFinding {
            numbers,
            number_count,
            ..
        } = self.0;
        for (place, number) in numbers.iter().take(*number_count).enumerate() {
            let gap = if place == 0 { "" } else { " " };
            write!(formatter, "{gap}{number:02x}")?;
        }
        match number_count.checked_sub(numbers.len()) {
            None | Some(0) => Ok(()),
            Some(more) => write!(formatter, " +{more}"),
        }
    }
}

impl Display for Understood {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Understood::Nothing => "nothing",
            Understood::Changes(name) => name,
            Understood::Key(key) => match key {
                Key::Character(' ') => "Space",
                Key::Character(character) => return write!(formatter, "{character}"),
                Key::Enter => "Enter",
                Key::Backspace => "Backspace",
                Key::Up => "Up",
                Key::Down => "Down",
            },
        })
    }
}
