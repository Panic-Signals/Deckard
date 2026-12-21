//! The Jam's HID events as the `NI.HW` constants MJ1's scripts switch on.
//!
//! A table and two lookups, no USB and no Lua: the hid name from [`deckard_jam::deckard::Event`] on
//! one side, the constant name `Host::constant` resolves on the other (`crates/lua-host`
//! has no per-id literal table, so names are what cross the boundary). LEDs come back the
//! other way: a constant MJ1 lights is the hid name `deckard_jam::deckard::leds` banks answer to.
//!
//! The table below is every button [`deckard_jam`] decodes, not a slice of them: a press the
//! table does not name is a press MJ1 never hears, which is how SONG (its only way back to
//! `PAGE_MAIN`) and the D-pad came to do nothing. `NOT_ON_MJ1` records the decoded names a stock
//! MJ1 has no constant for (none today), so a name cannot fall off the desk unnoticed again.
//!
//! Every matrix cell is a switch in MJ1 (`onSwitchEvent`), never a velocity pad: there is no
//! `onPadEvent` under `NI/Jam` for the app to call.
//!
//! Slice 2 widens it from switch names to *which method and with what arguments*: the encoder's
//! turn reaches `onWheelEvent(WheelID, Inc)` and a Smart Strip reaches
//! `onTouchEvent(TouchID, TouchType, Value)`, neither of which is a switch (the inventory:
//! `docs/epics/jam-support/mj1-strip-inventory.md` §1-§3). [`to_switch`] stays as slice 1's
//! callers take it; [`to_call`] is the wider mapping built on the same table.

// The controller column is what reads this: stack C's clicks (`to_switch`), and `to_call`'s
// switch/wheel/touch mapping as its path into MJ1. One surface use is left, by ruling (T5):
// [`led_name`], the panel's *naming* lookup for the LED a control lights — it names a byte, it
// never sends a surface's event to a controller. Nothing here is the surfaces' funnel any more.

use deckard_jam::deckard::Event;
use deckard_jam::deckard::leds::STRIPS;

