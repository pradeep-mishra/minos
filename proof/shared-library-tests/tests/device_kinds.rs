//! The words for the kinds of devices, and what is said when there are none.

use shared::device_kinds::DeviceKind;

#[test]
fn kinds_become_the_words_in_the_chosen_pictures() {
    for (class, subclass, words) in [
        (0x01, 0x08, "Storage, NVMe"),
        (0x03, 0x00, "Display, VGA"),
        (0x04, 0x03, "Audio device"),
        (0x05, 0x00, "Memory, RAM"),
        (0x06, 0x00, "Host bridge"),
        (0x06, 0x01, "ISA bridge"),
        (0x06, 0x04, "PCI bridge"),
        (0x0c, 0x03, "USB controller"),
        (0x0c, 0x05, "SMBus controller"),
        (0x0c, 0x80, "Serial bus controller"),
        (0x11, 0x80, "Signal processing controller"),
        (0xff, 0x00, "Unknown kind (class ff)"),
        (0x00, 0x02, "Unknown kind (class 00)"),
    ] {
        assert_eq!(DeviceKind { class, subclass }.to_string(), words);
    }
}

#[test]
fn every_kind_has_words_that_fit_the_smallest_screen() {
    /// Text columns at 640x480, less those that stand left of the kind.
    const ROOM: usize = 71 - 25;
    for class in 0..=u8::MAX {
        for subclass in 0..=u8::MAX {
            let words = DeviceKind { class, subclass }.to_string();
            assert!((1..=ROOM).contains(&words.len()), "{words}");
        }
    }
}
