//! What minos and a USB controller write for each other, number by number. The expected numbers are
//! worked out from the tables of the standard ("xHCI 1.2"), not taken from minos. Real controllers
//! use many of them where the emulator looks away.

use shared::usb::entries::{
    DEVICE_ITSELF, Data, Entry, Event, HubsBetween, KeyChannel, PARTS_OF_HUB, PARTS_OF_NEW_DEVICE,
    PARTS_TO_CORRECT, PortState, Translator, bytes_that_came, code, context_size,
    control_channel_context, device_context, device_context_with, hub_context, news_piece,
    parts_to_open, place_in_input, speed_number, working_page_count,
};
use shared::usb::{Speed, request_to_forget};

/// An address that needs both halves.
const FAR_ADDRESS: u64 = 0x0000_0001_2345_6780;

/// The key channel of a keyboard at 12 Mb/s with ordinary messages of 8 bytes.
const KEY_CHANNEL: KeyChannel = KeyChannel {
    channel: 0x81,
    size: 8,
    burst: 0,
    interval: 10,
    speed: Speed::Full,
};

// Ports: 5.4.8.

/// A keyboard at 12 Mb/s on a port that is on, with power, and with news of all seven kinds.
const BUSY_PORT: PortState = PortState(1 << 0 | 1 << 1 | 1 << 9 | 1 << 10 | 0b111_1111 << 17);
/// The bit that switches a port off when it is written as 1.
const SWITCH_OFF: u32 = 1 << 1;
/// Bits that begin something when they are written as 1: a reset, writing the state of the
/// connection, and a warm reset.
const BEGIN_SOMETHING: u32 = 1 << 4 | 1 << 16 | 1 << 31;

#[test]
fn a_ports_state_is_read_bit_by_bit() {
    let empty = PortState(0x2a0);
    assert!(!empty.has_device() && !empty.is_on() && empty.has_power());
    assert_eq!(empty.speed(), None);
    let keyboard = PortState(0x0022_0603);
    assert!(keyboard.has_device() && keyboard.is_on());
    assert!(keyboard.has_device_news() && keyboard.has_reset_news());
    assert!(!keyboard.is_being_reset());
    assert!(PortState(0x0000_0671).is_being_reset());
    // Table 7-13: 1 is full, 2 low, 3 high and 4 super speed; the ones above are faster still.
    let speeds = [1, 2, 3, 4, 5].map(|number| PortState(number << 10).speed());
    let expected = [
        Speed::Full,
        Speed::Low,
        Speed::High,
        Speed::Super,
        Speed::Super,
    ];
    assert_eq!(speeds, expected.map(Some));
}

#[test]
fn a_speed_is_told_by_its_number() {
    let numbers =
        [Speed::Full, Speed::Low, Speed::High].map(|speed| speed_number(speed, BUSY_PORT));
    assert_eq!(numbers, [1, 2, 3]);
    // Above, the port's own number counts: 5 is twice as fast as 4.
    assert_eq!(speed_number(Speed::Super, PortState(5 << 10)), 5);
}

#[test]
fn no_write_to_a_port_switches_it_off_or_begins_something_else() {
    let cleared = BUSY_PORT.to_clear_news();
    assert_eq!(cleared & (SWITCH_OFF | BEGIN_SOMETHING), 0);
    let reset = BUSY_PORT.to_reset(false);
    assert_eq!(reset & (SWITCH_OFF | BEGIN_SOMETHING), 1 << 4);
    let warm_reset = BUSY_PORT.to_reset(true);
    assert_eq!(warm_reset & (SWITCH_OFF | BEGIN_SOMETHING), 1 << 31);
    let power = PortState(0).to_switch_power_on();
    assert_eq!(power, 1 << 9);
    for write in [cleared, reset, warm_reset] {
        assert_ne!(write & 1 << 9, 0, "the power goes off");
    }
}

#[test]
fn all_seven_kinds_of_news_are_cleared_together_and_none_by_a_reset() {
    let news = 0b111_1111 << 17;
    assert_eq!(BUSY_PORT.to_clear_news() & news, news);
    assert_eq!(BUSY_PORT.to_reset(false) & news, 0);
    assert_eq!(BUSY_PORT.to_reset(true) & news, 0);
}

#[test]
fn news_from_before_is_not_lost_when_a_port_is_read_again() {
    let before = PortState(1 << 17 | 1 << 21);
    let after = PortState(0x603).with_news_of(before);
    assert!(after.has_device_news() && after.has_reset_news() && after.is_on());
}

// What a controller says about itself: 5.3.4 and 5.3.6.

