//! [`crate::jam_lights`] resolves what the scripts' LED bytes mean, with no device and no window:
//! every control the table draws resolves to a light or to dark, the two LED banks decode apart,
//! a strip is eleven rows of the same palette, and an id nothing names stays dark.

use crate::jam_layout::{self, Kind};
use crate::jam_lights::{self, DIM_DRIVE, Light, SINGLE};
use deckard_jam::deckard::leds::{self, Leds};

/// Everything the Jam can light, at full: the brightness bank at its top byte, the palette bank in
/// a bright colour, and every strip segment lit.
fn fully_lit() -> Leds {
    let mut leds = Leds::default();
    for &(name, _) in leds::BUTTON_LEDS {
        assert!(leds.set(name, leds::BRIGHT), "{name} is a button LED");
    }
    for &(name, _) in leds::MATRIX_LEDS {
        assert!(leds.set(name, leds::palette(6, 3)), "{name} is a palette LED");
    }
    for strip in 0..leds::STRIPS {
        for segment in 1..=leds::SEGMENTS {
            assert!(leds.set_strip_segment(strip, segment, leds::palette(4, 1)), "strip {strip} segment {segment}");
        }
    }
    leds
}

/// A frame with every LED dark.
fn dark() -> Leds {
    Leds::default()
}

#[test]
fn every_control_resolves_a_light_or_dark_and_never_panics() {
    let (lit, dark) = (fully_lit(), dark());
    let mut buttons = 0;
    for control in jam_layout::controls() {
        assert_eq!(jam_lights::control(&dark, control.id), None, "{} is dark in a dark frame", control.id);
        let shown = jam_lights::control(&lit, control.id);
        match control.kind {
            // Every button and every matrix cell: both banks name a light for each.
            Kind::Button | Kind::Pad => {
                let light = shown.unwrap_or_else(|| panic!("{} has an LED and is lit here", control.id));
                assert!(light.rgb.iter().any(|&c| c > 0), "{} shows a colour: {light:?}", control.id);
                assert!((0.0..=1.0).contains(&light.drive), "{} drives in 0..=1: {light:?}", control.id);
                buttons += 1;
            }
            // The encoder turns and presses; no bank names a light for it.
            Kind::Knob => assert_eq!(shown, None, "the encoder has no light of its own"),
            // A strip's light is its eleven segments, never one cap.
            Kind::Strip => assert_eq!(shown, None, "{} is a row of segments, not one light", control.id),
            other => panic!("the Jam's table draws no {other:?} control, but {}", control.id),
        }
    }
    assert_eq!(buttons, 115, "every drawn button lights; the encoder and the eight strips do not");
}

#[test]
fn a_lit_control_differs_from_the_same_control_unlit() {
    // The pair the painter draws from: dark is `None` — an unlit cap — and a lit control is a
    // colour driving above zero. Nothing the hardware lights may resolve the same both ways.
    let lit = fully_lit();
    for control in jam_layout::controls().iter().filter(|c| matches!(c.kind, Kind::Button | Kind::Pad)) {
        let on = jam_lights::control(&lit, control.id).expect("a lit button");
        assert!(on.drive > 0.0, "{} drives above zero when lit: {on:?}", control.id);
        assert_ne!(Some(on), jam_lights::control(&dark(), control.id), "{} reads differently unlit", control.id);
    }
}

#[test]
fn the_two_banks_decode_apart() {
    // The same byte means a colour on the palette bank (a matrix cell) and a brightness on the
    // other (a transport button): that difference is the whole reason the banks are told apart.
    let mut leds = Leds::default();
    assert!(leds.set("matrix_3_5", 0b0001_1011));
    assert!(leds.set("play", 0b0001_1011));
    let cell = jam_lights::control(&leds, "BUTTON_E3").expect("a lit cell");
    let button = jam_lights::control(&leds, "BUTTON_PLAY").expect("a lit button");
    assert_eq!(cell.rgb, crate::led_palette::PALETTE[5], "the palette byte's index is its colour: {cell:?}");
    assert_eq!(cell.drive, 1.0, "level 3 is full");
    assert_eq!(button.rgb, crate::led_palette::PALETTE[6], "a brightness byte names no hue — but PLAY's LED is green: {button:?}");
    assert!((button.drive - 27.0 / f32::from(leds::BRIGHT)).abs() < 1e-6, "the byte is the drive: {button:?}");
}

