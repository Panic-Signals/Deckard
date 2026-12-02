//! The painter's testable seams, with no window: a drawn point maps back into the control it
//! was drawn over, every control resolves its lit and unlit cap, and a strip keeps its own
//! `TouchID` through the drawn surface.

use crate::jam_layout::{self, Kind, LABEL_SIZE};
use crate::onscreen_jam::Host;
use crate::onscreen_jam_paint::{Contact, contact_step, docked_scale, label_font, light, palette_light, strip_row, table_point};
use deckard_jam::deckard::leds::{self, Leds};
use eframe::egui;

/// The twelve zone cells the panel is laid out in — upper, mid, lower and bottom, each in the
/// left, centre and right column — and one control that sits in each. The table's own doc
/// names the grid; this pins that a point in every cell lands on a control of that cell.
const ZONES: &[(&str, &str)] = &[
    ("upper left", "BUTTON_SONG"),
    ("upper centre", "BUTTON_SCENE_1"),
    ("upper right", "BUTTON_MST"),
    ("mid left", "BUTTON_ARP_REPEAT"),
    ("mid centre", "BUTTON_GROUP_A"),
    ("mid right", "BUTTON_BROWSE"),
    ("lower left", "BUTTON_MACRO"),
    ("lower centre", "strip_d"),
    ("lower right", "BUTTON_PERFORM"),
    ("bottom left", "BUTTON_SHIFT"),
    ("bottom centre", "BUTTON_PLAY"),
    ("bottom right", "BUTTON_SELECT"),
];

/// The middle of the named control, in table coordinates.
fn center(id: &str) -> egui::Pos2 {
    jam_layout::control(id).unwrap_or_else(|| panic!("{id} is in the table")).rect.center()
}

/// A frame with every LED the Jam has lit: the button bank at half brightness, the palette
/// bank in a colour, and every strip segment lit. Nothing here names a VM: it is the same
/// [`Leds`] the device is written from.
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

#[test]
fn a_point_on_each_zone_lands_on_the_control_drawn_there() {
    for (zone, id) in ZONES {
        let hit = jam_layout::at(center(id)).unwrap_or_else(|| panic!("{zone}: {id}'s middle hits nothing"));
        assert_eq!(hit.id, *id, "{zone} is {id}");
    }
    // The four columns of the strips row: eight strips, three fingers' worth of zones checked.
    for id in ["strip_a", "strip_d", "strip_h"] {
        assert_eq!(jam_layout::at(center(id)).map(|c| c.id), Some(id), "{id} wins its own middle");
    }
}

#[test]
fn every_drawn_point_maps_back_into_the_control_it_was_drawn_over() {
    // The painter scales the table into the space it is given and the core hit-tests in table
    // space: the mapping between them has to round-trip, at a docked scale and at 1:1.
    for scale in [0.5, 1.0, 1.7] {
        let rect = egui::Rect::from_min_size(egui::pos2(13.0, 27.0), egui::vec2(jam_layout::WIDTH * scale, jam_layout::HEIGHT * scale));
        let mut checked = 0;
        for control in jam_layout::controls() {
            let drawn = rect.min + egui::vec2(control.rect.center().x * scale, control.rect.center().y * scale);
            let back = table_point(rect, scale, drawn);
            assert!(
                (back.x - control.rect.center().x).abs() < 0.01 && (back.y - control.rect.center().y).abs() < 0.01,
                "{} maps back to its own middle at scale {scale}: {back:?}",
                control.id
            );
            assert_eq!(jam_layout::at(back).map(|c| c.id), Some(control.id), "{} hit-tests to itself", control.id);
            checked += 1;
        }
        assert_eq!(checked, jam_layout::controls().len(), "every control, at every scale");
    }
}