#[test]
fn the_number_of_working_pages_is_put_together_from_its_two_halves() {
    assert_eq!(working_page_count(0), 0);
    assert_eq!(
        working_page_count(31 << 27),
        31,
        "the lower half stands higher"
    );
    assert_eq!(working_page_count(1 << 21), 32);
    assert_eq!(working_page_count(0b11111 << 27 | 0b11111 << 21), 1023);
    // A controller of the Legion's kind fills both: 2 below and 1 above.
    assert_eq!(working_page_count(0x1420_0054), 34);
    // The bit between them says something else.
    assert_eq!(working_page_count(1 << 26 | 0xf), 0);
}

#[test]
fn large_descriptions_are_told_from_small_ones() {
    assert_eq!(context_size(0x0100_0001), 32);
    assert_eq!(context_size(0x0100_0005), 64);
}

// Questions to a device: 6.4.1.2.

/// "Give me 18 bytes about yourself."
const ASKS: [u8; 8] = [0x80, 6, 0, 1, 0, 0, 18, 0];

#[test]
fn a_request_says_which_way_its_data_goes() {
    let kinds = [Data::In(18), Data::Out(1), Data::None].map(|data| {
        let Entry([_, _, _, last]) = Entry::request(ASKS, data);
        last >> 16
    });
    assert_eq!(kinds, [3, 2, 0]);
}

#[test]
fn a_question_with_an_answer() {
    let data = Data::In(18);
    // The request stands in the entry itself (bit 6) and has 8 bytes.
    let request = Entry([0x0100_0680, 0x0012_0000, 8, 3 << 16 | 2 << 10 | 1 << 6]);
    assert_eq!(Entry::request(ASKS, data), request);
    // Kind 3, comes in (bit 16), and too few bytes are told (bit 2).
    let answer = Entry([0x2345_6780, 1, 18, 1 << 16 | 3 << 10 | 1 << 2]);
    assert_eq!(Entry::data(FAR_ADDRESS, data), Some(answer));
    // Kind 4, told when it is over (bit 5), goes the other way.
    assert_eq!(Entry::understood(data), Entry([0, 0, 0, 4 << 10 | 1 << 5]));
}

#[test]
fn an_order_to_a_device_with_and_without_a_byte() {
    let byte = Entry([0x2345_6780, 1, 1, 3 << 10]);
    assert_eq!(Entry::data(FAR_ADDRESS, Data::Out(1)), Some(byte));
    assert_eq!(Entry::data(FAR_ADDRESS, Data::None), None);
    // Without data, and after data that went out, "understood" comes from the device (table 4-7).
    let understood = Entry([0, 0, 0, 1 << 16 | 4 << 10 | 1 << 5]);
    assert_eq!(Entry::understood(Data::Out(1)), understood);
    assert_eq!(Entry::understood(Data::None), understood);
}

// Orders to the controller: 6.4.3, and the numbers of table 6-91.

#[test]
fn each_order_has_its_number_and_names_its_device() {
    let number = |Entry([_, _, _, last])| last >> 10 & 0x3f;
    let device = |Entry([_, _, _, last])| last >> 24;
    let orders = [
        (Entry::device_number_back(7), 10),
        (Entry::give_address(FAR_ADDRESS, 7), 11),
        (Entry::open_channel(FAR_ADDRESS, 7), 12),
        (Entry::correct(FAR_ADDRESS, 7), 13),
        (Entry::end_halt(7, 3), 14),
        (Entry::stop_channel(7, 3), 15),
        (Entry::read_on_from(FAR_ADDRESS, 1, 7, 3), 16),
    ];
    for (order, expected) in orders {
        assert_eq!((number(order), device(order)), (expected, 7));
        let Entry([.., last]) = order;
        assert_eq!(last & 1, 0, "whoever writes the entry adds the turn bit");
    }
    assert_eq!(Entry::new_device_number(0), Entry([0, 0, 0, 9 << 10]));
    assert_eq!(
        Entry::new_device_number(5),
        Entry([0, 0, 0, 5 << 16 | 9 << 10])
    );
}

#[test]
fn orders_about_a_channel_name_it() {
    for Entry([.., last]) in [
        Entry::end_halt(7, 3),
        Entry::stop_channel(7, 3),
        Entry::read_on_from(FAR_ADDRESS, 1, 7, 3),
    ] {
        assert_eq!(last >> 16 & 0x1f, 3);
    }
}

#[test]
fn reading_on_starts_at_the_new_place_with_its_turn_bit() {
    let Entry([low, high, ..]) = Entry::read_on_from(FAR_ADDRESS, 1, 7, 3);
    assert_eq!([low, high], [0x2345_6781, 1]);
}