/// Every button `deckard_jam` decodes: `(the decoder's hid name, the scripts' `NI.HW`
/// constant)`, grouped as the hardware groups them — the ten transport buttons, the matrix
/// row-major, the top row (SONG and the scenes), the group bank, the D-pad, the mode and page
/// buttons, the encoder's tap and cap touch, then the level-meter sources and the footswitch.
///
/// Each constant is the one MJ1 registers that button under, `JamControllerBase.lua`'s
/// `setupButtonHandlers` (`:224-300`) plus `JamControllerMk1.lua`'s (`:45-82`) for the buttons
/// only the Jam's own controller wires up. A button MJ1 registers no handler for still maps:
/// sending its constant is what gives the scripts their chance to act on it.
///
/// Each constant appears once, so [`led_name`] — the reverse lookup LED follow reads — is
/// unambiguous.
///
/// A matrix cell reaches MJ1 as `BUTTON_<column letter><row>`, columns 1-8 being letters
/// A-H: `matrix_1_1` is `BUTTON_A1` and `matrix_8_8` is `BUTTON_H8`. The page is then
/// handed 1-based `Column` and `Row` (`Column` is the letter). Both names are also what
/// `deckard_jam::deckard::leds` has an LED under, so one table answers LED follow too.
const SWITCHES: &[(&str, &str)] = &[
    // Transport (docs/epics/jam-support/mj1-inventory.md §1).
    ("shift", "BUTTON_SHIFT"),
    ("play", "BUTTON_PLAY"),
    ("rec", "BUTTON_RECORD"),
    ("left", "BUTTON_ARROW_LEFT"),
    ("right", "BUTTON_ARROW_RIGHT"),
    ("tempo", "BUTTON_TEMPO"),
    ("grid", "BUTTON_GRID"),
    ("solo", "BUTTON_SOLO"),
    ("mute", "BUTTON_MUTE"),
    ("select", "BUTTON_SELECT"),
    // The matrix.
    ("matrix_1_1", "BUTTON_A1"),
    ("matrix_1_2", "BUTTON_B1"),
    ("matrix_1_3", "BUTTON_C1"),
    ("matrix_1_4", "BUTTON_D1"),
    ("matrix_1_5", "BUTTON_E1"),
    ("matrix_1_6", "BUTTON_F1"),
    ("matrix_1_7", "BUTTON_G1"),
    ("matrix_1_8", "BUTTON_H1"),
    ("matrix_2_1", "BUTTON_A2"),
    ("matrix_2_2", "BUTTON_B2"),
    ("matrix_2_3", "BUTTON_C2"),
    ("matrix_2_4", "BUTTON_D2"),
    ("matrix_2_5", "BUTTON_E2"),
    ("matrix_2_6", "BUTTON_F2"),
    ("matrix_2_7", "BUTTON_G2"),
    ("matrix_2_8", "BUTTON_H2"),
    ("matrix_3_1", "BUTTON_A3"),
    ("matrix_3_2", "BUTTON_B3"),
    ("matrix_3_3", "BUTTON_C3"),
    ("matrix_3_4", "BUTTON_D3"),
    ("matrix_3_5", "BUTTON_E3"),
    ("matrix_3_6", "BUTTON_F3"),
    ("matrix_3_7", "BUTTON_G3"),
    ("matrix_3_8", "BUTTON_H3"),
    ("matrix_4_1", "BUTTON_A4"),
    ("matrix_4_2", "BUTTON_B4"),
    ("matrix_4_3", "BUTTON_C4"),
    ("matrix_4_4", "BUTTON_D4"),
    ("matrix_4_5", "BUTTON_E4"),
    ("matrix_4_6", "BUTTON_F4"),
    ("matrix_4_7", "BUTTON_G4"),
    ("matrix_4_8", "BUTTON_H4"),
    ("matrix_5_1", "BUTTON_A5"),
    ("matrix_5_2", "BUTTON_B5"),
    ("matrix_5_3", "BUTTON_C5"),
    ("matrix_5_4", "BUTTON_D5"),
    ("matrix_5_5", "BUTTON_E5"),
    ("matrix_5_6", "BUTTON_F5"),
    ("matrix_5_7", "BUTTON_G5"),
    ("matrix_5_8", "BUTTON_H5"),
    ("matrix_6_1", "BUTTON_A6"),
    ("matrix_6_2", "BUTTON_B6"),
    ("matrix_6_3", "BUTTON_C6"),
    ("matrix_6_4", "BUTTON_D6"),
    ("matrix_6_5", "BUTTON_E6"),
    ("matrix_6_6", "BUTTON_F6"),
    ("matrix_6_7", "BUTTON_G6"),
    ("matrix_6_8", "BUTTON_H6"),
    ("matrix_7_1", "BUTTON_A7"),
    ("matrix_7_2", "BUTTON_B7"),
    ("matrix_7_3", "BUTTON_C7"),
    ("matrix_7_4", "BUTTON_D7"),
    ("matrix_7_5", "BUTTON_E7"),
    ("matrix_7_6", "BUTTON_F7"),
    ("matrix_7_7", "BUTTON_G7"),
    ("matrix_7_8", "BUTTON_H7"),
    ("matrix_8_1", "BUTTON_A8"),
    ("matrix_8_2", "BUTTON_B8"),
    ("matrix_8_3", "BUTTON_C8"),
    ("matrix_8_4", "BUTTON_D8"),
    ("matrix_8_5", "BUTTON_E8"),
    ("matrix_8_6", "BUTTON_F8"),
    ("matrix_8_7", "BUTTON_G8"),
    ("matrix_8_8", "BUTTON_H8"),
    // The top row above the matrix: SONG, then the eight scene buttons
    // (`JamControllerBase.SCENE_BUTTONS`, `:34-44`; their LEDs are `LED_SCENE_<1..8>`, and
    // `deckard_jam::deckard::leds` banks them as `top_1`..`top_8`).
    ("song", "BUTTON_SONG"),
    ("top_1", "BUTTON_SCENE_1"),
    ("top_2", "BUTTON_SCENE_2"),
    ("top_3", "BUTTON_SCENE_3"),
    ("top_4", "BUTTON_SCENE_4"),
    ("top_5", "BUTTON_SCENE_5"),
    ("top_6", "BUTTON_SCENE_6"),
    ("top_7", "BUTTON_SCENE_7"),
    ("top_8", "BUTTON_SCENE_8"),
    // The group bank (`JamControllerBase.GROUP_BUTTONS`, `:46-55`).
    ("group_a", "BUTTON_GROUP_A"),
    ("group_b", "BUTTON_GROUP_B"),
    ("group_c", "BUTTON_GROUP_C"),
    ("group_d", "BUTTON_GROUP_D"),
    ("group_e", "BUTTON_GROUP_E"),
    ("group_f", "BUTTON_GROUP_F"),
    ("group_g", "BUTTON_GROUP_G"),
    ("group_h", "BUTTON_GROUP_H"),
    // The D-pad (`JamControllerBase.DPAD_BUTTONS`, `:69-74`). MJ1 spells these out by direction;
    // the deprecated `BUTTON_DPAD_1`..`4` forms in `Prototyping/API1.lua` are not what it
    // switches on.
    ("dpad_up", "BUTTON_DPAD_UP"),
    ("dpad_right", "BUTTON_DPAD_RIGHT"),
    ("dpad_down", "BUTTON_DPAD_DOWN"),
    ("dpad_left", "BUTTON_DPAD_LEFT"),
    // The mode and page buttons: `BUTTON_TO_PAGE` (`:58-66`), then the ones the Jam's own
    // controller adds (`JamControllerMk1.lua:53-58`).
    ("step", "BUTTON_STEP"),
    ("pad_mode", "BUTTON_PAD_MODE"),
    ("clear", "BUTTON_CLEAR"),
    ("duplicate", "BUTTON_DUPLICATE"),
    // The Jam's NOTE REPEAT button is `BUTTON_ARP_REPEAT` (`BUTTON_TO_PAGE` `:65`,
    // `ArpRepeatPage.lua:57`); `BUTTON_NOTE_REPEAT` is the Studio's own.
    ("note_repeat", "BUTTON_ARP_REPEAT"),
    ("macro", "BUTTON_MACRO"),
    ("level", "BUTTON_LEVEL"),
    ("aux", "BUTTON_AUX"),
    ("control", "BUTTON_CONTROL"),
    ("auto", "BUTTON_AUTO"),
    ("perform", "BUTTON_PERFORM"),
    ("notes", "BUTTON_NOTES"),
    ("lock", "BUTTON_LOCK"),
    ("tune", "BUTTON_TUNE"),
    ("swing", "BUTTON_SWING"),
    // The encoder: a turn is `onWheelEvent`, but its cap touch and its tap are switches. The tap
    // is `BUTTON_WHEEL` and the touch is `TOUCH_BROWSE` — not a `BUTTON_WHEEL_*` form and not a
    // `BUTTON_ENCODER*` one (`docs/epics/jam-support/encoder-strips-diagnosis.md`).
    ("browse", "BUTTON_BROWSE"),
    ("encoder_press", "BUTTON_WHEEL"),
    ("encoder_touch", "TOUCH_BROWSE"),
    // The level-meter source row and the footswitch jack: `JamControllerMk1.lua:49-52` for the
    // four sources, `:80-81` for the jack's tip and ring. The decoder reports one footswitch bit
    // and the tip is the pedal MJ1 plays with, so that bit is `FOOT_TIP`; `FOOT_RING` (the
    // second pedal of a two-switch jack) has no bit of its own to arrive on.
    ("master", "BUTTON_MST"),
    ("group", "BUTTON_GRP"),
    ("in", "BUTTON_IN1"),
    ("headphones", "BUTTON_CUE"),
    ("footswitch", "FOOT_TIP"),
];