#[test]
fn a_dim_colour_keeps_its_hue_and_drives_less() {
    let mut leds = Leds::default();
    assert!(leds.set("matrix_3_5", leds::palette(6, 1)));
    let dim = jam_lights::control(&leds, "BUTTON_E3").expect("a dim cell is lit, not black");
    assert!(leds.set("matrix_3_5", leds::palette(6, 3)));
    let bright = jam_lights::control(&leds, "BUTTON_E3").expect("a bright cell");
    assert_eq!(dim.rgb, bright.rgb, "dim is the same hue, not a darker colour index");
    assert_eq!(bright.drive, 1.0);
    assert!((dim.drive - DIM_DRIVE).abs() < 1e-6, "a dim state drives at DIM_DRIVE: {dim:?}");
}

#[test]
fn a_brightness_byte_is_off_at_zero_and_clamps_at_the_top() {
    let mut leds = Leds::default();
    assert_eq!(jam_lights::control(&leds, "BUTTON_PLAY"), None, "0 is off");
    assert!(leds.set("play", 1));
    let faint = jam_lights::control(&leds, "BUTTON_PLAY").expect("one step above off is lit");
    assert!(faint.drive > 0.0 && faint.drive < 0.02, "a single step barely drives: {faint:?}");
    assert!(leds.set("play", leds::BRIGHT));
    assert_eq!(jam_lights::control(&leds, "BUTTON_PLAY").map(|l| l.drive), Some(1.0), "the bank's top is full drive");
    assert!(leds.set("play", 0xff));
    assert_eq!(jam_lights::control(&leds, "BUTTON_PLAY").map(|l| l.drive), Some(1.0), "past the top still clamps to full");
}

#[test]
fn a_strip_is_eleven_level_rows() {
    let mut leds = Leds::default();
    // Segment 1 is the bottom one (`map.rs`'s `BOTTOM_FIRST`), and the row handed out is top
    // segment first: a level fills upward from the bottom instead of hanging from the top.
    assert!(leds.set_strip_segment(2, 1, leds::palette(4, 1)), "the bottom segment");
    assert!(leds.set_strip_segment(2, 11, leds::palette(6, 1)), "the top one");
    let row: [Option<Light>; leds::SEGMENTS] = jam_lights::strip(&leds, "strip_c").expect("strip C is a row");
    assert_eq!(row.len(), 11, "eleven segments per strip");
    let top = row[0].expect("the segment a script lit shows");
    assert_eq!(top.rgb, crate::led_palette::PALETTE[6], "a segment decodes through the same palette as a cell");
    assert!((top.drive - DIM_DRIVE).abs() < 1e-6, "a dim segment drives at DIM_DRIVE");
    let bottom = row[10].expect("the bottom segment is the row's last entry");
    assert_eq!(bottom.rgb, crate::led_palette::PALETTE[4], "segment 1 reads at the bottom, not the top");
    assert!(row[1..10].iter().all(Option::is_none), "a segment no script lit is dark");
    // The strips keep their own rows: another strip is untouched, and a button is no strip.
    let other = jam_lights::strip(&leds, "strip_d").expect("strip D is a row");
    assert!(other.iter().all(Option::is_none), "the light is on strip C, not its neighbour");
    assert_eq!(jam_lights::strip(&leds, "BUTTON_PLAY"), None, "a button is not a row");
    assert_eq!(jam_lights::strip(&leds, "no_such_strip"), None, "an unknown id is no row either");
    let dark_row = jam_lights::strip(&dark(), "strip_c").expect("a dark frame still has rows");
    assert!(dark_row.iter().all(Option::is_none), "a dark frame lights no segment");
}

#[test]
fn an_unknown_id_is_dark() {
    let lit = fully_lit();
    for id in ["no_such_control", "strip", "", "BUTTON_NOPE", "strip_z", "MATRIX_1_1"] {
        assert_eq!(jam_lights::control(&lit, id), None, "{id:?} is not in the table: dark, never a panic");
    }
    // And the table's own ids are not silently dark: the check runs both ways.
    assert!(jam_lights::control(&lit, "BUTTON_A1").is_some(), "a real id is not caught by the gate");
}

#[test]
fn the_palette_index_leads_into_the_themes_colour_table() {
    // Index 1 is the first colour and 17 is white, so the whole range lands on the theme's own
    // `LEDColors` table — the one the MK3 reads too, and the one the scripts light — and nothing
    // wraps.
    for index in 1..=17u8 {
        let byte = (index << 2) | 3;
        assert_eq!(
            jam_lights::from_palette(byte).map(|l| l.rgb),
            Some(crate::led_palette::PALETTE[usize::from(index - 1)]),
            "index {index}"
        );
    }
    assert_eq!(jam_lights::from_palette(0), None, "no colour at any shade");
    assert_eq!(jam_lights::from_palette(3), None, "a shade with no index is no colour either");
    assert_eq!(jam_lights::from_palette((31 << 2) | 3).map(|l| l.rgb), Some([0xff, 0xff, 0xff]), "an index past the table clamps to white");
}

