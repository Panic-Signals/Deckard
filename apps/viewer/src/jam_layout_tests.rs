//! The single geometry table's contract, with no device and no window: ids are unique and
//! on the surface, every button the Jam decodes is present under its `NI.HW` name, the
//! scene row, the group bank and the 8 x 8 matrix reproduce in order, no two controls
//! overlap, and a point lands on the control drawn under it.

use crate::jam_layout::{self, Kind};
use eframe::egui;

/// Both enclosures are 320mm wide, so both tables share one density: a Jam point is an MK3
/// point, and every affordance in shared scale-space — the corner grip above all — draws the
/// same size on both panels at the same window scale.
#[test]
fn the_jam_shares_the_mk3_s_density() {
    assert_eq!(crate::jam_layout::WIDTH, crate::mk3_layout::WIDTH, "one point is one point");
}
#[test]
fn every_control_has_a_unique_id_and_lies_on_the_surface() {
    let controls = jam_layout::controls();
    assert!(!controls.is_empty(), "the table is not empty");
    let mut ids: Vec<&str> = controls.iter().map(|c| c.id).collect();
    ids.sort_unstable();
    let before = ids.len();
    ids.dedup();
    assert_eq!(ids.len(), before, "control ids are unique");
    for c in controls {
        assert!(c.rect.min.x >= 0.0 && c.rect.min.y >= 0.0, "{} starts on the surface", c.id);
        assert!(c.rect.max.x <= jam_layout::WIDTH && c.rect.max.y <= jam_layout::HEIGHT, "{} ends on the surface", c.id);
        assert!(c.rect.width() > 0.0 && c.rect.height() > 0.0, "{} has a size", c.id);
    }
}

/// The panel's whole inventory: 64 matrix cells, 8 scenes, 8 groups, 8 strips, one
/// encoder, and every other button a single control.
#[test]
fn the_jam_s_controls_are_all_present() {
    let controls = jam_layout::controls();
    let count = |kind: Kind| controls.iter().filter(|c| c.kind == kind).count();
    assert_eq!(count(Kind::Strip), 8, "8 strips");
    assert_eq!(count(Kind::Knob), 1, "1 encoder");
    assert_eq!(controls.len(), 124, "64 matrix cells, 51 buttons, the encoder and eight strips");
    assert_eq!(count(Kind::Pad), 64, "64 matrix cells, each a pad");
    assert_eq!(count(Kind::Button), 51, "every other button");
}

/// Every button the Jam decodes reaches the table under the very constant the scripts
/// switch on, so neither painter needs a translation table.
#[test]
fn every_decoded_button_is_in_the_table_under_its_hw_name() {
    use crate::jam_map::{Args, to_call};
    use deckard_jam::deckard::Event;
    let mut drawn: Vec<&str> = Vec::new();
    for &(_, _, hid) in deckard_jam::deckard::BUTTONS {
        let Some(call) = to_call(&Event::Button(hid, true)) else { panic!("{hid} is decoded but dispatches no call") };
        let Args::Switch { button, .. } = call.args else { panic!("{hid} is a switch event but does not dispatch a switch") };
        // Two decoded buttons are not drawn controls. The encoder's cap touch rides
        // with the encoder the way the MK3's knob and jog touches ride with theirs,
        // and the footswitch is a jack, not a panel control.
        if button == "TOUCH_BROWSE" {
            assert_eq!(
                jam_layout::control("BUTTON_WHEEL").map(|c| c.kind),
                Some(Kind::Knob),
                "the encoder's touch rides with the encoder control"
            );
            continue;
        }
        if button == "FOOT_TIP" {
            continue;
        }
        assert!(jam_layout::control(button).is_some(), "{hid} is in the table as {button}");
        drawn.push(button);
    }
    // The check runs both ways: the table may not carry a button id the hardware
    // never sends, which is what a typo'd constant would look like.
    for control in jam_layout::controls() {
        if !control.id.starts_with("BUTTON_") {
            continue;
        }
        assert!(drawn.contains(&control.id), "{} is a button the Jam never sends", control.id);
    }
    assert_eq!(drawn.len(), 116, "every drawn button, the encoder's push included");
}