/// The hid names [`deckard_jam`] decodes that a stock MJ1 has no `NI.HW` constant for, so there
/// is nothing to send and the button stays dark.
///
/// Empty, and the test below keeps it honest in both directions: every decoded name is either in
/// [`SWITCHES`] or here, and nothing here is mapped. A name belongs here only with the reason
/// MJ1 cannot answer it (a constant another controller owns, or a bit the device never sends), in
/// the note beside it — never as a way to quiet a completeness failure.
///
/// It is `#[cfg(test)]`: the app never reads it, it is the completeness check's other half.
#[cfg(test)]
const NOT_ON_MJ1: &[&str] = &[];

/// The `NI.HW` button an event is, or `None` for a decoded name `NOT_ON_MJ1` lists (none
/// today) and for an event that is no switch at all. A press and a release name the same
/// constant; the boolean is the script's `Pressed` argument.
pub fn to_switch(event: &Event) -> Option<&'static str> {
    match to_call(event)?.args {
        Args::Switch { button, .. } => Some(button),
        // A turn is not a switch: MJ1 has a separate wheel handler, so it never names a button.
        // A strip is not a switch either: MJ1 has `onTouchEvent` for it, and `to_call` names it.
        Args::Wheel { .. } | Args::Touch { .. } => None,
    }
}