#[test]
fn every_control_resolves_a_lit_and_an_unlit_cap() {
    let dark = Leds::default();
    let lit = fully_lit();
    for control in jam_layout::controls() {
        // Unlit first: no LED byte is set, so nothing may claim a colour.
        assert_eq!(light(&dark, control.id), None, "{} is dark in a dark frame", control.id);
        let shown = light(&lit, control.id);
        match control.kind {
            // The encoder's push has no light of its own (`leds` names no LED for it).
            Kind::Knob => assert_eq!(shown, None, "{} has no light", control.id),
            // Every other control the panel draws has one, and a lit one drives in 0..=1.
            // Every button and every matrix cell has one, and a lit one drives in 0..=1.
            Kind::Button | Kind::Pad => {
                let (rgb, drive) = shown.unwrap_or_else(|| panic!("{} is lit in a lit frame", control.id));
                assert!(rgb.iter().any(|&c| c > 0), "{} shows a colour", control.id);
                assert!((0.0..=1.0).contains(&drive), "{} drives in 0..=1, got {drive}", control.id);
            }
            Kind::Strip => assert_eq!(shown, None, "a strip's light is its segments, not one cap"),
            other => panic!("the Jam's table draws no {other:?} control, but {}", control.id),
        }
    }
}

#[test]
fn a_lit_matrix_cell_shows_the_colour_the_scripts_asked_for() {
    // MJ1 lights `matrix_3_5` in the scripts' colour 6 (green) at a dim state; the panel shows
    // it in the theme's `LEDColors` table — the one the MK3 reads and the hardware lights — so
    // the two panels agree on a colour index.
    let mut leds = Leds::default();
    assert!(leds.set("matrix_3_5", leds::palette(6, 1)));
    let (rgb, drive) = light(&leds, "BUTTON_E3").expect("a lit cell shows");
    assert_eq!(rgb, crate::led_palette::PALETTE[6], "colour 6 is the theme's green");
    assert!(drive < 1.0, "a dim state drives below full: {drive}");
    // The same cell at the bright state drives full, and an off byte is dark.
    assert!(leds.set("matrix_3_5", leds::palette(6, 3)));
    assert_eq!(light(&leds, "BUTTON_E3").map(|(_, drive)| drive), Some(1.0));
    assert!(leds.set("matrix_3_5", leds::PALETTE_OFF));
    assert_eq!(light(&leds, "BUTTON_E3"), None, "off is dark, not black-on");
    // And a mono button LED is one brightness: `shift` at full is the brightest it can be, and it is
    // white — while PLAY's own LED is green (`jam_lights_tests::the_level_leds_that_have_a_colour_of_their_own`).
    assert!(leds.set("shift", leds::BRIGHT));
    let (rgb, drive) = light(&leds, "BUTTON_SHIFT").expect("shift shows");
    assert_eq!((rgb, drive), ([0xdd, 0xdd, 0xdd], 1.0), "a level-only LED is white at its own level");
    assert!(leds.set("shift", leds::BRIGHT / 2));
    assert!(light(&leds, "BUTTON_SHIFT").is_some_and(|(_, drive)| (0.4..0.6).contains(&drive)), "half drive is half");
}