/// A strip is addressed by its `TouchID`, so the table's `strip_a`..`strip_h` are the
/// hardware's own 0..7 in order.
#[test]
fn the_eight_strips_are_the_eight_touch_ids() {
    use crate::jam_map::{Args, to_call};
    use deckard_jam::deckard::{Event, TouchKind};
    let letters = ["a", "b", "c", "d", "e", "f", "g", "h"];
    for (strip, letter) in letters.iter().enumerate() {
        let id = format!("strip_{letter}");
        let control = jam_layout::control(&id).unwrap_or_else(|| panic!("{id} is in the table"));
        assert_eq!(control.kind, Kind::Strip, "{id} draws as a strip");
        let event = Event::Touch { strip: strip as u8, kind: TouchKind::Touched, pos: 0.5, dual: None };
        let Some(call) = to_call(&event) else { panic!("{id} answers no touch call") };
        assert!(matches!(call.args, Args::Touch { id: touch, .. } if touch == strip as i64), "{id} is TouchID {strip}");
    }
}

/// The scene row runs 1 to 8 left to right, all on one line.
#[test]
fn the_scene_row_runs_one_to_eight() {
    let mut previous: Option<jam_layout::Control> = None;
    for n in 1..=8 {
        let id = format!("BUTTON_SCENE_{n}");
        let scene = *jam_layout::control(&id).unwrap_or_else(|| panic!("{id} is in the table"));
        if let Some(before) = previous {
            assert!(scene.rect.min.x > before.rect.min.x, "{id} is right of the scene before it");
            assert!((scene.rect.min.y - before.rect.min.y).abs() < 1e-3, "{id} shares the scene row");
            assert!((scene.rect.width() - before.rect.width()).abs() < 1e-3, "{id} is the same width");
        }
        previous = Some(scene);
    }
}

/// The group bank runs **A to H left to right**, on the matrix's own track: group A is the
/// leftmost button, and it stands over matrix column A.
///
/// This reverses what this table first carried. That version put H on the left, transcribed from
/// the design `Jamini.figcraft` (its group row's nodes are `Grp H` … `Grp A`) — and the
/// transcription was wrong, twice over. The design's own frame is mirrored (its `Group Buttons`
/// carries a -1 x scale), so its node order reads the opposite way on the glass; and control
/// *order* is the hardware's to decide, not the design's. The hardware says A first: MJ1's
/// `JamControllerBase.GROUP_BUTTONS` is the array `{BUTTON_GROUP_A … BUTTON_GROUP_H}`
/// (`JamControllerBase.lua:46-55`), `setupButtonHandlers` gives each button its array index as
/// the group (`:232-235`), and `PageJam:onGroupButton` adds the bank offset to that index and
/// takes `Groups:at(GroupIndex - 1)` (`PageJam.lua:168-178`) — so index 1, the leftmost button,
/// selects the first group, A. `deckard_jam`'s decoder banks the group LEDs 72-79 in that same
/// order (`crates/jam/src/lib.rs:163-170`). A HIL round with the Jam on the desk settled it:
/// pressing the leftmost group button selects group A, and the panel had the bank backwards.
/// The track, the widths and the button ids are unchanged; only which letter sits in which slot
/// moves, and it now runs with the hardware.
#[test]
fn the_group_row_runs_a_to_h() {
    let mut previous: Option<jam_layout::Control> = None;
    for letter in ["A", "B", "C", "D", "E", "F", "G", "H"] {
        let id = format!("BUTTON_GROUP_{letter}");
        let group = *jam_layout::control(&id).unwrap_or_else(|| panic!("{id} is in the table"));
        assert_eq!(group.label, letter, "{id} prints its own letter");
        if let Some(before) = previous {
            assert!(group.rect.min.x > before.rect.min.x, "{id} is right of the group before it");
            assert!((group.rect.min.y - before.rect.min.y).abs() < 1e-3, "{id} shares the group row");
        }
        // The bank is the matrix's track, walked left to right: the button in the nth slot stands
        // over the nth matrix column from the left, which for this bank is its own letter.
        let cell = jam_layout::control(&format!("BUTTON_{letter}1")).expect("matrix cell");
        assert!((group.rect.min.x - cell.rect.min.x).abs() < 1e-3, "{id} stands over column {letter}");
        assert!((group.rect.width() - cell.rect.width()).abs() < 1e-3, "{id} is a matrix column wide");
        previous = Some(group);
    }
}