/// The Jam LED name a `NI.HW` button lights, or `None` for a constant no Jam button is (an MK3
/// one, say).
///
/// The one non-test caller outside `controller.rs`, by T5's ruling: the docked panel's lights are
/// named from this table (`onscreen_jam::hid_name` → `jam_lights`), because the `NI.HW` id and the
/// Jam's own wire name are two vocabularies and this is the app's one table holding both. It is a
/// naming lookup and not the retired funnel: no event, script or host is behind it.
pub fn led_name(button: &str) -> Option<&'static str> {
    SWITCHES.iter().find(|&&(_, name)| name == button).map(|&(hid, _)| hid)
}

/// MJ1's three event methods, as `Host::event` takes them: slice 1's switch path, and the
/// encoder's turn and the strips' touches slice 2 adds.
pub const ON_SWITCH: &str = "onSwitchEvent";
pub const ON_WHEEL: &str = "onWheelEvent";
pub const ON_TOUCH: &str = "onTouchEvent";

/// The `WheelID` a turn carries. MJ1's handler forwards `Inc` alone and never compares the id, and
/// the host sends 0 for the MK3's wheel too (`crates/lua-host`, `Host::wheel`), so there is one
/// wheel as far as the scripts can tell.
pub const WHEEL_ID: i64 = 0;

/// One script call: the method it reaches, and what that method is given.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Call {
    /// The handler's name: [`ON_SWITCH`], [`ON_WHEEL`] or [`ON_TOUCH`].
    pub method: &'static str,
    /// Its arguments, in the order MJ1's signature takes them.
    pub args: Args,
}

/// A handler's arguments, as the scripts receive them: integers, and the value the scripts' own
/// scale (`0..1` for a strip, not the packet's raw ten bits).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Args {
    /// `onSwitchEvent(button, Pressed)`: the `NI.HW` constant, and whether it is down.
    Switch { button: &'static str, pressed: bool },
    /// `onWheelEvent(WheelID, Inc)`: the wheel, and the signed clicks of one report. The magnitude
    /// is load-bearing — MJ1 scales parameters by it and compares `math.abs(Inc)` to a loop's
    /// length — so it crosses whole.
    Wheel { id: i64, inc: i64 },
    /// `onTouchEvent(TouchID, TouchType, Value)`: the strip `0..7` as MJ1 numbers it (0-based),
    /// `0`/`1`/`2` for touched/moved/released, and the position `0..1`.
    Touch { id: i64, kind: i64, value: f64 },
}