/// The MK3's pads and group buttons ignore the flash bit the scripts pass (`global.lua:516`,
/// `:553`) because the hardware holds a selection steady. The Jam's packed byte has no flash
/// position at all: both low bits are shade, so the analogues here — the 64 matrix cells and the
/// eight `BUTTON_GROUP_*` buttons — are steady by construction and nothing on this panel ever
/// pulses. This pins the bit layout, so a later "port the MK3's flash rule" does not read a
/// brightness bit out of a shade and make a selected pad strobe under a finger.
#[test]
fn a_byte_is_one_steady_light_never_a_pulse() {
    let steady = |id: &str, name: &str, byte: u8| {
        let mut leds = Leds::default();
        assert!(leds.set(name, byte), "{name} is a palette LED");
        let first = jam_lights::control(&leds, id).unwrap_or_else(|| panic!("{id} is lit by {byte:#04x}"));
        // The same byte twice: the light is the byte, and this module takes no clock — no
        // `Instant` reaches `control` or `strip`, so nothing here can be a pulse.
        assert_eq!(Some(first), jam_lights::control(&leds, id), "{id} does not change between reads");
        first
    };
    // Shades 2 and 3 are the same light — the palette's full and its paler full — and shade 1 is
    // the half-lit one: no shade position is a flash bit, and none blinks.
    for (id, name) in [("BUTTON_A1", "matrix_1_1"), ("BUTTON_GROUP_A", "group_a")] {
        let dim = steady(id, name, (7 << 2) | 1);
        assert!((dim.drive - DIM_DRIVE).abs() < 1e-6, "{id} is half-lit, and stays half-lit: {dim:?}");
        let full = steady(id, name, (7 << 2) | 2);
        let pale = steady(id, name, (7 << 2) | 3);
        assert_eq!(full, pale, "{id}: shade 2 is full like shade 3, not a pulse");
        assert_eq!(full.drive, 1.0, "{id}: a bright request is full drive");
        assert_eq!(full.rgb, dim.rgb, "{id}: the shade changes the drive, never the hue");
    }
    // The one byte that is no colour at any shade is the only dark one, so no shade position is
    // left over to mean "blink".
    for shade in 0..4u8 {
        let lit = jam_lights::from_palette((7 << 2) | shade);
        assert_eq!(lit.is_none(), shade == 0, "only shade 0 is dark, so shade {shade} is a light");
    }
}

/// Preferences' LED brightness dims the brightness bank and no colour: the surface model's twin of
/// the wire frame's `scaled`, so the panel and the device dim the same way.
#[test]
fn a_frame_scales_the_brightness_bank_and_keeps_the_colours() {
    let bright = deckard_jam::deckard::leds::PALETTE_BRIGHT;
    let mut frame = Leds::default();
    assert!(frame.set_lit("play", deckard_jam::deckard::leds::Lit::Level(1.0)));
    assert!(frame.set("top_1", bright), "the scene row is the surface model's top_1");
    let half = crate::jam_lights::scaled(&frame, 50);
    assert!(half.get("play").unwrap() < frame.get("play").unwrap(), "the brightness bank dims");
    assert!(half.get("play").unwrap() > 0, "a lit button stays lit");
    assert_eq!(half.get("top_1"), Some(bright), "a colour keeps its byte: the palette has no dimmer");
    assert!(crate::jam_lights::scaled(&frame, 100).get("play") == frame.get("play"), "top is identity");
}

/// Three level LEDs are not white on the glass: PLAY is green, REC red and IN 1 blue. The brightness
/// bank names no hue, so the colour has to come from the control — painting them white made a lit
/// PLAY look like a lit SHIFT, and washed its green cap toward grey when it came on.
#[test]
fn the_level_leds_that_have_a_colour_of_their_own() {
    let turn_on = |id: &'static str, hid: &str| {
        let mut leds = Leds::default();
        assert!(leds.set(hid, leds::BRIGHT), "{hid} is in the bank");
        jam_lights::control(&leds, id).expect("a lit button").rgb
    };
    assert_eq!(turn_on("BUTTON_PLAY", "play"), crate::led_palette::PALETTE[6], "PLAY is green");
    assert_eq!(turn_on("BUTTON_RECORD", "rec"), crate::led_palette::PALETTE[0], "REC is red");
    assert_eq!(turn_on("BUTTON_IN1", "in"), crate::led_palette::PALETTE[10], "IN 1 is blue");
    // And the rest of the level bank stays white.
    assert_eq!(turn_on("BUTTON_SHIFT", "shift"), SINGLE, "SHIFT is white");
    assert_eq!(turn_on("BUTTON_NOTES", "notes"), SINGLE, "NOTES is white");
}

