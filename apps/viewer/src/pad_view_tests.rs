//! The pattern editor's Audition and Pad view (`pad_view.rs`, `layout/pad_view.rs`).

use crate::App;
use crate::pad_view::PadAct;
use crate::tests::blank_harness;
use eframe::egui::{self, Event, PointerButton, Pos2, Rect};
use egui_kittest::Harness;

type H = Harness<'static, App>;

/// A rect the layout noted by `name` (`layout::note_rect`).
fn noted(h: &H, name: &str) -> Option<Rect> {
    h.ctx.data(|d| d.get_temp(crate::layout::header_rect(name)))
}

fn button(h: &mut H, pos: Pos2, pressed: bool) {
    h.hover_at(pos);
    h.step();
    h.event(Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Default::default() });
    h.run_steps(2);
}

fn click(h: &mut H, pos: Pos2) {
    button(h, pos, true);
    button(h, pos, false);
}

/// The pattern editor on a new project with a pattern, in the drum grid.
fn editor() -> H {
    let mut h = blank_harness(false);
    h.state_mut().piano_roll = false;
    h.state().doc.as_ref().unwrap().borrow_mut().add_pattern(0, 0, "Pattern 1").unwrap();
    h.run_steps(3);
    h
}

fn grid(h: &H) -> Rect {
    h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-grid"))).expect("grid drawn")
}

/// Whether a note can be held here: not on a machine with no audio output, where
/// there's nothing to tell from a press that holds none.
fn audio(h: &mut H) -> bool {
    h.state_mut().hold_pitch(0, 0, 60);
    let held = h.state().held.is_some();
    h.state_mut().release_held();
    held
}

/// What pressing at `pos` holds (let go again after).
fn press_holds(h: &mut H, pos: Pos2) -> Option<(usize, usize, i64)> {
    button(h, pos, true);
    let held = h.state().held;
    button(h, pos, false);
    held
}

/// The app with a new project.
fn app() -> App {
    let mut app = App::default();
    app.new_project();
    app
}

/// On Focus (On Trigger, Pinned) is one value: the Pad view sets what the controllers
/// read, and a controller's Focus knob sets what the Pad view shows.
#[test]
fn pinned_focus_is_one_value_for_the_window_and_the_controllers() {
    let mut app = app();
    assert!(!app.surface_view().focus_pinned, "On Trigger by default");
    app.pad_act(PadAct::FocusPinned(true));
    assert!(app.surface_view().focus_pinned, "the window's choice reaches the controller");
    app.surface_act(deckard_surface::Action::FocusPinned(false));
    assert!(!app.settings.focus_pinned, "the controller's knob reaches the window");
}

#[test]
fn the_speaker_button_switches_audition() {
    let mut h = editor();
    let at = noted(&h, "audition button").expect("the speaker button").center();
    click(&mut h, at);
    assert!(!h.state().settings.audition);
    click(&mut h, at);
    assert!(h.state().settings.audition);
}

/// A sound's row plays the sound at its base key while pressed, with Audition on;
/// with it off neither the row nor its number does.
#[test]
fn a_sound_plays_when_clicked_only_with_audition_on() {
    let mut h = editor();
    h.state()
        .doc
        .as_ref()
        .unwrap()
        .borrow_mut()
        .set("Base Key", deckard_doc::Target::Sound(0, 1), "base_key", mxprj::decode::Value::Int(62))
        .unwrap();
    let g = grid(&h);
    let (name, number) = (Pos2::new(g.left() - 80.0, g.top() + 36.0), Pos2::new(g.left() - 165.0, g.top() + 36.0));
    if audio(&mut h) {
        assert_eq!(press_holds(&mut h, name), Some((0, 1, 62)), "the sound, at its base key");
    }
    click(&mut h, name);
    assert_eq!(h.state().sound, 1, "and it's focused");
    h.state_mut().settings.audition = false;
    assert_eq!(press_holds(&mut h, name), None);
    assert_eq!(press_holds(&mut h, number), None, "nor its number");
}

#[test]
fn a_note_previews_only_with_audition_on() {
    let mut h = editor();
    h.state_mut().mouse = crate::layout::MouseMode::Draw;
    let g = grid(&h);
    let note = Pos2::new(g.left() + 10.0, g.top() + 12.0);
    if audio(&mut h) {
        assert_eq!(press_holds(&mut h, note), Some((0, 0, 60)));
    }
    h.state_mut().settings.audition = false;
    assert_eq!(press_holds(&mut h, Pos2::new(g.left() + 60.0, g.top() + 12.0)), None);
}