/// The matrix is one 8 x 8 block: columns A-H left to right, rows 1-8 top to bottom, one
/// pitch across and one down, and no cell outside it. The percentages are quoted to three
/// decimals, so a step reproduces to within a twentieth of a surface unit rather than
/// exactly: the last row's step differs from the others by 0.001% of the height.
#[test]
fn the_matrix_is_eight_by_eight() {
    let eps = 0.05;
    let letters = ["A", "B", "C", "D", "E", "F", "G", "H"];
    let mut cells = 0;
    for (col, letter) in letters.iter().enumerate() {
        let mut above: Option<jam_layout::Control> = None;
        for row in 1..=8 {
            let id = format!("BUTTON_{letter}{row}");
            let cell = *jam_layout::control(&id).unwrap_or_else(|| panic!("{id} is in the table"));
            assert_eq!(cell.kind, Kind::Pad, "{id} draws as a pad, the decoder's own kind for a cell");
            // The same row number across the matrix shares a line.
            let first = jam_layout::control(&format!("BUTTON_A{row}")).expect("column A");
            assert!((cell.rect.min.y - first.rect.min.y).abs() < 1e-3, "{id} shares row {row}");
            // The same column letter down the matrix shares a line.
            let top = jam_layout::control(&format!("BUTTON_{letter}1")).expect("row 1");
            assert!((cell.rect.min.x - top.rect.min.x).abs() < 1e-3, "{id} sits in column {letter}");
            if let Some(before) = above {
                assert!(cell.rect.min.y > before.rect.min.y, "{id} is below the cell above it");
            }
            // One pitch down the column, and one pitch across the row.
            if row > 1 {
                let up = jam_layout::control(&format!("BUTTON_{letter}{}", row - 1)).expect("cell above");
                let base = jam_layout::control(&format!("BUTTON_{letter}2")).expect("row 2");
                let first = jam_layout::control(&format!("BUTTON_{letter}1")).expect("row 1");
                assert!(
                    (cell.rect.min.y - up.rect.min.y - (base.rect.min.y - first.rect.min.y)).abs() < eps,
                    "{id} steps the matrix's row pitch"
                );
            }
            if col > 0 {
                let left = jam_layout::control(&format!("BUTTON_{}{row}", letters[col - 1])).expect("cell left");
                let base = jam_layout::control(&format!("BUTTON_B{row}")).expect("column B");
                let first = jam_layout::control(&format!("BUTTON_A{row}")).expect("column A");
                assert!(
                    (cell.rect.min.x - left.rect.min.x - (base.rect.min.x - first.rect.min.x)).abs() < eps,
                    "{id} steps the matrix's column pitch"
                );
            }
            above = Some(cell);
            cells += 1;
        }
    }
    assert_eq!(cells, 64, "64 matrix cells");
    // Column A's top cell sits directly under the scene row's first button.
    let a1 = jam_layout::control("BUTTON_A1").expect("A1");
    let scene1 = jam_layout::control("BUTTON_SCENE_1").expect("scene 1");
    assert!((a1.rect.min.x - scene1.rect.min.x).abs() < 1e-3, "A1 sits under scene 1");
    assert!(a1.rect.min.y > scene1.rect.max.y, "the matrix starts below the scene row");
}

