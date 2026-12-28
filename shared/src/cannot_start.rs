//! The words for every reason why minos cannot start, and the screen that shows them. The
//! bootloader uses it; it is here so that the look can also be checked on the Mac.

use crate::kernel_file::KernelFileProblem;
use crate::light_screen::LightScreen;
use crate::picture::Picture;

/// Why there is no prompt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CannotStart {
    /// The image has no kernel file.
    KernelMissing,
    /// The kernel file ends too early.
    KernelCutShort,
    /// The kernel file cannot be read, or is no kernel file minos can use.
    KernelDamaged,
    /// The firmware has no memory left to give.
    TooLittleMemory,
    /// There is no screen to draw on. Only this one is said in the firmware's own text.
    NoScreen,
    /// The firmware refused any other request.
    FirmwareRefused,
}

impl From<KernelFileProblem> for CannotStart {
    fn from(problem: KernelFileProblem) -> CannotStart {
        match problem {
            KernelFileProblem::CutShort => CannotStart::KernelCutShort,
            KernelFileProblem::Damaged => CannotStart::KernelDamaged,
        }
    }
}

impl CannotStart {
    /// The first line of every such message.
    pub const TITLE: &'static str = "minos cannot start.";

    /// What went wrong, in one sentence.
    pub fn reason(self) -> &'static str {
        match self {
            CannotStart::KernelMissing => "The kernel file is missing from the minos image.",
            CannotStart::KernelCutShort => "The kernel file in the minos image is cut short.",
            CannotStart::KernelDamaged => "The kernel file in the minos image is damaged.",
            CannotStart::TooLittleMemory => "This PC does not have enough memory for minos.",
            CannotStart::NoScreen => "minos found no screen it can draw on.",
            CannotStart::FirmwareRefused => "This PC's firmware did not let minos start.",
        }
    }

    /// What the person can do about it, one line each.
    pub fn what_to_do(self) -> &'static [&'static str] {
        match self {
            CannotStart::KernelMissing
            | CannotStart::KernelCutShort
            | CannotStart::KernelDamaged => &[
                "Build the image again, then start from it.",
                "On a USB stick, write the new image to the stick first.",
            ],
            CannotStart::TooLittleMemory => &["Start minos on a PC with more memory."],
            CannotStart::NoScreen => &["Start minos on another PC."],
            CannotStart::FirmwareRefused => &["Switch this PC off and on again."],
        }
    }

    /// Takes the screen over and shows the whole message on the light ground.
    pub fn show(self, picture: Picture) {
        let mut screen = LightScreen::take_over(picture);
        screen.title(CannotStart::TITLE);
        screen.blank_row();
        screen.line(self.reason());
        screen.blank_row();
        for advice in self.what_to_do() {
            screen.line(advice);
        }
    }
}