/// The piano roll's keys are an instrument, not a preview: they play with Audition off.
#[test]
fn the_piano_rolls_keys_play_with_audition_off() {
    let mut h = editor();
    h.state_mut().piano_roll = true;
    h.state_mut().settings.audition = false;
    h.run_steps(3);
    let g = grid(&h);
    if audio(&mut h) {
        assert!(press_holds(&mut h, Pos2::new(g.left() - 10.0, g.top() + 30.0)).is_some(), "a key plays");
    }
}

#[test]
fn the_buttons_work_with_no_project() {
    let mut h = editor();
    h.state_mut().doc = None;
    h.state_mut().pad_act(PadAct::Audition(false));
    h.state_mut().pad_act(PadAct::Open(true));
    h.run_steps(3);
    assert!(!h.state().settings.audition && h.state().settings.pad_view);
}

/// The editor with the Pad view open.
fn pads() -> H {
    let mut h = editor();
    h.state_mut().settings.pad_view = true;
    h.run_steps(3);
    h
}

/// A setting as the Pad view shows it.
fn shown(h: &H, setting: &str) -> String {
    h.ctx.data(|d| d.get_temp(crate::layout::pad_view_shown(setting))).unwrap_or_default()
}

fn pad(h: &H, n: usize) -> Pos2 {
    noted(h, &format!("pad {n}")).unwrap_or_else(|| panic!("pad {n} drawn")).center()
}

fn click_with(h: &mut H, pos: Pos2, button: PointerButton, modifiers: egui::Modifiers) {
    h.hover_at(pos);
    h.event(Event::ModifiersChanged(modifiers));
    h.step();
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos, button, pressed, modifiers });
        h.step();
    }
    h.event(Event::ModifiersChanged(Default::default()));
    h.run_steps(3);
}

fn channel(h: &H, s: usize) -> deckard_model::SoundChannel {
    h.state().doc.as_ref().unwrap().borrow().project().groups[0].sounds[s].channel.clone()
}

fn set(h: &H, s: usize, field: &str, v: i64) {
    let doc = h.state().doc.clone().unwrap();
    doc.borrow_mut().set("Test", deckard_doc::Target::Sound(0, s), field, mxprj::decode::Value::Int(v)).unwrap();
}

/// Sounds 1 to 3 selected (focused: sound 1).
fn select_three(h: &mut H) {
    h.state_mut().click_sound(0, false, false);
    h.state_mut().click_sound(2, true, false);
}

/// The Pad View button puts the pads where the sound list was: 4 by 4, pad 1 at the
/// bottom left and 16 at the top right, as the controller's.
#[test]
fn the_pad_view_button_swaps_the_list_for_the_pads() {
    let mut h = editor();
    assert!(noted(&h, "pad 1").is_none(), "the list by default");
    let at = noted(&h, "pad view button").expect("the Pad View button").center();
    click(&mut h, at);
    assert!(h.state().settings.pad_view);
    let (p1, p4, p13, p16) = (pad(&h, 1), pad(&h, 4), pad(&h, 13), pad(&h, 16));
    assert!(p1.x < p4.x && p1.y == p4.y, "a row runs left to right");
    assert!(p13.y < p1.y && p13.x == p1.x, "and the rows go up");
    assert!(p16.x == p4.x && p16.y == p13.y);
    let g = grid(&h);
    assert!(p1.x < g.left() && p13.y >= g.top(), "in the sound column, beside the grid");
}

#[test]
fn clicking_pads_focuses_and_multi_selects() {
    let mut h = pads();
    let (p3, p5, p9) = (pad(&h, 3), pad(&h, 5), pad(&h, 9));
    click(&mut h, p3);
    assert_eq!(h.state().sound, 2);
    click_with(&mut h, p5, PointerButton::Primary, egui::Modifiers::SHIFT);
    assert_eq!(h.state().selected_sounds_for(0, 2, 16), Some(vec![2, 3, 4]));
    click_with(&mut h, p9, PointerButton::Primary, egui::Modifiers::COMMAND);
    assert_eq!(h.state().selected_sounds_for(0, 2, 16), Some(vec![2, 3, 4, 8]));
}