#[test]
fn a_point_lands_on_the_control_under_it() {
    let cell = jam_layout::control("BUTTON_D4").expect("D4");
    let hit = jam_layout::at(cell.rect.center()).expect("D4's centre hits");
    assert_eq!(hit.id, "BUTTON_D4", "the centre of D4 lands on D4");
    // The encoder is one control: its middle is the encoder, not a button beside it.
    let encoder = jam_layout::control("BUTTON_WHEEL").expect("BUTTON_WHEEL");
    let hit = jam_layout::at(encoder.rect.center()).expect("the encoder's centre hits");
    assert_eq!(hit.id, "BUTTON_WHEEL", "the encoder wins its own middle");
    // A strip's middle is the strip.
    let strip = jam_layout::control("strip_e").expect("strip_e");
    let hit = jam_layout::at(strip.rect.center()).expect("strip E's centre hits");
    assert_eq!(hit.id, "strip_e", "the strip wins its own middle");
    // The panel's outer margin is no control's: between controls is nothing.
    let gap = egui::pos2(jam_layout::WIDTH - 2.0, 2.0);
    assert!(jam_layout::at(gap).is_none(), "a point in the margin hits nothing");
}

/// The Jam's encoder is the MK3's jog: one wheel across both panels, so a hand that turns one
/// turns the other the same distance. Both tables share a width and a density (`one point is one
/// point`), so matching surface units is matching the size on screen.
#[test]
fn the_encoder_is_the_mk3_jog_s_size() {
    let enc = jam_layout::control("BUTTON_WHEEL").expect("BUTTON_WHEEL").rect;
    let jog = crate::mk3_layout::control("jog").expect("jog").rect;
    assert!((enc.width() - jog.width()).abs() < 0.5, "the encoder is {} wide against the jog's {}", enc.width(), jog.width());
    assert!((enc.height() - jog.height()).abs() < 0.5, "the encoder is {} high against the jog's {}", enc.height(), jog.height());
    // And it keeps the surface's edge and its own middle.
    assert!(enc.max.x <= jam_layout::WIDTH && enc.max.y <= jam_layout::HEIGHT, "the encoder ends on the surface");
    assert_eq!(jam_layout::at(enc.center()).map(|c| c.id), Some("BUTTON_WHEEL"), "the wheel still wins its own middle");
}

/// A press always names exactly the control drawn there, so no two controls may stack.
#[test]
fn no_two_controls_overlap() {
    let controls = jam_layout::controls();
    for (i, a) in controls.iter().enumerate() {
        for b in &controls[i + 1..] {
            assert!(!a.rect.intersects(b.rect), "{} overlaps {}", a.id, b.id);
        }
    }
}

#[test]
fn as_json_carries_the_same_table_the_painter_reads() {
    let json = jam_layout::as_json();
    assert_eq!(json["width"], jam_layout::WIDTH, "the page learns the panel's width");
    assert_eq!(json["height"], jam_layout::HEIGHT, "the page learns the panel's height");
    let list = json["controls"].as_array().expect("controls is a list");
    assert_eq!(list.len(), jam_layout::controls().len(), "one JSON row per control");
    let scene = list.iter().find(|c| c["id"] == "BUTTON_SCENE_3").expect("scene 3 in JSON");
    assert_eq!(scene["kind"], "button", "kinds serialise lowercase");
    assert_eq!(scene["cap"], "rgb", "the scene row carries the dark cap");
    assert_eq!(scene["label"], "3", "the scene row prints its number");
    assert!(scene["rect"]["w"].as_f64().unwrap_or(0.0) > 0.0, "rects carry x, y, w, h");
    let group = list.iter().find(|c| c["id"] == "BUTTON_GROUP_C").expect("group C in JSON");
    assert_eq!(group["cap"], "rgb", "the group bank carries the dark cap");
    let cell = list.iter().find(|c| c["id"] == "BUTTON_B7").expect("B7 in JSON");
    assert_eq!(cell["cap"], "rgb", "the matrix carries the dark cap");
    let strip = list.iter().find(|c| c["id"] == "strip_a").expect("strip A in JSON");
    assert_eq!(strip["kind"], "strip", "strips serialise as strips");
    let encoder = list.iter().find(|c| c["id"] == "BUTTON_WHEEL").expect("the encoder in JSON");
    assert_eq!(encoder["kind"], "knob", "the encoder draws as a knob");
    let tempo = list.iter().find(|c| c["id"] == "BUTTON_TEMPO").expect("Tempo in JSON");
    assert_eq!(tempo["cap"], "silicon", "a plain button carries the default silicon cap");
}