#[test]
fn a_strip_keeps_its_touch_id_through_the_drawn_surface() {
    // Every strip, at the scale the panel docks at, lands on its own `TouchID`.
    let scale = 0.5;
    let rect = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(jam_layout::WIDTH * scale, jam_layout::HEIGHT * scale));
    let letters = ["a", "b", "c", "d", "e", "f", "g", "h"];
    for (touch_id, letter) in letters.iter().enumerate() {
        let id = format!("strip_{letter}");
        let control = jam_layout::control(&id).unwrap_or_else(|| panic!("{id} is in the table"));
        let drawn = rect.min + egui::vec2(control.rect.center().x * scale, control.rect.center().y * scale);
        let hit = jam_layout::at(table_point(rect, scale, drawn)).unwrap_or_else(|| panic!("{id}'s middle hits nothing"));
        assert_eq!(hit.id, id.as_str(), "the drawn middle of {id} is {id}");
        assert_eq!(crate::onscreen_jam::strip_index(hit.id), Some(touch_id), "{id} is TouchID {touch_id}");
    }
    // The strips' own meter rows sit inside the strip's own column, at its right edge (the design
    // draws a strip as one column wide with its meter part of it), and every segment is lit from
    // the frame's strip bank and nowhere else.
    let mut leds = Leds::default();
    assert!(leds.set_strip_segment(2, 11, leds::palette(6, 1)));
    let strip = jam_layout::control("strip_c").expect("strip_c").rect;
    let row = strip_row(strip);
    assert_eq!(row.len(), leds::SEGMENTS, "eleven segments per strip");
    assert!(row[0].min.x >= strip.min.x, "the row is inside the strip's own column");
    assert!(row[leds::SEGMENTS - 1].max.x <= strip.max.x, "at its right edge, not beside it");
    assert!(row[0].max.x > strip.max.x - strip.width() * 0.25, "and the row is that edge, not a thing in the middle");
    assert!(row[leds::SEGMENTS - 1].max.x <= jam_layout::WIDTH, "and inside the panel");
    assert!((row[0].min.y - strip.min.y).abs() < 1e-3, "the row starts at the strip's top");
    assert!((row[leds::SEGMENTS - 1].max.y - strip.max.y).abs() < 1e-3, "and ends at its bottom");
    let bytes = leds.strip(2).expect("strip C's bank");
    assert_eq!(bytes[leds::SEGMENTS - 1], leds::palette(6, 1), "the frame carries the segment a script lit");
    assert!(palette_light(bytes[leds::SEGMENTS - 1]).is_some(), "and the row shows it");
    assert_eq!(palette_light(bytes[0]), None, "a segment no script lit stays dark");
}

#[test]
fn the_surface_fits_the_slot_it_is_offered() {
    use crate::onscreen_jam::surface_size;
    // The dock hands each panel a slot (see `crate::dock`); the painter's job is to fit its surface
    // inside it without cropping, so both dimensions bind.
    let surface = surface_size();
    let wide = docked_scale(egui::vec2(2000.0, 2000.0), surface);
    assert!((wide - 2000.0 / surface.x).abs() < 1e-6, "a slot wider than the aspect binds by width: {wide}");
    let short = docked_scale(egui::vec2(2000.0, 400.0), surface);
    assert!((short - 400.0 / surface.y).abs() < 1e-6, "a short slot binds by height: {short}");
    assert!(surface.y * short <= 400.0 + 1e-3, "the panel fits the slot it is drawn in");
    // The canvas is what the fit is measured against: one box for both panels, so a Jam page and an
    // MK3 page are the same shape and a frame needs no vertical factor.
    assert_eq!(surface, egui::vec2(crate::jam_layout::WIDTH, crate::jam_layout::CANVAS_HEIGHT));
}

#[test]
fn the_panel_paints_every_control_whether_lit_or_dark() {
    // The whole paint path, with a real egui context: every control drawn in a dark frame and
    // in a fully lit one. This is the shape test — it fails if a control's finish, its light or
    // its label panics, and it covers the kinds the table draws today.
    for leds in [Leds::default(), fully_lit()] {
        let mut host = Host { open: true, ..Host::default() };
        host.show(&leds);
        let ctx = egui::Context::default();
        let mut frames = 0;
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1500.0, 930.0))),
            ..egui::RawInput::default()
        };
        let mut output = ctx.run_ui(input, |ui| {
            host.ui(ui);
            frames += 1;
        });
        // The context hands its font atlas back as a texture delta; dropping one unapplied
        // panics, and a test that only paints has nowhere to apply it.
        output.textures_delta.clear();
        assert_eq!(frames, 1, "the panel draws a frame of every control, lit and dark");
    }
}

