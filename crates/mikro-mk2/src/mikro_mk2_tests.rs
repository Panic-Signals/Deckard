use super::{BUTTONS, Decoder, Event, pad_number};

#[test]
fn pad_number_maps_top_left_to_13_and_bottom_left_to_1() {
    assert_eq!(pad_number(0), 13);
    assert_eq!(pad_number(3), 16);
    assert_eq!(pad_number(12), 1);
    assert_eq!(pad_number(15), 4);
}

#[test]
fn decoder_reports_button_press_and_release() {
    let mut d = Decoder::new();
    let mut out = Vec::new();
    // bit 3 = BUTTON_PLAY
    let mut report = [0u8; 6];
    report[0] = 0x01;
    report[1] = 1 << 3;
    d.decode(&report, &mut out);
    assert_eq!(out, vec![Event::Button("BUTTON_PLAY", true)]);

    out.clear();
    report[1] = 0;
    d.decode(&report, &mut out);
    assert_eq!(out, vec![Event::Button("BUTTON_PLAY", false)]);
}

#[test]
fn decoder_reports_encoder_turn_delta() {
    let mut d = Decoder::new();
    let mut out = Vec::new();
    let mut report = [0u8; 6];
    report[0] = 0x01;
    report[5] = 1; // establish baseline
    d.decode(&report, &mut out);
    assert!(out.is_empty());

    report[5] = 2;
    d.decode(&report, &mut out);
    assert_eq!(out, vec![Event::EncoderTurn(1)]);

    out.clear();
    report[5] = 1;
    d.decode(&report, &mut out);
    assert_eq!(out, vec![Event::EncoderTurn(-1)]);
}

#[test]
fn decoder_ignores_short_unknown_and_duplicate_reports_and_wraps_encoder() {
    let mut d = Decoder::new();
    let mut out = Vec::new();
    d.decode(&[], &mut out);
    d.decode(&[0x01, 0, 0], &mut out);
    d.decode(&[0x7f; 65], &mut out);
    assert!(out.is_empty());

    let mut controls = [0u8; 6];
    controls[0] = 0x01;
    controls[5] = 15;
    d.decode(&controls, &mut out);
    controls[5] = 0;
    d.decode(&controls, &mut out);
    assert_eq!(out, vec![Event::EncoderTurn(1)]);

    out.clear();
    d.decode(&controls, &mut out);
    assert!(out.is_empty());
}

#[test]
fn decoder_reports_pad_threshold_boundaries_and_ignores_duplicates() {
    let mut d = Decoder::new();
    let mut out = Vec::new();
    let mut report = [0u8; 65];
    report[0] = 0x20;
    d.decode(&report, &mut out);

    let set_pressure = |report: &mut [u8; 65], pressure: u16| {
        report[1..3].copy_from_slice(&pressure.to_le_bytes());
    };
    set_pressure(&mut report, 256);
    d.decode(&report, &mut out);
    assert!(matches!(out.as_slice(), [Event::PadOn(13, _)]));
    out.clear();
    d.decode(&report, &mut out);
    assert!(out.is_empty());
    set_pressure(&mut report, 128);
    d.decode(&report, &mut out);
    assert_eq!(out, vec![Event::PadOff(13)]);

    out.clear();
    set_pressure(&mut report, 256);
    d.decode(&report, &mut out);
    assert!(matches!(out.as_slice(), [Event::PadOn(13, _)]));
}

#[test]
fn decoder_reports_pad_on_pressure_and_off() {
    let mut d = Decoder::new();
    let mut out = Vec::new();

    // First pad report seeds pressure baseline.
    let mut report = [0u8; 65];
    report[0] = 0x20;
    d.decode(&report, &mut out);
    assert!(out.is_empty());

    // Press top-left HID pad index 0 -> printed pad 13.
    let raw_on: u16 = (0 << 12) | 1000;
    report[1..3].copy_from_slice(&raw_on.to_le_bytes());
    d.decode(&report, &mut out);
    assert_eq!(out.len(), 1);
    match out[0] {
        Event::PadOn(pad, pressure) => {
            assert_eq!(pad, 13);
            assert!(pressure > 0.2 && pressure < 0.3, "pressure={pressure}");
        }
        other => panic!("unexpected event: {other:?}"),
    }

    // Pressure update.
    out.clear();
    let raw_hold: u16 = (0 << 12) | 1200;
    report[1..3].copy_from_slice(&raw_hold.to_le_bytes());
    d.decode(&report, &mut out);
    assert_eq!(out.len(), 1);
    match out[0] {
        Event::PadPressure(pad, pressure) => {
            assert_eq!(pad, 13);
            assert!(pressure > 0.28 && pressure < 0.31, "pressure={pressure}");
        }
        other => panic!("unexpected event: {other:?}"),
    }

    // Release.
    out.clear();
    let raw_off: u16 = (0 << 12) | 0;
    report[1..3].copy_from_slice(&raw_off.to_le_bytes());
    d.decode(&report, &mut out);
    assert_eq!(out, vec![Event::PadOff(13)]);
}

#[test]
fn button_table_contains_expected_mk2_controls() {
    assert!(BUTTONS.iter().any(|&(_, n)| n == "BUTTON_PLAY"));
    assert!(BUTTONS.iter().any(|&(_, n)| n == "BUTTON_NAVIGATE"));
    assert!(BUTTONS.iter().any(|&(_, n)| n == "BUTTON_PAD_MODE"));
    assert!(BUTTONS.iter().any(|&(_, n)| n == "BUTTON_ENCODER_PRESS"));
}