/// The matrix is drawn in the order the hardware reports it, and that order is the only
/// authority for its orientation — not a fork stylesheet's DOM order.
///
/// `deckard_jam::deckard::BUTTONS` reports `matrix_1_1`, `matrix_1_2` … `matrix_1_8`, `matrix_2_1` …: the
/// column index runs inside a report and the row index steps between them, so the device's first
/// row is reported left to right before its second. Read down the glass that is row 1 at the top
/// and columns A-H left to right, which is exactly what this table draws — so the panel is not
/// mirrored the way the MK3's pads were (`crates/mk3/src/lib.rs:141` numbers pads bottom-up,
/// `(3 - row_from_top) * 4 + col + 1`, and the fork's CSS had them top-down).
///
/// The Jam's driver documents that which side of the glass is row 1 is still a hardware question
/// (`docs/epics/jam-support/work-items/01-driver-decode.md`): this test pins the table to the
/// report order, so if the HIL gate ever settles the other way the failure is here rather than in
/// a painter nobody tests.
#[test]
fn the_matrix_is_drawn_in_the_order_the_hardware_reports_it() {
    use deckard_jam::deckard::{BUTTONS, Event};
    // The device's own order, through the decoder's own mapping: each matrix hid name to the
    // script constant the panel draws under.
    let reported: Vec<&str> = BUTTONS
        .iter()
        .filter(|&&(_, _, hid)| hid.starts_with("matrix_"))
        .map(|&(_, _, hid)| {
            crate::jam_map::to_switch(&Event::Button(hid, true)).unwrap_or_else(|| panic!("{hid} maps to no switch constant"))
        })
        .collect();
    assert_eq!(reported.len(), 64, "the device reports 64 matrix cells");
    // The table's own geometric order: the same walk, top to bottom and left to right, read off
    // the rects rather than off the table's source order.
    let mut drawn: Vec<&jam_layout::Control> = jam_layout::controls().iter().filter(|c| c.kind == Kind::Pad && is_matrix(c.id)).collect();
    drawn.sort_by(|a, b| {
        // Rows first (a shared top), then columns: the pitch is not uniform, so a comparison with
        // an epsilon is a rank by band, not a raw float sort.
        let row = |c: &jam_layout::Control| (c.rect.min.y * 100.0).round() as i64;
        let col = |c: &jam_layout::Control| (c.rect.min.x * 100.0).round() as i64;
        row(a).cmp(&row(b)).then(col(a).cmp(&col(b)))
    });
    let drawn: Vec<&str> = drawn.iter().map(|c| c.id).collect();
    assert_eq!(drawn, reported, "the panel draws the matrix in the order the hardware reports it");
    // And the shape that order implies: pad-like cell 1 of the device's first row is at the top
    // left, its last row at the bottom, which is a top-down reading and not a mirror.
    let (a1, h8) = (jam_layout::control("BUTTON_A1").expect("A1"), jam_layout::control("BUTTON_H8").expect("H8"));
    assert!(a1.rect.min.x < h8.rect.min.x, "A1 is left of H8");
    assert!(a1.rect.min.y < h8.rect.min.y, "the device's first reported row is at the top");
}

/// Whether an id is a matrix cell: one column letter and one row digit, `A1`..`H8`.
fn is_matrix(id: &str) -> bool {
    let rest = id.strip_prefix("BUTTON_").unwrap_or(id).as_bytes();
    rest.len() == 2 && rest[0].is_ascii_uppercase() && rest[1].is_ascii_digit()
}