#[test]
fn a_setting_goes_to_every_selected_sound_in_one_undo_step() {
    let mut h = pads();
    select_three(&mut h);
    h.state_mut().pad_act(PadAct::Setting("choke_group", 4));
    h.state_mut().pad_act(PadAct::Setting("link_mode", 1));
    assert_eq!([0, 1, 2, 3].map(|s| channel(&h, s).choke_group), [4, 4, 4, 0]);
    assert_eq!([0, 1, 2, 3].map(|s| channel(&h, s).link_mode), [1, 1, 1, 0]);
    let doc = h.state().doc.clone().unwrap();
    assert!(doc.borrow_mut().undo() && doc.borrow_mut().undo());
    assert_eq!([0, 1, 2].map(|s| (channel(&h, s).choke_group, channel(&h, s).link_mode)), [(0, 0); 3]);
}

#[test]
fn settings_the_selection_doesnt_share_show_multi() {
    let mut h = pads();
    set(&h, 0, "choke_group", 2);
    h.state_mut().click_sound(0, false, false);
    assert_eq!(h.state().pad_setting_shown("choke_group"), Some(2), "one sound: its own");
    h.state_mut().click_sound(1, true, false);
    assert_eq!(h.state().pad_setting_shown("choke_group"), None, "MULTI");
    assert_eq!(h.state().pad_setting_shown("link_group"), Some(0), "shared");
    assert_eq!(h.state().pad_setting_shown("base_key"), Some(60));
    h.run_steps(3);
    assert_eq!(shown(&h, "choke_group"), "MULTI", "as the Pad view shows it");
    assert_eq!((shown(&h, "choke_mode"), shown(&h, "link_group"), shown(&h, "base_key")), ("Send".into(), "None".into(), "C3".into()));
}

#[test]
fn transposing_several_keys_clamps_each_and_undoes_at_once() {
    let mut h = pads();
    set(&h, 1, "base_key", 126);
    h.state_mut().click_sound(0, false, false);
    h.state_mut().click_sound(1, true, false);
    h.state_mut().pad_act(PadAct::KeyBy(5));
    assert_eq!([channel(&h, 0).base_key, channel(&h, 1).base_key], [65, 127]);
    let doc = h.state().doc.clone().unwrap();
    assert!(doc.borrow_mut().undo());
    assert_eq!([channel(&h, 0).base_key, channel(&h, 1).base_key], [60, 126]);
}

/// A key typed into the Key field: a note's name (C3 is 60) or its number, kept to 0–127.
#[test]
fn a_key_is_typed_as_a_name_or_a_number() {
    use crate::pad_view::key_typed;
    assert_eq!(key_typed("C3"), Some(60));
    assert_eq!(key_typed(" f#1 "), Some(42));
    assert_eq!(key_typed("C-2"), Some(0));
    assert_eq!(key_typed("G8"), Some(127));
    assert_eq!(key_typed("64"), Some(64));
    assert_eq!(key_typed("200"), Some(127));
    assert_eq!(key_typed("A9"), None, "past the keys");
    assert_eq!(key_typed("H3"), None);
    assert_eq!(key_typed(""), None);
}

/// An empty slot's pad focuses it, as its row does; and with no such group to show,
/// nothing breaks.
#[test]
fn empty_pads_focus_their_slot_and_no_group_is_no_trouble() {
    let mut h = pads();
    let p9 = pad(&h, 9);
    click(&mut h, p9);
    assert_eq!(h.state().sound, 8);
    h.state_mut().group = 99;
    h.run_steps(3);
    h.state_mut().pad_act(PadAct::Setting("choke_group", 1));
    h.state_mut().pad_act(PadAct::KeyBy(1));
    h.state_mut().group = 99;
    assert_eq!(h.state().pad_setting_shown("choke_group"), None, "no group: nothing to show");
    h.state_mut().pad_act(PadAct::KeyBy(1));
}

#[test]
fn a_pad_plays_its_sound_with_audition_on() {
    let mut h = pads();
    set(&h, 1, "base_key", 48);
    let p2 = pad(&h, 2);
    if audio(&mut h) {
        assert_eq!(press_holds(&mut h, p2), Some((0, 1, 48)));
    }
    h.state_mut().settings.audition = false;
    assert_eq!(press_holds(&mut h, p2), None);
    assert_eq!(h.state().sound, 1, "the click still focuses it");
}