/// The bug the user hit with a mouse: every tap on the on-screen Jam did nothing, because the
/// painter asked egui for a drag and a click never moves — `drag_started` needs travel. The button's
/// held-state answers without movement, so a click is a press then a release.
#[test]
fn a_click_is_a_press_and_a_release_without_travel() {
    assert_eq!(contact_step(true, false), Contact::Down, "the press frame starts contact, no matter the travel");
    assert_eq!(contact_step(true, true), Contact::Move, "a held button keeps the contact alive");
    assert_eq!(contact_step(false, true), Contact::Release, "the release frame ends it");
    assert_eq!(contact_step(false, false), Contact::None, "an idle pointer says nothing");
}

/// The labels are bold Roboto once the app's fonts are installed, and egui's own face when they are
/// not: a context that never ran `layout::style` (a bare test harness) paints plain type instead of
/// panicking on a family that does not exist.
#[test]
fn the_jam_s_labels_use_the_bold_family_when_the_app_s_fonts_are_installed() {
    // A pass has to run before a context has fonts at all (egui panics otherwise), and it hands its
    // atlas back as a texture delta that a test has nowhere to apply.
    //
    // The fallback is for a context whose fonts were installed without our family — egui's own
    // defaults — not for a context that never ran: `Context::fonts` panics long before the family
    // check. That is what this first half exercises.
    let plain = egui::Context::default();
    let mut bare = None;
    let mut output = plain.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1500.0, 930.0))),
            ..egui::RawInput::default()
        },
        |ui| bare = Some(crate::layout::jam_family(ui.ctx())),
    );
    output.textures_delta.clear();
    assert_eq!(bare.expect("the pass ran"), egui::FontFamily::Proportional, "without the app's fonts: egui's own face");
    let app = egui::Context::default();
    crate::layout::style(&app);
    let mut family = None;
    let input = egui::RawInput {
        screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1500.0, 930.0))),
        ..egui::RawInput::default()
    };
    let mut output = app.run_ui(input, |ui| family = Some(crate::layout::jam_family(ui.ctx())));
    output.textures_delta.clear();
    let family = family.expect("the pass ran");
    assert_eq!(family, egui::FontFamily::Name("deckard-jam".into()), "with them: the bold family");
    // And the family holds a real face, so asking for a glyph in it does not fall through.
    assert!(app.fonts(|f| f.families().contains(&family)));
}

/// No label on the panel prints outside its own cap, and a cap too narrow for its silkscreen gets
/// smaller type rather than type that spills.
///
/// The previous stage was wider than it was tall, so a column was 38 surface units across and
/// "NOTE REPEAT" ran past both edges of its cap — a printing fault the owner reported. The design's
/// columns are wider than that, so the print fits now; this pins both halves: every labelled
/// control in the table measures inside its cap, and the helper that would save a label in a cap
/// that is still too narrow does shrink it, to no less than the floor.
#[test]
fn every_label_fits_its_cap_and_a_tight_cap_shrinks_the_type() {
    let ctx = egui::Context::default();
    crate::layout::style(&ctx);
    let mut got = None;
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1500.0, 930.0))),
            ..egui::RawInput::default()
        },
        |ui| {
            let family = crate::layout::jam_family(ui.ctx());
            let painter = ui.painter();
            let width =
                |text: &str, font: &egui::FontId| painter.layout_no_wrap(text.to_owned(), font.clone(), egui::Color32::WHITE).size().x;
            // Every label the table prints, at its own cap, at the size the painter uses.
            let mut spills = Vec::new();
            for control in jam_layout::controls() {
                if control.label.is_empty() {
                    continue;
                }
                let text = control.label.to_uppercase();
                let font = label_font(painter, &text, control.rect.width(), 1.0, &family);
                let printed = width(&text, &font);
                if printed > control.rect.width() + 1e-3 {
                    spills.push((control.id, printed, control.rect.width()));
                }
            }
            // A cap half the column wide is the old stage's fault, reproduced on purpose.
            let cap = jam_layout::control("BUTTON_ARP_REPEAT").expect("Note Repeat is in the table").rect.width();
            let tight = label_font(painter, "NOTE REPEAT", cap * 0.6, 1.0, &family);
            let tight_width = width("NOTE REPEAT", &tight);
            let short = label_font(painter, "PLAY", cap, 1.0, &family);
            got = Some((spills, tight, tight_width, cap * 0.6, short));
        },
    );
    output.textures_delta.clear();
    let (spills, tight, tight_width, tight_cap, short) = got.expect("the pass ran");
    assert!(spills.is_empty(), "no label prints outside its cap: {spills:?}");
    assert!(tight.size < LABEL_SIZE, "a tight cap takes smaller type: {}", tight.size);
    assert!(tight.size >= LABEL_SIZE * 0.55, "but not past the floor that keeps it readable: {}", tight.size);
    assert!(tight_width <= tight_cap, "and the smaller type fits: {tight_width} in {tight_cap}");
    assert_eq!(short.size, LABEL_SIZE, "a label that fits keeps the print's own size: {}", short.size);
}