/// One width for every column of the grid and every strip: the scene row, the matrix, the group
/// bank, the strips and the transport row are one lattice of eight columns, and a column that is
/// wider than the one beside it reads as a panel drawn by eye rather than measured. The pitch
/// carries the gap, so this is a statement about `rect.width()` alone — the existing tests pin the
/// step, which is a different fact and can be uniform while the widths are not.
///
/// Column A is the reference: whatever the strip row and the edge columns are measured at, the
/// other seven columns and the eight strips are measured at the same width.
#[test]
fn every_column_and_every_strip_is_one_width() {
    let width = |id: &str| jam_layout::control(id).unwrap_or_else(|| panic!("{id} is in the table")).rect.width();
    let reference = width("BUTTON_A1");
    assert!(reference > 0.0, "column A has a width");
    // The panel is ten columns wide, and they are all the same width: the left column's buttons,
    // the grid, the right column's buttons — the design measures every one of them at 7.514% of
    // the panel, which is what "all columns must match the edge widths" asks for.
    for id in [
        "BUTTON_SONG",
        "BUTTON_STEP",
        "BUTTON_DUPLICATE",
        "BUTTON_MACRO",
        "BUTTON_SHIFT",
        "BUTTON_ARP_REPEAT",
        "BUTTON_PERFORM",
        "BUTTON_SWING",
        "BUTTON_BROWSE",
        "BUTTON_SELECT",
    ] {
        assert!((width(id) - reference).abs() < 1e-3, "{id} is a column wide too: {} vs {reference}", width(id));
    }
    let letters = ["A", "B", "C", "D", "E", "F", "G", "H"];
    for (column, letter) in letters.iter().enumerate() {
        // The matrix: every cell of every column.
        for row in 1..=8 {
            let id = format!("BUTTON_{letter}{row}");
            assert!((width(&id) - reference).abs() < 1e-3, "{id} is column {letter}'s width: {} vs {reference} at column A", width(&id));
        }
        // The rows that share the matrix's track: scenes, groups, transport, and the strips.
        for (row, id) in [
            ("scene", format!("BUTTON_SCENE_{}", column + 1)),
            ("group", format!("BUTTON_GROUP_{letter}")),
            ("transport", format!("BUTTON_{}", ["PLAY", "RECORD", "ARROW_LEFT", "ARROW_RIGHT", "TEMPO", "GRID", "SOLO", "MUTE"][column])),
            ("strip", format!("strip_{}", letter.to_lowercase())),
        ] {
            assert!((width(&id) - reference).abs() < 1e-3, "the {row} row's {id} is a column wide: {} vs {reference}", width(&id));
        }
    }
}