#[test]
fn the_end_of_a_list_leads_back_and_turns() {
    let link = Entry([0x2345_6780, 1, 0, 6 << 10 | 1 << 1]);
    assert_eq!(Entry::link(FAR_ADDRESS), link);
}

#[test]
fn an_empty_report_is_told_full_or_not() {
    let report = Entry([0x2345_6780, 1, 64, 1 << 10 | 1 << 5 | 1 << 2]);
    assert_eq!(Entry::report(FAR_ADDRESS, 64), report);
}

// The key channel: 6.2.3, and 6.2.3.6 with table 6-12 for the time.

#[test]
fn a_key_channel_counts_by_its_number_and_direction() {
    let number = |channel| {
        KeyChannel {
            channel,
            ..KEY_CHANNEL
        }
        .number()
    };
    assert_eq!([0x81, 0x82, 0x8f].map(number), [3, 5, 31]);
    assert_eq!(number(0x01), 2);
}

#[test]
fn the_time_between_looks_is_a_power_of_two() {
    let times = |speed| {
        [0, 1, 2, 4, 8, 10, 32, 255].map(|interval| {
            KeyChannel {
                interval,
                speed,
                ..KEY_CHANNEL
            }
            .time_between_looks()
        })
    };
    // Slow devices name thousandths of a second, up to 255. The controller counts in eighths of
    // one: 3 stands for 8 of them, 4 for 16, and so on up to 10. Rounded down.
    let slow = [3, 3, 4, 5, 6, 6, 8, 10];
    assert_eq!(times(Speed::Low), slow);
    assert_eq!(times(Speed::Full), slow);
    // Fast ones name the power itself, counted from 1 to 16.
    let fast = [0, 0, 1, 3, 7, 9, 15, 15];
    assert_eq!(times(Speed::High), fast);
    assert_eq!(times(Speed::Super), fast);
}

#[test]
fn a_key_channel_of_8_and_of_64_bytes() {
    // Kind 7 "comes in, now and then" from bit 3, three tries from bit 1, the size from bit 16.
    let of_8 = [
        6 << 16,
        8 << 16 | 7 << 3 | 3 << 1,
        0x2345_6781,
        1,
        8 << 16 | 8,
    ];
    assert_eq!(KEY_CHANNEL.context(FAR_ADDRESS, 8), of_8);
    // The Legion's keyboard: 64 bytes, every 4 thousandths of a second.
    let legion = KeyChannel {
        size: 64,
        interval: 4,
        ..KEY_CHANNEL
    };
    let of_64 = [
        5 << 16,
        64 << 16 | 7 << 3 | 3 << 1,
        0x2345_6781,
        1,
        64 << 16 | 64,
    ];
    assert_eq!(legion.context(FAR_ADDRESS, 64), of_64);
}

#[test]
fn a_channel_that_sends_several_messages_at_once_gets_time_for_all() {
    let burst = KeyChannel {
        size: 1024,
        burst: 2,
        speed: Speed::High,
        ..KEY_CHANNEL
    };
    assert_eq!(burst.most_at_once(), 3072);
    let [_, second, _, _, last] = burst.context(FAR_ADDRESS, 128);
    assert_eq!(second >> 8 & 0xff, 2);
    assert_eq!(last, 3072 << 16 | 128);
}

#[test]
fn the_control_channel_has_a_usual_length_of_8_and_three_tries() {
    for size in [8, 16, 32, 64, 512] {
        let expected = [
            0,
            u32::from(size) << 16 | 4 << 3 | 3 << 1,
            0x2345_6781,
            1,
            8,
        ];
        assert_eq!(control_channel_context(size, FAR_ADDRESS), expected);
    }
}

// The device itself: 6.2.2.

#[test]
fn a_device_names_its_speed_its_port_and_its_last_channel() {
    assert_eq!(
        device_context(1, 6, HubsBetween::default(), 1),
        [1 << 27 | 1 << 20, 6 << 16, 0, 0]
    );
    // The controller has added the device's address and state; the last number is only its own.
    let current = [1 << 27 | 1 << 20, 6 << 16, 0, 2 << 27 | 5];
    let with_keys = [3 << 27 | 1 << 20, 6 << 16, 0, 0];
    assert_eq!(device_context_with(current, 3), with_keys);
}

// News: 6.4.2.