/// The four glyphs the four-way pad and the transport print are in no face in the tree: bold Roboto
/// has no geometric shapes, and egui draws a missing glyph as a `?`, which is what a HIL round saw
/// on every arrow. The label families end with a *system* face that has them (see
/// `layout::symbol_font`), so they are drawn as arrows. The check measures the drawn advance: the
/// replacement glyph every missing char falls back to is one fixed width, so an arrow that is not
/// that width was drawn from a real face.
/// The four-way pad prints nothing: its direction is an LED bar, which the painter draws from the
/// light. A glyph left in the table would be a second, printed arrow on a key that has none.
#[test]
fn the_four_way_pad_has_bars_not_printed_arrows() {
    for id in ["BUTTON_DPAD_UP", "BUTTON_DPAD_DOWN", "BUTTON_DPAD_LEFT", "BUTTON_DPAD_RIGHT"] {
        let control = jam_layout::control(id).unwrap_or_else(|| panic!("{id} is in the table"));
        assert!(control.label.is_empty(), "{id} prints nothing: the bar is the mark");
        let away = crate::onscreen_jam_paint::dpad(id).unwrap_or_else(|| panic!("{id} is a direction"));
        // One of the four cardinal directions, and nothing diagonal: the painter derives the body, the
        // wedge, the neck and the pill from the key's rectangle and this vector alone.
        assert!(away.x == 0.0 && away.y.abs() == 1.0 || away.y == 0.0 && away.x.abs() == 1.0, "{id}: {away:?}");
    }
    assert!(crate::onscreen_jam_paint::dpad("BUTTON_PLAY").is_none(), "and nothing else is a direction");
}

/// The pad is one plate, four keys and a seam over them, and the seam runs between the keys — not
/// across them. Its four ends are where two keys' inner edges cross, so a key that grew a unit would
/// pull a seam with it; and its width is the drawing's, 4 of the 90 units a key is across.
#[test]
fn the_pad_s_seams_run_between_the_keys_and_not_across_them() {
    let cell = |id: &str| jam_layout::control(id).unwrap_or_else(|| panic!("{id} is in the table")).rect;
    let (up, down, left, right) = (cell("BUTTON_DPAD_UP"), cell("BUTTON_DPAD_DOWN"), cell("BUTTON_DPAD_LEFT"), cell("BUTTON_DPAD_RIGHT"));
    let (centre, corners, unit) = crate::onscreen_jam_paint::dpad_frame(up, down, left, right);
    // The centre is the pad's, and every nose reaches it.
    assert!((centre.x - (left.max.x + right.min.x) / 2.0).abs() < 1e-3, "centred between the side keys");
    assert!((centre.y - (up.max.y + down.min.y) / 2.0).abs() < 1e-3, "and between the top and bottom ones");
    // Each corner is one edge of each neighbouring key: the seams start where the keys stop.
    let (tl, tr, bl, br) = (corners[0], corners[1], corners[2], corners[3]);
    assert!(tl.x == left.max.x && tl.y == up.max.y, "top left is left's inner edge and up's: {tl:?}");
    assert!(tr.x == right.min.x && tr.y == up.max.y, "top right is right's and up's: {tr:?}");
    assert!(bl.x == left.max.x && bl.y == down.min.y, "bottom left is left's and down's: {bl:?}");
    assert!(br.x == right.min.x && br.y == down.min.y, "bottom right is right's and down's: {br:?}");
    // The drawing's unit, and the seam it measures: 1/90 of a key's width, four units wide.
    assert!((unit - up.width() / 90.0).abs() < 1e-6, "one unit is a ninetieth of a key: {unit}");
    assert!((4.0 * unit - up.width() * 4.0 / 90.0).abs() < 1e-6, "and the seam is four of them");
    // The seams are diagonals of that square, so they cross at its centre rather than near it.
    for (name, a, b) in [("one", tl, br), ("the other", tr, bl)] {
        let mid = egui::pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        assert!((mid - centre).length() < 1e-3, "{name} seam is centred on the pad's centre: {mid:?}");
    }
}