/// The four-way pad is the left column's next control, not a shape beside it: its track is centred
/// on the column's own axis, and the four cells are one regular 3 x 3 grid.
///
/// The print's frame is hand-measured, and the transcription from it was 0.48 short of centred with
/// two different horizontal gaps — visible as a cluster that hangs right of the buttons above and
/// below it. The axis is the column's, so the fix is the column's width, not a hand-tuned offset.
/// The four-way pad as the moulding is drawn: four separate keys in a plus, every one of them wider
/// across its travel than deep along it — up and down wider than they are tall, left and right
/// taller than they are wide — the track centred on the column above, and no two of them touching,
/// which is what leaves the diagonal gaps and the small gap at the centre.
#[test]
fn the_four_way_sits_on_the_column_axis() {
    let column = jam_layout::control("BUTTON_DUPLICATE").expect("the column");
    let axis = column.rect.center().x;
    let cell = |id: &str| jam_layout::control(id).unwrap_or_else(|| panic!("{id} is in the table")).rect;
    let (up, left, right, down) = (cell("BUTTON_DPAD_UP"), cell("BUTTON_DPAD_LEFT"), cell("BUTTON_DPAD_RIGHT"), cell("BUTTON_DPAD_DOWN"));

    let track = egui::Rect::from_min_max(egui::pos2(left.min.x, up.min.y), egui::pos2(right.max.x, down.max.y));
    assert!((track.center().x - axis).abs() < 1e-3, "the track is centred on the column: {} against {axis}", track.center().x);
    assert!(up.max.y < track.center().y && track.center().y < down.min.y, "the track's middle falls in the gap between up and down");

    // The drawing's own proportions, in surface units: the pad is one square of 248, each body 90
    // across by 77.687 deep with a 1.313 gap between neighbours. So a key is wider across its travel
    // than deep along it, which makes the up and down keys wider than they are tall and the left and
    // right keys taller than they are wide — two faces of one rule, not a portrait/landscape split.
    for (name, r) in [("up", up), ("down", down)] {
        assert!((r.width() - up.width()).abs() < 1e-3 && (r.height() - up.height()).abs() < 1e-3, "{name} is the up key's size");
        assert!(r.width() > r.height(), "{name} is wider across its travel than deep along it");
    }
    for (name, r) in [("left", left), ("right", right)] {
        assert!((r.width() - left.width()).abs() < 1e-3 && (r.height() - left.height()).abs() < 1e-3, "{name} is the left key's size");
        assert!(r.height() > r.width(), "{name} is wider across its travel than deep along it");
    }
    // The four bodies fill the pad's square between them: 2 deep + 2 gaps + 1 across, on both axes,
    // with the same gap agreeing on both — the drawing's one measurement, not two hand-tuned ones.
    let (gap_x, gap_y) = (up.min.x - left.max.x, left.min.y - up.max.y);
    assert!((gap_x - (right.min.x - up.max.x)).abs() < 1e-3, "one horizontal gap: {gap_x}");
    assert!((gap_y - (down.min.y - left.max.y)).abs() < 1e-3, "one vertical gap: {gap_y}");
    // In surface units, so the stage's two axes cannot hide a mismatch: the drawing's 248-unit square
    // is the pad itself, so one of its units is its width over 248, and the gap it measures is 1.313.
    let (x_span, y_span) = (right.max.x - left.min.x, down.max.y - up.min.y);
    let unit = x_span / 248.0;
    assert!((gap_x - 1.313 * unit).abs() < 0.05, "the drawing's horizontal gap, at this scale: {gap_x}");
    assert!((gap_y - 1.313 * unit).abs() < 0.05, "the drawing's vertical gap, at this scale: {gap_y}");
    // And the bodies and their gaps account for the whole square on both axes — nothing is left over
    // for a hand-tuned offset to hide in.
    assert!((x_span - (left.width() * 2.0 + gap_x * 2.0 + up.width())).abs() < 1e-3, "the pad's width is its bodies'");
    assert!((y_span - (up.height() * 2.0 + gap_y * 2.0 + left.height())).abs() < 1e-3, "and its height is theirs");
    assert!((y_span - x_span).abs() < 0.02 * x_span, "and it is a square to within the two axes: {x_span} by {y_span}");

    // Apart, not touching: the diagonal gaps, and the hole the four leave between them.
    let pairs = [("left", "up", left, up), ("up", "right", up, right), ("left", "down", left, down), ("right", "down", right, down)];
    for (a, b, ra, rb) in pairs {
        assert!(!ra.intersects(rb), "{a} and {b} clear each other");
    }
    // And the diagonal gaps the moulding has: the side keys clear the column, the column clears the
    // side keys above and below, and the four leave the small hole at the centre that they point into.
    assert!(left.max.x < up.min.x, "a gap between the left key and the column");
    assert!(up.max.x < right.min.x, "and between the column and the right key");
    assert!(up.max.y < left.min.y && left.max.y < down.min.y, "a gap above and below the side keys");
}

/// The pad's lowest point is the matrix's lowest row. What hangs lowest is not the down key but the
/// plate standing 2.5 of the drawing's units proud of it, so that is what is measured. The pad used to
/// end 10 px under the matrix, which reads as a control standing in a column of its own rather than as
/// one facing the grid beside it.
#[test]
fn the_four_way_ends_where_the_matrix_ends() {
    let cell = |id: &str| jam_layout::control(id).unwrap_or_else(|| panic!("{id} is in the table")).rect;
    let (up, down, left, right) = (cell("BUTTON_DPAD_UP"), cell("BUTTON_DPAD_DOWN"), cell("BUTTON_DPAD_LEFT"), cell("BUTTON_DPAD_RIGHT"));
    let (centre, _, unit) = crate::onscreen_jam_paint::dpad_frame(up, down, left, right);
    let rim = centre.y + 126.5 * unit;
    let last_row = cell("BUTTON_A8").union(cell("BUTTON_H8"));
    assert!((rim - last_row.max.y).abs() < 1.0, "the pad's rim meets the matrix's last row: {rim} against {}", last_row.max.y);
    assert!(rim > down.max.y, "and the rim hangs below the down key, which is what makes it the lowest point");
}