/// The two VU meters are the tail of the button bank, eight LEDs a column, LED 1 at the bottom. The
/// panel draws them top first, so the row comes back reversed and a level fills upward.
#[test]
fn the_vu_meters_read_from_the_banks_tail() {
    let mut leds = Leds::default();
    // Column 0: the bottom five lit, the top three dark. Column 1: only the top LED.
    for led in 1..=5 {
        let offset = 1 + deckard_jam::map::METER_LEDS + (led - 1);
        leds.buttons[offset] = leds::BRIGHT;
    }
    leds.buttons[1 + deckard_jam::map::METER_LEDS + 8 + 7] = leds::BRIGHT;

    let left = jam_lights::meter(&leds, 0).expect("column 0");
    let lit: Vec<usize> = left.iter().enumerate().filter(|(_, l)| l.is_some()).map(|(at, _)| at).collect();
    assert_eq!(lit, [3, 4, 5, 6, 7], "the bottom five of eight, in the panel's top-first row");
    let right = jam_lights::meter(&leds, 1).expect("column 1");
    assert!(right[0].is_some() && right[1..].iter().all(|l| l.is_none()), "column 1's top LED alone");
    assert!(jam_lights::meter(&leds, 2).is_none(), "there are two meters");
}

/// A meter's byte is a *level*, never a palette index. The distinction has one visible consequence: the
/// palette's slot 1 is red, so a low byte read as a colour paints a red pip on a silent meter. Small
/// bytes are what the two top segments of a barely-touched meter carry, which is exactly where a
/// mis-decode shows first.
#[test]
fn a_meter_byte_is_a_level_and_never_a_colour() {
    let mut leds = Leds::default();
    // Every byte a level byte can be, including the small ones a nearly silent meter carries.
    for byte in [1u8, 2, 3, 5, 7, 0x20, leds::BRIGHT] {
        let offset = 1 + deckard_jam::map::METER_LEDS;
        leds.buttons[offset] = byte;
        let light = jam_lights::meter(&leds, 0).expect("column 0")[7].expect("the bottom LED is lit");
        assert_eq!(light.rgb, crate::jam_lights::SINGLE, "byte {byte} is the white single on a low segment, not a palette slot");
        assert_eq!(light.drive, 1.0, "a meter segment is on, not a fraction of a ramp: {byte}");
    }
}

/// The top segment of each bar is red when it lights, however the byte arrived: the scripts send
/// the same `1` for every lit segment, so the peak is the panel's knowledge of the hardware, not the
/// script's. A bar that fills white to the top says loudness; the red is what says "into the red".
/// (One pip, as the glass has it — two read as a pair of lights rather than a peak.)
#[test]
fn a_meter_s_peak_pip_is_red() {
    let mut leds = Leds::default();
    // Every segment of column 0 lit, the way a clipped channel drives it.
    let base = 1 + deckard_jam::map::METER_LEDS;
    for led in 1..=deckard_jam::map::METER_HEIGHT {
        leds.buttons[base + (led - 1)] = 1;
    }
    let bar = jam_lights::meter(&leds, 0).expect("column 0");
    let red = crate::led_palette::PALETTE[0];
    for (at, light) in bar.iter().enumerate() {
        let light = light.unwrap_or_else(|| panic!("segment {at} is lit by the frame"));
        let expected = match at < jam_lights::METER_RED_FROM_TOP {
            true => red,
            false => jam_lights::SINGLE,
        };
        assert_eq!(light.rgb, expected, "segment {at} from the top");
        assert_eq!(light.drive, 1.0, "a meter segment is on, not a fraction");
    }
    // And a dark segment stays dark: the colour is not painted onto an unlit pip.
    let mut quiet = Leds::default();
    // The payload's first LED is the bar's lowest, so this lights the bottom pip alone.
    quiet.buttons[base] = 1;
    let bar = jam_lights::meter(&quiet, 0).expect("column 0");
    assert!(bar[0].is_none(), "the top pip is dark when the frame says nothing");
    assert_eq!(bar[7].expect("the bottom pip is lit").rgb, jam_lights::SINGLE);
}