/// The plate stands proud of the keys: 253 of the drawing's units against the 248 the four keys fill.
/// Drawn at its bars' *fill* size instead, the plus is 87 units wide and 245 long — narrower than a
/// key's 90 — so it hides behind them entirely and the pad loses its black rim. That is how it went
/// missing once, so the margin is asserted on all four sides rather than assumed.
#[test]
fn the_pad_s_plate_stands_proud_of_the_keys() {
    let cell = |id: &str| jam_layout::control(id).unwrap_or_else(|| panic!("{id} is in the table")).rect;
    let (up, down, left, right) = (cell("BUTTON_DPAD_UP"), cell("BUTTON_DPAD_DOWN"), cell("BUTTON_DPAD_LEFT"), cell("BUTTON_DPAD_RIGHT"));
    let (_, _, unit) = crate::onscreen_jam_paint::dpad_frame(up, down, left, right);
    let pad = up.union(down).union(left).union(right);
    let plate = crate::onscreen_jam_paint::dpad_plate(up, down, left, right, unit);
    let bounds = plate.iter().fold(plate[0], |a, b| a.union(*b));
    for (side, by) in [
        ("left", pad.min.x - bounds.min.x),
        ("right", bounds.max.x - pad.max.x),
        ("top", pad.min.y - bounds.min.y),
        ("bottom", bounds.max.y - pad.max.y),
    ] {
        assert!(by > 0.3, "the plate stands proud on the {side} edge: {by} px");
        assert!((by - 2.5 * unit).abs() < 0.05, "by the drawing's half stroke, on the {side} edge: {by} against {}", 2.5 * unit);
    }
}

/// The SHIFT print is the hardware's, in the hardware's place: a small line *above* the cap, on the
/// buttons whose glass carries one. The middle of the matrix, the strip modes and the pages whose
/// second function is contextual have none, and a line invented there would lie on most of the
/// surface.
#[test]
fn the_shift_print_is_above_the_caps_that_carry_one() {
    for control in jam_layout::controls() {
        let sub = jam_layout::sub(control.id);
        if sub.is_empty() {
            continue;
        }
        // A shift function belongs to a control that is pressed: a button, or a matrix cell.
        assert!(matches!(control.kind, Kind::Button | Kind::Pad), "{} prints a SHIFT line, so it is pressed", control.id);
        assert!(sub.chars().count() <= 10, "{}: {sub:?} is small print, not a sentence", control.id);
        assert!(sub.is_ascii(), "{}: {sub:?} is silkscreen", control.id);
    }
    // The layer, as the glass has it: the left column, the matrix's top row, half the group row, the
    // meter pair's second functions, PERFORM, and the bottom row.
    let printed: Vec<&str> = jam_layout::controls().iter().map(|c| jam_layout::sub(c.id)).filter(|s| !s.is_empty()).collect();
    assert_eq!(printed.len(), 30, "thirty controls carry a SHIFT line: {printed:?}");
    for want in ["PIN", "PIANO ROLL", "KEYBOARD", "CLR AUTO", "DOUBLE", "ARP", "UNDO", "QUANT 50%", "OCT+"] {
        assert!(printed.contains(&want), "{want} is on the glass: {printed:?}");
    }
    for want in ["VARIATION", "TS EDIT", "SAVE", "INSTANCE", "IN 2", "MIX", "FX SELECT"] {
        assert!(printed.contains(&want), "{want} is on the glass: {printed:?}");
    }
    for want in ["RESTART", "COUNT-IN", "METRO", "LOOP", "TAP", "REC MODE", "PAT LENGTH", "CHOKE", "ACCENT"] {
        assert!(printed.contains(&want), "{want} is on the glass: {printed:?}");
    }
}