/// Every control is hit where it is drawn, at every scale the window can be dragged to — including a
/// window whose ratio is not the panel's, where the surface letterboxes.
///
/// The panel is a picture scaled to its window, so a shape and its hit box are the same rectangle put
/// through the same transform. A press that lands on the left or the bottom of a shape and finds
/// nothing is that transform disagreeing with itself, and the four corners are where it shows first.
#[test]
fn a_press_lands_on_its_control_at_any_scale() {
    use crate::onscreen_jam::Host;
    use eframe::egui;
    use egui_kittest::Harness;

    let surface = crate::onscreen_jam::surface_size();
    let mut leds = deckard_jam::deckard::leds::Leds::default();
    leds.set("play", deckard_jam::deckard::leds::BRIGHT);
    for window in [surface * 0.6, surface, surface * 1.37, surface * 1.9, egui::vec2(1600.0, 700.0), egui::vec2(900.0, 1400.0)] {
        let mut host = Host::default();
        host.open = true;
        host.show(&leds);
        let mut h = Harness::builder().with_size(window).build_ui_state(|ui, host: &mut Host| host.ui(ui), host);
        h.run_steps(3);
        let (rect, scale) = h.state().drawn.expect("the panel drew");
        assert!(scale > 0.0);
        // The surface fits inside the window: the drawing never runs off the edge it was given.
        assert!(rect.width() <= window.x + 0.5 && rect.height() <= window.y + 0.5, "the surface fits at {window:?}: {rect:?}");
        for control in crate::jam_layout::controls() {
            // The centre, the four corners and four edge midpoints, a point and a half inside.
            let r = control.rect;
            let inset = 1.5;
            let probes = [
                r.center(),
                r.left_top() + egui::vec2(inset, inset),
                r.right_top() + egui::vec2(-inset, inset),
                r.left_bottom() + egui::vec2(inset, -inset),
                r.right_bottom() + egui::vec2(-inset, -inset),
                r.center_top() + egui::vec2(0.0, inset),
                r.center_bottom() - egui::vec2(0.0, inset),
                r.left_center() + egui::vec2(inset, 0.0),
                r.right_center() - egui::vec2(inset, 0.0),
            ];
            for t in probes {
                let p = rect.min + egui::vec2(t.x * scale, t.y * scale);
                h.hover_at(p);
                h.run_steps(2);
                h.drag_at(p);
                h.run_steps(2);
                h.drop_at(p);
                h.run_steps(2);
                h.state_mut().events();
                // The panel records what the press found; ask the table the same question the
                // panel asked, in the same coordinates, and demand the same answer.
                let found = crate::jam_layout::at(crate::onscreen_jam_paint::table_point(rect, scale, p));
                assert_eq!(
                    found.map(|c| c.id),
                    Some(control.id),
                    "at window {window:?} (scale {scale}, surface at {rect:?}) the point {t:?} inside {} is {}",
                    control.id,
                    found.map(|c| c.id).unwrap_or("nothing")
                );
            }
        }
    }
}

/// The served page's dressing is the painter's dressing: meter bars and strip rows read the
/// same sizes on the panel and in the browser because both read this table, never a copy.
#[test]
fn the_table_serves_the_dressing_the_painters_share() {
    let dressing = &jam_layout::as_json()["dressing"];
    for (key, want) in [
        ("segW", jam_layout::SEGMENT_W),
        ("segGap", jam_layout::SEGMENT_GAP),
        ("meterH", jam_layout::METER_HEIGHT),
        ("meterGap", jam_layout::METER_GAP),
        ("meterFoot", jam_layout::METER_FOOT),
        ("stripBarGap", jam_layout::STRIP_BAR_GAP),
        ("rulePitch", jam_layout::STRIP_RULE_PITCH),
        ("ruleHeight", jam_layout::STRIP_RULE_HEIGHT),
    ] {
        assert_eq!(dressing[key].as_f64().unwrap(), want as f64, "the page and the painter share {key}");
    }
    assert_eq!(dressing["meterSegments"].as_u64().unwrap(), deckard_jam::map::METER_HEIGHT as u64, "meters count what the hardware lights");
    assert_eq!(
        dressing["stripSegments"].as_u64().unwrap(),
        deckard_jam::deckard::leds::SEGMENTS as u64,
        "strips count what the wire carries"
    );
}