/// The script call an event is, or `None` for one that reaches no Jam handler.
///
/// Every button goes to `onSwitchEvent` as slice 1 sent it; a turn and a strip go to the methods
/// MJ1 keeps for them, because neither is a switch (a turn is no press, a strip no button).
pub fn to_call(event: &Event) -> Option<Call> {
    match *event {
        Event::Button(hid, pressed) => SWITCHES
            .iter()
            .find(|&&(name, _)| name == hid)
            .map(|&(_, button)| Call { method: ON_SWITCH, args: Args::Switch { button, pressed } }),
        Event::Wheel(inc) => Some(Call { method: ON_WHEEL, args: Args::Wheel { id: WHEEL_ID, inc: i64::from(inc) } }),
        Event::Touch { strip, kind, pos, .. } => {
            // MJ1 addresses eight strips as `TouchID` 0..7 and reads no other number, so a strip
            // it cannot name is no call rather than a ninth strip. The decoder cannot emit one;
            // this is the guard that keeps that true if it ever could.
            let id = i64::try_from(usize::from(strip)).ok().filter(|&id| id < STRIPS as i64)?;
            Some(Call { method: ON_TOUCH, args: Args::Touch { id, kind: i64::from(kind.touch_type()), value: pos } })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use deckard_jam::deckard::{BUTTONS, TouchKind};

    /// The inventory's slice-1 transport list: `(hid name, NI.HW button)`.
    const TRANSPORT: &[(&str, &str)] = &[
        ("shift", "BUTTON_SHIFT"),
        ("play", "BUTTON_PLAY"),
        ("rec", "BUTTON_RECORD"),
        ("left", "BUTTON_ARROW_LEFT"),
        ("right", "BUTTON_ARROW_RIGHT"),
        ("tempo", "BUTTON_TEMPO"),
        ("grid", "BUTTON_GRID"),
        ("solo", "BUTTON_SOLO"),
        ("mute", "BUTTON_MUTE"),
        ("select", "BUTTON_SELECT"),
    ];

    /// A matrix cell's hid name: `matrix_<row>_<col>`.
    fn matrix_name(row: u32, col: u32) -> &'static str {
        BUTTONS
            .iter()
            .map(|&(_, _, name)| name)
            .find(|name| {
                let Some(rest) = name.strip_prefix("matrix_") else { return false };
                let Some((r, c)) = rest.split_once('_') else { return false };
                r.parse::<u32>().ok() == Some(row) && c.parse::<u32>().ok() == Some(col)
            })
            .unwrap_or_else(|| panic!("the decoder has no matrix_{row}_{col}"))
    }

    /// The scripts' constant for `matrix_<row>_<col>`: columns 1-8 are letters A-H.
    fn matrix_constant(row: u32, col: u32) -> String {
        let letter = char::from(b'A' + (col - 1) as u8);
        format!("BUTTON_{letter}{row}")
    }

    /// Every matrix cell a hid name in the decoder, so the test cannot check a cell that
    /// does not exist.
    fn assert_in_decoder(name: &str) {
        assert!(BUTTONS.iter().any(|&(_, _, hid)| hid == name), "{name} is not a Jam button");
    }

    #[test]
    fn every_matrix_cell_maps_to_its_button() {
        // The spot checks the inventory calls out: the corners, and mid-grid where a
        // swapped row and column shows.
        for (hid, constant) in [
            ("matrix_1_1", "BUTTON_A1"),
            ("matrix_1_8", "BUTTON_H1"),
            ("matrix_8_1", "BUTTON_A8"),
            ("matrix_8_8", "BUTTON_H8"),
            ("matrix_4_5", "BUTTON_E4"),
            ("matrix_5_4", "BUTTON_D5"),
        ] {
            assert_in_decoder(hid);
            assert_eq!(to_switch(&Event::Button(hid, true)), Some(constant), "{hid}");
            assert_eq!(to_switch(&Event::Button(hid, false)), Some(constant), "{hid} released");
        }

        // All 64, against the decoder's own names: `row` is the number the hid name
        // carries, `col` the letter.
        let mut mapped = 0;
        for row in 1..=8 {
            for col in 1..=8 {
                let hid = matrix_name(row, col);
                assert_eq!(to_switch(&Event::Button(hid, true)), Some(matrix_constant(row, col).as_str()), "{hid}");
                mapped += 1;
            }
        }
        assert_eq!(mapped, 64, "every cell of the 8x8 matrix");
    }

    #[test]
    fn every_transport_button_maps_to_its_constant() {
        assert_eq!(TRANSPORT.len(), 10, "slice 1's transport list is closed at ten buttons");
        for &(hid, constant) in TRANSPORT {
            assert_in_decoder(hid);
            assert_eq!(to_switch(&Event::Button(hid, true)), Some(constant), "{hid} pressed");
            assert_eq!(to_switch(&Event::Button(hid, false)), Some(constant), "{hid} released");
        }
        // The ones a careless table gets wrong.
        assert_eq!(to_switch(&Event::Button("rec", true)), Some("BUTTON_RECORD"), "REC is the record button");
        assert_eq!(to_switch(&Event::Button("left", true)), Some("BUTTON_ARROW_LEFT"));
        assert_eq!(to_switch(&Event::Button("right", true)), Some("BUTTON_ARROW_RIGHT"));
    }

    /// The buttons a careless table gets wrong, checked against the constant MJ1 switches on.
    #[test]
    fn a_decoded_button_maps_to_the_constant_mj1_switches_on() {
        for &(hid, constant) in &[
            // SONG is MJ1's way back to `PAGE_MAIN`; the D-pad is the level meter's page and the
            // group bank.
            ("song", "BUTTON_SONG"),
            ("dpad_left", "BUTTON_DPAD_LEFT"),
            ("dpad_up", "BUTTON_DPAD_UP"),
            ("group_a", "BUTTON_GROUP_A"),
            // The top row is MJ1's eight scene buttons, not a `BUTTON_TOP_*`.
            ("top_1", "BUTTON_SCENE_1"),
            ("step", "BUTTON_STEP"),
            ("pad_mode", "BUTTON_PAD_MODE"),
            // The Jam's NOTE REPEAT is `BUTTON_ARP_REPEAT`; `BUTTON_NOTE_REPEAT` is the Studio's.
            ("note_repeat", "BUTTON_ARP_REPEAT"),
            // The encoder: its tap is `BUTTON_WHEEL`, its cap touch `TOUCH_BROWSE`.
            ("encoder_press", "BUTTON_WHEEL"),
            ("encoder_touch", "TOUCH_BROWSE"),
            // The level-meter row, spelled nothing like the hid names.
            ("master", "BUTTON_MST"),
            ("group", "BUTTON_GRP"),
            ("in", "BUTTON_IN1"),
            ("headphones", "BUTTON_CUE"),
            ("footswitch", "FOOT_TIP"),
        ] {
            assert_in_decoder(hid);
            assert_eq!(to_switch(&Event::Button(hid, true)), Some(constant), "{hid} pressed");
            assert_eq!(to_switch(&Event::Button(hid, false)), Some(constant), "{hid} released");
        }
    }

    /// Every button the decoder emits is either mapped or named in [`NOT_ON_MJ1`], so a decoder
    /// name added later cannot fall off the desk in silence again.
    #[test]
    fn every_decoded_button_is_mapped_or_listed_as_not_on_mj1() {
        let mut missing = Vec::new();
        for &(_, _, hid) in BUTTONS {
            if NOT_ON_MJ1.contains(&hid) {
                continue;
            }
            if to_switch(&Event::Button(hid, true)).is_none() {
                missing.push(hid);
            }
        }
        assert!(
            missing.is_empty(),
            "decoded, and neither in SWITCHES nor in NOT_ON_MJ1 (a name goes in the second only with the \
             reason MJ1 cannot answer it): {missing:?}"
        );
    }

    /// The other direction: `NOT_ON_MJ1` holds only names the decoder really has and the table
    /// really does not. A mapped name there would be a lie, a made-up one a typo.
    #[test]
    fn a_not_on_mj1_name_is_a_decoded_button_with_no_constant() {
        for &hid in NOT_ON_MJ1 {
            assert_in_decoder(hid);
            assert_eq!(to_switch(&Event::Button(hid, true)), None, "{hid} is mapped, so it does not belong in NOT_ON_MJ1");
        }
    }

    /// The table's own invariants: every hid name in it is one the decoder emits (a typo cannot
    /// hide as a dead entry), no constant appears twice ([`led_name`] would be ambiguous), and
    /// between it and `NOT_ON_MJ1` every decoded button is accounted for.
    #[test]
    fn the_table_names_only_decoded_buttons_and_no_constant_twice() {
        let mut hids: Vec<&str> = Vec::new();
        let mut constants: Vec<&str> = Vec::new();
        for &(hid, constant) in SWITCHES {
            assert_in_decoder(hid);
            assert!(!hids.contains(&hid), "{hid} is in the table twice");
            assert!(!constants.contains(&constant), "{constant} is in the table twice");
            hids.push(hid);
            constants.push(constant);
        }
        assert_eq!(SWITCHES.len(), BUTTONS.len() - NOT_ON_MJ1.len(), "every decoded button, mapped");
        assert_eq!(SWITCHES.len(), 118, "the decoder's 118 buttons, and every one of them");
    }

    #[test]
    fn every_switch_name_leads_back_to_its_button() {
        let mut round_tripped = 0;
        for &(hid, constant) in SWITCHES {
            assert_eq!(led_name(constant), Some(hid), "{constant} is {hid}'s light");
            round_tripped += 1;
        }
        assert_eq!(round_tripped, SWITCHES.len(), "the whole table round-trips");
        assert_eq!(SWITCHES.len(), 74 + 44, "ten transport buttons, 64 matrix cells, 44 more buttons");
    }

    #[test]
    fn every_led_name_is_one_the_led_banks_have() {
        let leds = deckard_jam::deckard::leds::BUTTON_LEDS.iter().chain(deckard_jam::deckard::leds::MATRIX_LEDS.iter());
        let leds: Vec<&str> = leds.map(|&(name, _)| name).collect();
        for &(hid, _) in TRANSPORT {
            assert!(leds.contains(&hid), "{hid} is not a Jam LED");
        }
        for row in 1..=8 {
            for col in 1..=8 {
                let hid = matrix_name(row, col);
                assert!(leds.contains(&hid), "{hid} is not a Jam LED");
            }
        }
    }

    #[test]
    fn unknown_names_are_none() {
        assert_eq!(to_switch(&Event::Button("BUTTON_PLAY", true)), None, "a constant is not a hid name");
        assert_eq!(to_switch(&Event::Button("matrix_9_1", true)), None);
        assert_eq!(to_switch(&Event::Button("matrix_1_9", true)), None);
        assert_eq!(led_name("BUTTON_NOPE"), None);
        assert_eq!(led_name("play"), None, "a hid name is not a constant");
        assert_eq!(led_name("matrix_1_1"), None);
        assert_eq!(led_name(""), None);
    }

    /// The `onSwitchEvent` call a button the table knows makes.
    fn switch_call(button: &'static str, pressed: bool) -> Call {
        Call { method: ON_SWITCH, args: Args::Switch { button, pressed } }
    }

    #[test]
    fn a_wheel_turn_maps_to_on_wheel_event_with_its_clicks() {
        // The inventory's `WheelID` carries no device meaning here — MJ1's handler forwards
        // `Inc` alone — and the host sends 0, so a turn sends 0 and the signed count with its
        // magnitude kept: the arranger compares `math.abs(Inc)` against its loop length.
        assert_eq!(to_call(&Event::Wheel(3)), Some(Call { method: "onWheelEvent", args: Args::Wheel { id: 0, inc: 3 } }));
        assert_eq!(to_call(&Event::Wheel(-1)), Some(Call { method: "onWheelEvent", args: Args::Wheel { id: 0, inc: -1 } }));
        assert_eq!(
            to_call(&Event::Wheel(-8)),
            Some(Call { method: "onWheelEvent", args: Args::Wheel { id: 0, inc: -8 } }),
            "the wrap's far end is still its own click count"
        );
        assert_eq!(
            to_call(&Event::Wheel(7)),
            Some(Call { method: "onWheelEvent", args: Args::Wheel { id: 0, inc: 7 } }),
            "a report carries at most a signed 4-bit count"
        );
    }

    #[test]
    fn a_strip_touch_maps_to_on_touch_event_with_its_kind() {
        // `TouchType`: 0 touched, 1 moved, 2 released (`JamControllerBase.lua:157-159`).
        for (kind, touch_type) in [(TouchKind::Touched, 0), (TouchKind::Moved, 1), (TouchKind::Released, 2)] {
            let event = Event::Touch { strip: 2, kind, pos: 0.5, dual: None };
            assert_eq!(
                to_call(&event),
                Some(Call { method: "onTouchEvent", args: Args::Touch { id: 2, kind: touch_type, value: 0.5 } }),
                "{kind:?}"
            );
        }

        // `TouchID` is 0-based, the scripts' own numbering: strip 3 is `TouchID` 2, not 3.
        let third = Event::Touch { strip: 2, kind: TouchKind::Touched, pos: 0.25, dual: None };
        assert!(matches!(to_call(&third), Some(Call { args: Args::Touch { id: 2, .. }, .. })), "strip 2 is TouchID 2");

        // The position crosses as the 0..1 the scripts take, not the packet's raw scale; a
        // second finger's position is no event of its own.
        for pos in [0.0, 0.5, 1.0] {
            let event = Event::Touch { strip: 0, kind: TouchKind::Moved, pos, dual: Some(0.75) };
            assert_eq!(
                to_call(&event),
                Some(Call { method: "onTouchEvent", args: Args::Touch { id: 0, kind: 1, value: pos } }),
                "pos {pos} with a dual finger"
            );
        }
    }

    #[test]
    fn every_strip_has_its_own_touch_id() {
        let mut ids: Vec<i64> = Vec::new();
        for strip in 0..STRIPS {
            let event = Event::Touch { strip: strip as u8, kind: TouchKind::Touched, pos: 0.5, dual: None };
            let Some(Call { method, args: Args::Touch { id, .. } }) = to_call(&event) else {
                panic!("strip {strip} maps to no touch call")
            };
            assert_eq!(method, "onTouchEvent", "strip {strip}");
            ids.push(id);
        }
        assert_eq!(ids, (0..STRIPS as i64).collect::<Vec<_>>(), "0-based, no gaps, no duplicates");
    }

    #[test]
    fn every_button_still_maps_to_on_switch_event() {
        // Every mapped button goes to MJ1's switch method with the constant its entry names;
        // only a turn and a strip take a handler of their own. Slice 1's 74 keep their path.
        let mut mapped = 0;
        for &(hid, constant) in SWITCHES {
            // The transport and matrix spot checks are their own tests; this is the whole table.
            assert_eq!(to_call(&Event::Button(hid, true)), Some(switch_call(constant, true)), "{hid} pressed");
            assert_eq!(to_call(&Event::Button(hid, false)), Some(switch_call(constant, false)), "{hid} released");
            mapped += 1;
        }
        assert_eq!(mapped, BUTTONS.len() - NOT_ON_MJ1.len(), "every decoded button");
        assert_eq!(ON_SWITCH, "onSwitchEvent", "MJ1's own method name");
        assert_eq!(to_call(&Event::Button("song", true)), Some(switch_call("BUTTON_SONG", true)), "SONG reaches MJ1");
        assert_eq!(to_call(&Event::Button("song", false)), Some(switch_call("BUTTON_SONG", false)));
        assert_eq!(to_call(&Event::Button("BUTTON_PLAY", true)), None, "a constant is not a hid name");
    }

    #[test]
    fn out_of_range_strips_are_none() {
        // The decoder cannot emit these, but a strip MJ1 cannot address must not become a
        // `TouchID` it has never heard of.
        let beyond = Event::Touch { strip: STRIPS as u8, kind: TouchKind::Touched, pos: 0.5, dual: None };
        assert_eq!(to_call(&beyond), None, "TouchID 8 is not one MJ1 reads");
        let far = Event::Touch { strip: 255, kind: TouchKind::Moved, pos: 0.5, dual: Some(0.75) };
        assert_eq!(to_call(&far), None);
    }
}