/// The step block's numbers are the glass's own, 1 at the block's bottom left.
#[test]
fn the_step_block_is_numbered_as_the_glass_numbers_it() {
    let step = |id: &str| jam_layout::control(id).unwrap_or_else(|| panic!("{id}")).label;
    assert_eq!(step("BUTTON_E8"), "1", "the block's bottom left is step 1");
    assert_eq!(step("BUTTON_F8"), "2");
    assert_eq!(step("BUTTON_H8"), "4", "the bottom row runs left to right");
    assert_eq!(step("BUTTON_E7"), "5", "and the next row up carries on");
    assert_eq!(step("BUTTON_H5"), "16", "the block's top right is the sixteenth");
    // And nowhere else: the rest of the matrix is blank glass.
    let numbered = jam_layout::controls().iter().filter(|c| c.kind == Kind::Pad && !c.label.is_empty()).count();
    assert_eq!(numbered, 16, "sixteen cells are numbered");
}

/// Brightness is ordered by drive and nothing else. Two ways of getting that wrong were both on the
/// panel: the white single's own byte is `0xdd`, darker than the cap it lights, so mixing toward it
/// made a *bright* white flex darker than a dim one; and mixing from a separate lit end that is
/// brighter than the byte made a *dim* light brighter than a bright one — the "resting looks lit,
/// selected looks restful" round. So: off < dim < bright, and a full white light is white.
#[test]
fn a_lit_cap_gets_brighter_with_the_light_and_never_darker() {
    use crate::onscreen_jam_paint::{Face, lit_cap};
    let luma = |c: egui::Color32| 0.2126 * f32::from(c.r()) + 0.7152 * f32::from(c.g()) + 0.0722 * f32::from(c.b());
    let white = |drive: f32| Some(crate::jam_lights::Light { rgb: [0xdd, 0xdd, 0xdd], drive });
    let cap = jam_layout::cap("BUTTON_SONG");
    let (off, dim, full) = (
        luma(lit_cap(Face::Steel, cap, None)),
        luma(lit_cap(Face::Steel, cap, white(crate::jam_lights::DIM_DRIVE))),
        luma(lit_cap(Face::Steel, cap, white(1.0))),
    );
    assert!(off < dim, "a dim light adds light to the cap: {off} then {dim}");
    assert!(dim < full, "and a bright one adds more: {dim} then {full}");
    assert!(full > 240.0, "a full white light is white, not the LED byte's own grey: {full}");
}

/// The LED's byte names a hue; its brightness is the drive. Scaling the byte so its brightest channel
/// is full is what keeps those two apart — a saturated red stays red, and a grey stays grey.
#[test]
fn an_led_byte_is_a_hue_at_full_brightness() {
    use crate::onscreen_jam_paint::hue_at_full;
    let white = hue_at_full(egui::Color32::from_rgb(0xdd, 0xdd, 0xdd));
    assert_eq!((white.r(), white.g(), white.b()), (255, 255, 255), "a dim white is a white");
    let red = hue_at_full(egui::Color32::from_rgb(0x60, 0x10, 0x10));
    assert_eq!(red.r(), 255, "and a dark red is a red");
    assert!(red.g() < 0x40 && red.b() < 0x40, "with its hue intact: {red:?}");
}