#[test]
fn a_right_click_on_a_pad_opens_the_sounds_menu() {
    use egui_kittest::kittest::Queryable;
    let mut h = pads();
    let p6 = pad(&h, 6);
    click_with(&mut h, p6, PointerButton::Secondary, Default::default());
    assert_eq!(h.state().sound, 5);
    assert!(h.query_by_label("Rename").is_some(), "the sound's menu");
}

#[test]
fn on_focus_in_the_pad_view_is_the_controllers() {
    let mut h = pads();
    assert_eq!(shown(&h, "focus"), "On Trigger");
    h.state_mut().pad_act(PadAct::FocusPinned(true));
    h.run_steps(3);
    assert_eq!(shown(&h, "focus"), "Pinned");
    assert!(h.state().surface_view().focus_pinned);
}

/// Rename from a pad's menu opens the name's box over the pad: typing and Enter rename
/// the sound, and the app isn't left renaming.
#[test]
fn a_pads_sound_is_renamed_over_the_pad() {
    use crate::layout::{Act, apply_acts};
    let mut h = pads();
    let target = deckard_doc::Target::Sound(0, 2);
    apply_acts(h.state_mut(), vec![Act::StartRename(target)]);
    h.run_steps(3);
    h.event(Event::Text("Rim".into()));
    h.run_steps(2);
    for pressed in [true, false] {
        h.event(Event::Key { key: egui::Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Default::default() });
        h.step();
    }
    h.run_steps(3);
    assert_eq!(h.state().renaming, None, "not left renaming");
    assert!(h.state().doc.as_ref().unwrap().borrow().project().groups[0].sounds[2].name.contains("Rim"));
}

/// A click on a menu's item lying over a sound's row is the menu's: it doesn't play
/// the sound under it.
#[test]
fn a_menu_over_the_sounds_takes_its_own_clicks() {
    use egui_kittest::kittest::Queryable;
    let mut h = editor();
    if !audio(&mut h) {
        return;
    }
    let g = grid(&h);
    // (The menu opens upwards this low in the window: its last items lie over the rows above.)
    click_with(&mut h, Pos2::new(g.left() - 155.0, g.top() + 5.0 * 24.0 + 12.0), PointerButton::Secondary, Default::default());
    let reset = h.get_by_label("Reset").rect();
    let item = Pos2::new(reset.left() + 4.0, reset.center().y);
    assert!(item.y > g.top() && item.y < g.top() + 5.0 * 24.0 && item.x < g.left() - 40.0, "the menu lies over other rows: {item:?}");
    assert_eq!(press_holds(&mut h, item), None);
}

/// Dragging Key up moves the base key a semitone every few points, as one undo step;
/// with keys that differ (MULTI) it moves them all, and shows by how much.
#[test]
fn dragging_key_moves_the_base_keys() {
    let mut h = pads();
    set(&h, 1, "base_key", 72);
    h.state_mut().click_sound(0, false, false);
    h.run_steps(3);
    let at = noted(&h, "pad setting base_key").expect("the Key value").center();
    let drag = |h: &mut H, by: f32, let_go: bool| {
        button(h, at, true);
        for i in 1..=10 {
            h.hover_at(at + egui::vec2(0.0, by * i as f32 / 10.0));
            h.step();
        }
        if let_go {
            button(h, at + egui::vec2(0.0, by), false);
        }
        h.step();
    };
    drag(&mut h, -24.0, true);
    let key = channel(&h, 0).base_key;
    assert!((64..=66).contains(&key), "about a semitone every 4 points: {key}");
    assert_eq!(shown(&h, "base_key"), crate::keys::note_name(key));
    let doc = h.state().doc.clone().unwrap();
    assert!(doc.borrow_mut().undo());
    assert_eq!(channel(&h, 0).base_key, 60, "one undo step");
    h.state_mut().click_sound(1, true, false);
    h.run_steps(3);
    assert_eq!(shown(&h, "base_key"), "MULTI");
    drag(&mut h, -24.0, false);
    let by = channel(&h, 0).base_key - 60;
    assert!((4..=6).contains(&by) && channel(&h, 1).base_key == 72 + by, "both moved by {by}");
    assert_eq!(shown(&h, "base_key"), format!("{by:+}"), "MULTI shows the transposition while dragging");
}