#[test]
fn an_order_says_which_parts_of_a_description_count() {
    // Bit 0 is the device itself, bit 1 its control channel, bit 3 the channel 0x81 (6.2.5.1).
    assert_eq!(PARTS_OF_NEW_DEVICE, 0b11);
    assert_eq!(PARTS_TO_CORRECT, 0b10);
    assert_eq!(parts_to_open(3), 0b1001);
    assert_eq!(parts_to_open(31), 1 << 31 | 1);
    // Before the first part stands one of the same size that holds these bits (6.2.5).
    assert_eq!(place_in_input(DEVICE_ITSELF, 32), 32);
    assert_eq!(place_in_input(3, 32), 0x80);
    assert_eq!(place_in_input(3, 64), 0x100);
}

#[test]
fn the_list_of_news_is_told_with_its_length() {
    // The address in two halves, then how many entries, in 16 bits (6.5).
    assert_eq!(news_piece(FAR_ADDRESS, 256), [0x2345_6780, 1, 256, 0]);
}

#[test]
fn news_is_read() {
    let report = Entry([
        0x2345_6780,
        1,
        13 << 24 | 56,
        7 << 24 | 3 << 16 | 32 << 10 | 1,
    ]);
    let expected = Event::Transfer {
        entry: FAR_ADDRESS,
        code: code::FEWER_BYTES,
        left_over: 56,
        device: 7,
        channel: 3,
    };
    assert_eq!(Event::read(report), expected);
    let order = Entry([0x2345_6780, 1, 1 << 24, 7 << 24 | 33 << 10]);
    let expected = Event::Order {
        entry: FAR_ADDRESS,
        code: code::SUCCESS,
        device: 7,
    };
    assert_eq!(Event::read(order), expected);
    let port = Entry([26 << 24, 0, 1 << 24, 34 << 10]);
    assert_eq!(Event::read(port), Event::Port { port: 26 });
    assert_eq!(Event::read(Entry([0, 0, 21 << 24, 37 << 10])), Event::Other);
}

#[test]
fn fewer_bytes_than_there_was_room_for() {
    assert_eq!(bytes_that_came(64, 56), 8, "8 of 64");
    assert_eq!(bytes_that_came(64, 64), 0, "none of 64");
    assert_eq!(bytes_that_came(255, 221), 34, "a short description");
    assert_eq!(bytes_that_came(8, 0), 8);
    assert_eq!(
        bytes_that_came(8, 9),
        0,
        "more left over than there was room"
    );
}

#[test]
fn a_device_behind_hubs_names_the_way_and_the_hub_that_translates() {
    // Tables 6-4 to 6-6: the way in bits 0 to 19, the speed from bit 20, the last channel from bit
    // 27; the controller's own port from bit 16; the translating hub, and its port from bit 8.
    let hubs = HubsBetween {
        route: 0x0f213,
        translator: Some(Translator {
            device: 5,
            port: 20,
        }),
    };
    assert_eq!(
        device_context(2, 9, hubs, 1),
        [1 << 27 | 2 << 20 | 0x0f213, 9 << 16, 20 << 8 | 5, 0]
    );
}

#[test]
fn a_hub_is_told_to_the_controller() {
    assert_eq!(PARTS_OF_HUB, 1, "only the device itself (4.6.6)");
    // What the controller holds of a hub behind another one, with its address and state at the end.
    let current = [3 << 27 | 3 << 20 | 0x21, 9 << 16, 20 << 8 | 5, 2 << 27 | 7];
    // Bit 26 says that it is one, bits 24 to 31 how many ports, bits 16 and 17 its time to think.
    // The last number is the controller's own and must be 0 (6.2.2).
    assert_eq!(
        hub_context(current, 255, 2),
        [
            1 << 26 | 3 << 27 | 3 << 20 | 0x21,
            255 << 24 | 9 << 16,
            2 << 16 | 20 << 8 | 5,
            0
        ]
    );
}

#[test]
fn a_hub_is_told_which_message_to_forget() {
    // USB 2.0, 11.24.2.3: the channel in bits 0 to 3, the address from bit 4, the sort from bit 11 (0
    // for a control channel), and bit 15 for a message to the PC. The address is the last number's
    // lowest byte (6.2.2 of the controller's standard).
    let description = [0, 0, 0, 2 << 27 | 7];
    let forget = |from_device| request_to_forget(description, from_device);
    assert_eq!(forget(false), [0x23, 8, 0x70, 0x00, 1, 0, 0, 0]);
    assert_eq!(forget(true), [0x23, 8, 0x70, 0x80, 1, 0, 0, 0]);
    let highest = request_to_forget([0, 0, 0, 127], false);
    assert_eq!(highest, [0x23, 8, 0xf0, 0x07, 1, 0, 0, 0]);
}
