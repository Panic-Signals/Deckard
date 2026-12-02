//! The MCP server in the app: the tools, run as the server's thread would ask for them.

use crate::{App, PPQ, settings};
use serde_json::{Value, json};
use std::sync::mpsc;

/// The app with no project open (and none of the user's settings).
pub(crate) fn empty() -> App {
    App { settings: settings::Settings::default(), model: "M3".into(), follow: true, grid: PPQ / 4, prop_set: 1, ..Default::default() }
}

/// The app on a new project: one group of 16 empty sounds, one scene, no pattern yet.
pub(crate) fn new_project() -> App {
    let mut app = empty();
    app.new_project();
    app
}

/// [`new_project`] with a one-bar pattern, which the scene plays.
pub(crate) fn blank() -> App {
    let mut app = new_project();
    let made = app.mcp_call("add_pattern", &json!({"group": 0, "length": 3840, "scene": 0})).expect("a first pattern");
    assert_eq!(made, json!({"pattern": 0}));
    app
}

fn call(app: &mut App, tool: &str, args: Value) -> Value {
    app.mcp_call(tool, &args).unwrap_or_else(|e| panic!("{tool}: {e}"))
}

#[test]
fn settings_round_trip_mcp() {
    let d = settings::Settings::default();
    assert_eq!((d.mcp_enabled, d.mcp_port), (false, 7391));
    let s = settings::Settings { mcp_enabled: true, mcp_port: 9000, ..settings::Settings::default() };
    let back = settings::Settings::parse(&s.to_text());
    assert_eq!((back.mcp_enabled, back.mcp_port), (true, 9000));
}

#[test]
fn get_project_describes_a_new_project() {
    let mut app = blank();
    let p = call(&mut app, "get_project", json!({}));
    assert_eq!(p["open"], true);
    assert_eq!(p["ticks_per_quarter"], 960);
    assert!(p["tempo"].as_f64().unwrap() > 0.0);
    assert_eq!(p["time_signature"], "4/4");
    let groups = p["groups"].as_array().unwrap();
    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0]["index"], 0);
    assert_eq!(groups[0]["label"], "A1");
    assert_eq!(groups[0]["sounds"].as_array().unwrap().len(), 16);
    assert_eq!(groups[0]["sounds"][3]["index"], 3);
    assert!(groups[0]["patterns"].is_array());
    assert_eq!(groups[0]["level_db"], 0.0);
    assert_eq!(p["scenes"].as_array().unwrap().len(), 1);
    for k in ["group", "sound", "pattern", "scene"] {
        assert!(p["focus"][k].is_u64(), "focus.{k}");
    }
    assert_eq!(p["transport"]["playing"], false);
}

#[test]
fn get_project_with_no_project_says_so() {
    assert_eq!(call(&mut empty(), "get_project", json!({})), json!({"open": false}));
}

#[test]
fn a_tool_that_needs_a_project_says_none_is_open() {
    assert_eq!(crate::mcp_tools::doc(&empty()).err(), Some("no project is open".to_string()));
}

#[test]
fn unknown_tool_is_an_error() {
    assert_eq!(blank().mcp_call("nope", &json!({})), Err("no tool named \"nope\"".into()));
}

#[test]
fn every_tool_has_an_object_schema_and_a_description() {
    for t in crate::mcp_tools::tools() {
        assert_eq!((t.schema)()["type"], "object", "{}", t.name);
        assert!(t.description.len() > 20, "{}", t.name);
    }
}

fn queue(app: &mut App, tool: &str, args: Value) -> mpsc::Receiver<Result<Value, String>> {
    let (request, answer) = deckard_mcp::Request::new(tool, args);
    app.mcp.queue_for_test(request);
    answer
}

#[test]
fn poll_answers_a_queued_request() {
    let mut app = blank();
    let answer = queue(&mut app, "get_project", json!({}));
    app.mcp_poll(&eframe::egui::Context::default());
    assert_eq!(answer.try_recv().unwrap().unwrap()["open"], true);
}

#[test]
fn poll_survives_a_dropped_reply() {
    let mut app = blank();
    drop(queue(&mut app, "add_group", json!({})));
    let after = queue(&mut app, "get_project", json!({}));
    app.mcp_poll(&eframe::egui::Context::default());
    let p = after.try_recv().unwrap().expect("the request after the abandoned one is answered");
    assert_eq!(p["groups"].as_array().unwrap().len(), 2, "the call whose client went away was made, once");
}

#[test]
fn a_call_given_up_on_is_never_run() {
    let mut app = blank();
    let (request, answer) = deckard_mcp::Request::new("add_group", json!({}));
    assert!(request.give_up(), "the listener told the client it wasn't made");
    app.mcp.queue_for_test(request);
    app.mcp_poll(&eframe::egui::Context::default());
    assert_eq!(app.doc.as_ref().unwrap().borrow().project().groups.len(), 1, "so it must not be made late");
    assert!(answer.try_recv().is_err());
}

#[test]
fn poll_starts_and_stops_the_server_with_the_setting() {
    let mut app = blank();
    let ctx = eframe::egui::Context::default();
    app.settings.mcp_port = 0;
    app.mcp_poll(&ctx);
    assert_eq!(app.mcp.port(), None, "off until switched on");
    app.settings.mcp_enabled = true;
    app.mcp_poll(&ctx);
    let port = app.mcp.port().expect("listening");
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_ok());
    app.settings.mcp_enabled = false;
    app.mcp_poll(&ctx);
    assert_eq!(app.mcp.port(), None);
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
}

// ---- reading -------------------------------------------------------------------------

use deckard_doc::{Chain, NewModule};
use deckard_model::{Note, Project};

fn project(app: &App) -> Project {
    app.doc.as_ref().unwrap().borrow().project().clone()
}

fn note(sound: usize, position: i64, pitch: i64) -> Note {
    Note { sound, position, length: 240, pitch, velocity: 100, probability: 100, ..Default::default() }
}

/// The blank project with two notes in its first pattern.
fn with_notes() -> App {
    let app = blank();
    {
        let mut d = app.doc.as_ref().unwrap().borrow_mut();
        d.add_note(0, 0, note(0, 0, 60)).unwrap();
        d.add_note(0, 0, note(1, 960, 62)).unwrap();
    }
    app
}

fn undo_once(app: &mut App) {
    assert!(app.doc.as_ref().unwrap().borrow_mut().undo(), "a step to undo");
}

/// `tool` fails with a message holding `part`, and leaves the project as it was.
fn refused(app: &mut App, tool: &str, args: Value, part: &str) {
    let before = project(app);
    let e = app.mcp_call(tool, &args).expect_err(&format!("{tool} {args} should fail"));
    assert!(e.contains(part), "{tool} {args}: \"{e}\" should say \"{part}\"");
    assert!(project(app) == before, "{tool} {args} failed, and changed the project");
}

#[test]
fn get_notes_lists_a_patterns_notes() {
    let mut app = with_notes();
    let all = call(&mut app, "get_notes", json!({"group": 0, "pattern": 0}));
    assert_eq!(
        all["notes"],
        json!([
            {"sound": 0, "position": 0, "length": 240, "pitch": 60, "velocity": 100, "probability": 100},
            {"sound": 1, "position": 960, "length": 240, "pitch": 62, "velocity": 100, "probability": 100},
        ])
    );
    assert!(all["length"].as_i64().unwrap() > 0);
    let one = call(&mut app, "get_notes", json!({"group": 0, "pattern": 0, "sound": 1}));
    assert_eq!(one["notes"].as_array().unwrap().len(), 1);
    assert_eq!(one["notes"][0]["pitch"], 62);
}

#[test]
fn get_notes_bad_pattern_is_an_error() {
    let mut app = blank();
    refused(&mut app, "get_notes", json!({"group": 0, "pattern": 9}), "no pattern 9 in group 0: it has 1");
    refused(&mut app, "get_notes", json!({"group": 4, "pattern": 0}), "no group 4: the project has 1");
    refused(&mut app, "get_notes", json!({"pattern": 0}), "missing `group`");
}

#[test]
fn get_chain_lists_knobs_with_display_text() {
    let mut app = blank();
    app.doc.as_ref().unwrap().borrow_mut().add_slot_in(Chain::Group(0), 0, &NewModule::Effect("Compressor")).unwrap();
    let c = call(&mut app, "get_chain", json!({"chain": {"group": 0}}));
    let slots = c["slots"].as_array().unwrap();
    assert_eq!(slots.len(), 1);
    assert_eq!((&slots[0]["module"], &slots[0]["active"], &slots[0]["slot"]), (&json!("Compressor"), &json!(true), &json!(0)));
    let knobs = slots[0]["knobs"].as_array().unwrap();
    let threshold = knobs.iter().find(|k| k["field"] == "threshold").expect("a threshold knob");
    assert!(!threshold["text"].as_str().unwrap().is_empty());
    assert_eq!(threshold["value"].as_f64(), project(&app).groups[0].slots[0].param("threshold"), "as stored");
    assert!(threshold["min"].as_f64() <= threshold["value"].as_f64() && threshold["value"].as_f64() <= threshold["max"].as_f64());
    assert_eq!(threshold["page"], "Main");
    let mode = knobs.iter().find(|k| k["field"] == "mode").expect("a mode choice");
    assert_eq!(mode["options"], json!(["Classic", "Feedback"]));
}

#[test]
fn get_chain_of_a_sound_and_the_master() {
    let mut app = blank();
    assert_eq!(call(&mut app, "get_chain", json!({"chain": "master"}))["slots"], json!([]));
    assert_eq!(call(&mut app, "get_chain", json!({"chain": {"group": 0, "sound": 2}}))["slots"], json!([]));
    refused(&mut app, "get_chain", json!({"chain": {"group": 0, "sound": 40}}), "no sound 40 in group 0");
    refused(&mut app, "get_chain", json!({"chain": "main"}), "`chain` must be");
}

#[test]
fn list_modules_names_effects_and_instruments() {
    let m = call(&mut blank(), "list_modules", json!({}));
    let names = |key: &str| -> Vec<String> { m[key].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().to_string()).collect() };
    for e in ["Compressor", "BeatDelay", "Reverb"] {
        assert!(names("effects").contains(&e.to_string()), "{e}");
    }
    for i in ["BassSynth", "PolySynth", "Kick"] {
        assert!(names("instruments").contains(&i.to_string()), "{i}");
    }
    let replicant = m["plugins"].as_array().unwrap().iter().find(|p| p["name"] == "Replicant").expect("DECKARD's own plug-ins");
    assert_eq!(replicant["format"], "DECKARD");
}

#[test]
fn poll_after_the_project_closed_answers_with_an_error() {
    let mut app = blank();
    let answer = queue(&mut app, "get_notes", json!({"group": 0, "pattern": 0}));
    app.doc = None;
    app.mcp_poll(&eframe::egui::Context::default());
    assert_eq!(answer.try_recv().unwrap(), Err("no project is open".to_string()));
}

// ---- patterns, notes, the mixer, the tempo --------------------------------------------

/// `tool` changes the project, says so in the status line, and one Undo takes it back.
fn one_step(app: &mut App, tool: &str, args: Value, label: &str) -> Value {
    let before = project(app);
    let result = call(app, tool, args);
    assert!(project(app) != before, "{tool} changed nothing");
    assert_eq!(app.status, format!("MCP: {label}"));
    let after = project(app);
    undo_once(app);
    assert!(project(app) == before, "one Undo takes {tool} back");
    assert!(app.doc.as_ref().unwrap().borrow_mut().redo());
    assert!(project(app) == after);
    result
}

#[test]
fn add_group_names_it_in_one_step() {
    let mut app = blank();
    let r = one_step(&mut app, "add_group", json!({"name": "Dub Bass"}), "Add Group");
    assert_eq!(r, json!({"group": 1, "label": "B1"}));
    assert_eq!(project(&app).groups[1].name, "Dub Bass");
}

#[test]
fn rename_each_kind_of_thing() {
    let mut app = blank();
    one_step(&mut app, "rename", json!({"target": {"group": 0}, "name": "Drums"}), "Rename");
    one_step(&mut app, "rename", json!({"target": {"group": 0, "sound": 2}, "name": "Hat"}), "Rename");
    one_step(&mut app, "rename", json!({"target": {"group": 0, "pattern": 0}, "name": "Intro"}), "Rename");
    one_step(&mut app, "rename", json!({"target": {"scene": 0}, "name": "Verse"}), "Rename");
    let p = project(&app);
    assert_eq!((p.groups[0].name.as_str(), p.groups[0].sounds[2].name.as_str()), ("Drums", "Hat"));
    assert_eq!((p.groups[0].patterns[0].name.as_str(), p.scenes[0].name.as_str()), ("Intro", "Verse"));
    refused(&mut app, "rename", json!({"target": {"group": 3}, "name": "x"}), "no group 3");
    refused(&mut app, "rename", json!({"target": {"scene": 5}, "name": "x"}), "no scene 5");
    refused(&mut app, "rename", json!({"target": {"sound": 1}, "name": "x"}), "`target` must be");
    refused(&mut app, "rename", json!({"target": {"group": 0}}), "missing `name`");
}

#[test]
fn add_pattern_to_a_group_with_none() {
    let mut app = new_project();
    assert!(project(&app).groups[0].patterns.is_empty(), "a new project has no pattern");
    refused(&mut app, "get_notes", json!({"group": 0, "pattern": 0}), "no pattern 0 in group 0: it has 0");
    let r = one_step(&mut app, "add_pattern", json!({"group": 0}), "New Pattern");
    assert_eq!(r, json!({"pattern": 0}));
    let p = project(&app);
    assert_eq!(p.groups[0].patterns[0].name, "Pattern 1");
    assert_eq!(p.groups[0].patterns[0].length, app.default_pattern_length(&p));
}

#[test]
fn add_pattern_with_a_name_a_length_and_a_scene() {
    let mut app = blank();
    let r = one_step(&mut app, "add_pattern", json!({"group": 0, "name": "Fill", "length": 7680, "scene": 0}), "New Pattern");
    let made = r["pattern"].as_u64().unwrap() as usize;
    let p = project(&app);
    assert_eq!((p.groups[0].patterns[made].name.as_str(), p.groups[0].patterns[made].length), ("Fill", 7680));
    assert!(p.scenes[0].patterns.contains(&(0, made)));
    refused(&mut app, "add_pattern", json!({"group": 0, "scene": 7}), "no scene 7");
    refused(&mut app, "add_pattern", json!({"group": 2}), "no group 2");
}

#[test]
fn duplicate_pattern_keeps_notes_and_takes_the_name() {
    let mut app = with_notes();
    let r = one_step(&mut app, "duplicate_pattern", json!({"group": 0, "pattern": 0, "name": "A fill"}), "Duplicate Pattern");
    let made = r["pattern"].as_u64().unwrap() as usize;
    let p = project(&app);
    assert_ne!(made, 0);
    assert_eq!(p.groups[0].patterns[made].name, "A fill");
    assert_eq!(p.groups[0].patterns[made].notes, p.groups[0].patterns[0].notes);
    assert_eq!(p.groups[0].patterns[0].notes.len(), 2, "the original is as it was");
    refused(&mut app, "duplicate_pattern", json!({"group": 0, "pattern": 8}), "no pattern 8");
}

#[test]
fn set_pattern_length_in_ticks() {
    let mut app = blank();
    one_step(&mut app, "set_pattern_length", json!({"group": 0, "pattern": 0, "length": 1920}), "Pattern Length");
    assert_eq!(project(&app).groups[0].patterns[0].length, 1920);
    refused(&mut app, "set_pattern_length", json!({"group": 0, "pattern": 0, "length": 0}), "from 240 to 100000000 ticks");
    refused(&mut app, "set_pattern_length", json!({"group": 0, "pattern": 3, "length": 960}), "no pattern 3");
}

fn note_args(sound: usize, position: i64, pitch: i64) -> Value {
    json!({"sound": sound, "position": position, "length": 240, "pitch": pitch, "velocity": 100})
}

#[test]
fn edit_notes_clear_then_add_is_one_step() {
    let mut app = with_notes();
    let add = json!([note_args(0, 0, 48), note_args(0, 480, 48), note_args(0, 1440, 55)]);
    let r = one_step(&mut app, "edit_notes", json!({"group": 0, "pattern": 0, "clear": {}, "add": add}), "Edit Notes");
    assert_eq!(r, json!({"notes": 3, "removed": 2, "added": 3}));
    let notes = project(&app).groups[0].patterns[0].notes.clone();
    assert_eq!(notes.len(), 3);
    assert!(notes.iter().all(|n| n.sound == 0 && n.probability == 100 && n.velocity == 100));
}

#[test]
fn edit_notes_clear_respects_sound_and_range() {
    let mut app = with_notes();
    call(&mut app, "edit_notes", json!({"group": 0, "pattern": 0, "clear": {"sound": 0}}));
    assert_eq!(project(&app).groups[0].patterns[0].notes, vec![note(1, 960, 62)], "only sound 0's went");
    let mut app = with_notes();
    call(&mut app, "edit_notes", json!({"group": 0, "pattern": 0, "clear": {"from": 480}}));
    assert_eq!(project(&app).groups[0].patterns[0].notes, vec![note(0, 0, 60)], "from 480 on");
    let mut app = with_notes();
    call(&mut app, "edit_notes", json!({"group": 0, "pattern": 0, "clear": {"to": 960}}));
    assert_eq!(project(&app).groups[0].patterns[0].notes, vec![note(1, 960, 62)], "up to, not at, 960");
}

#[test]
fn edit_notes_removes_the_notes_named() {
    let mut app = with_notes();
    let r = one_step(&mut app, "edit_notes", json!({"group": 0, "pattern": 0, "remove": [note_args(1, 960, 62)]}), "Edit Notes");
    assert_eq!(r["notes"], 1);
    assert_eq!(project(&app).groups[0].patterns[0].notes, vec![note(0, 0, 60)]);
}

#[test]
fn edit_notes_with_nothing_to_do_changes_nothing() {
    let mut app = with_notes();
    let before = project(&app);
    assert_eq!(call(&mut app, "edit_notes", json!({"group": 0, "pattern": 0})), json!({"notes": 2, "changed": false}));
    assert!(project(&app) == before);
}

#[test]
fn edit_notes_rejects_bad_notes() {
    let mut app = with_notes();
    let length = project(&app).groups[0].patterns[0].length;
    let with = |change: Value| {
        let mut n = note_args(0, 0, 60);
        for (k, v) in change.as_object().unwrap() {
            n[k] = v.clone();
        }
        json!({"group": 0, "pattern": 0, "add": [n]})
    };
    refused(&mut app, "edit_notes", with(json!({"position": -1})), "`position` must be a whole number from 0 to 100000000");
    refused(&mut app, "edit_notes", with(json!({"position": length})), &format!("the pattern is {length} ticks long"));
    refused(&mut app, "edit_notes", with(json!({"pitch": 128})), "`pitch` must be a whole number from 0 to 127");
    refused(&mut app, "edit_notes", with(json!({"pitch": -1})), "`pitch` must be a whole number from 0 to 127");
    refused(&mut app, "edit_notes", with(json!({"length": 0})), "`length` must be a whole number from 1 to 100000000");
    refused(&mut app, "edit_notes", with(json!({"sound": 16})), "no sound 16 in group 0");
    refused(&mut app, "edit_notes", with(json!({"pitch": 60.5})), "`pitch` must be a whole number");
    refused(&mut app, "edit_notes", json!({"group": 0, "pattern": 0, "add": [{"sound": 0}]}), "a note without `position`");
    refused(&mut app, "edit_notes", json!({"group": 0, "pattern": 0, "remove": [note_args(5, 0, 60)]}), "no such note to remove");
    // One bad note among good ones: none of them is added.
    refused(
        &mut app,
        "edit_notes",
        json!({"group": 0, "pattern": 0, "add": [note_args(0, 240, 60), note_args(0, length + 5, 60)]}),
        "ticks long",
    );
}

#[test]
fn edit_notes_rejects_bad_velocity() {
    let mut app = with_notes();
    for v in [0, 200] {
        let mut n = note_args(0, 0, 60);
        n["velocity"] = json!(v);
        refused(&mut app, "edit_notes", json!({"group": 0, "pattern": 0, "add": [n]}), "`velocity` must be a whole number from 1 to 127");
    }
}

#[test]
fn assign_pattern_to_a_scene_and_none() {
    let mut app = blank();
    let made = call(&mut app, "duplicate_pattern", json!({"group": 0, "pattern": 0}))["pattern"].as_u64().unwrap() as usize;
    one_step(&mut app, "assign_pattern", json!({"scene": 0, "group": 0, "pattern": made}), "Assign Pattern");
    assert!(project(&app).scenes[0].patterns.contains(&(0, made)));
    one_step(&mut app, "assign_pattern", json!({"scene": 0, "group": 0}), "Assign Pattern");
    assert!(project(&app).scenes[0].patterns.iter().all(|(g, _)| *g != 0));
    refused(&mut app, "assign_pattern", json!({"scene": 3, "group": 0, "pattern": 0}), "no scene 3");
    refused(&mut app, "assign_pattern", json!({"scene": 0, "group": 0, "pattern": 9}), "no pattern 9");
}

#[test]
fn set_mixer_sets_only_what_is_given() {
    let mut app = blank();
    one_step(&mut app, "set_mixer", json!({"target": {"group": 0, "sound": 1}, "level_db": -6.0}), "Mixer");
    let s = project(&app).groups[0].sounds[1].clone();
    assert!((deckard_model::level_db(s.level) + 6.0).abs() < 0.01, "{}", s.level);
    assert_eq!((s.pan, s.muted), (0.0, false));
    one_step(&mut app, "set_mixer", json!({"target": {"group": 0}, "pan": -0.5, "mute": true}), "Mixer");
    let g = project(&app).groups[0].clone();
    assert_eq!((g.pan, g.muted), (-0.5, true));
    assert!(deckard_model::level_db(g.level).abs() < 0.01, "the level is as it was");
    assert_eq!(call(&mut app, "get_project", json!({}))["groups"][0]["sounds"][1]["level_db"], -6.0);
    refused(&mut app, "set_mixer", json!({"target": {"group": 0}}), "nothing to set");
    refused(&mut app, "set_mixer", json!({"target": {"group": 0}, "pan": "left"}), "`pan` must be a number");
    refused(&mut app, "set_mixer", json!({"target": {"group": 9}, "pan": 0}), "no group 9");
}

#[test]
fn set_tempo_within_its_range() {
    let mut app = blank();
    assert_eq!(one_step(&mut app, "set_tempo", json!({"bpm": 72.5}), "Tempo"), json!({"tempo": 72.5}));
    assert_eq!(project(&app).tempo, 72.5);
    refused(&mut app, "set_tempo", json!({"bpm": 2}), "from 5 to 999");
    refused(&mut app, "set_tempo", json!({}), "missing `bpm`");
}

#[test]
fn two_calls_in_a_row_are_two_undo_steps() {
    let mut app = blank();
    call(&mut app, "set_tempo", json!({"bpm": 100}));
    call(&mut app, "set_tempo", json!({"bpm": 110}));
    undo_once(&mut app);
    assert_eq!(project(&app).tempo, 100.0, "the second call alone was undone");
}

// ---- instruments and effects ---------------------------------------------------------

#[test]
fn add_module_effect_to_group_chain_then_undo() {
    let mut app = blank();
    let r = one_step(&mut app, "add_module", json!({"chain": {"group": 0}, "module": "compressor"}), "Add Module");
    assert_eq!(r, json!({"slot": 0, "module": "Compressor"}));
    let r = call(&mut app, "add_module", json!({"chain": {"group": 0}, "module": "BeatDelay"}));
    assert_eq!(r["slot"], 1, "after the compressor");
    let r = call(&mut app, "add_module", json!({"chain": {"group": 0}, "module": "Reverb", "at": 0}));
    assert_eq!(r["slot"], 0);
    let modules: Vec<String> = project(&app).groups[0].slots.iter().map(|s| s.module.clone()).collect();
    assert_eq!(modules, ["Reverb", "Compressor", "BeatDelay"]);
    refused(&mut app, "add_module", json!({"chain": {"group": 0}, "module": "Reverb", "at": 9}), "the chain has 3 slot(s)");
}

#[test]
fn add_module_instrument_goes_first_on_a_sound() {
    let mut app = blank();
    let r = one_step(&mut app, "add_module", json!({"chain": {"group": 0, "sound": 0}, "module": "BassSynth"}), "Add Module");
    assert_eq!(r["slot"], 0);
    let s = project(&app).groups[0].sounds[0].clone();
    assert_eq!(s.slots[0].module, "BassSynth");
    assert_eq!(s.name, s.slots[0].name, "the sound takes its instrument's name, as in the app");
    call(&mut app, "add_module", json!({"chain": {"group": 0, "sound": 0}, "module": "Saturator"}));
    assert_eq!(project(&app).groups[0].sounds[0].slots.len(), 2);
    refused(&mut app, "add_module", json!({"chain": {"group": 0, "sound": 0}, "module": "Kick"}), "a sound has one instrument");
}

#[test]
fn add_module_instrument_on_group_chain_is_the_documents_error() {
    refused(&mut blank(), "add_module", json!({"chain": {"group": 0}, "module": "Kick"}), "an instrument goes in a sound's chain");
}

#[test]
fn add_module_unknown_name_suggests() {
    refused(&mut blank(), "add_module", json!({"chain": {"group": 0}, "module": "Compresor"}), "Nearest: Compressor");
}

fn with_compressor() -> App {
    let mut app = blank();
    call(&mut app, "add_module", json!({"chain": {"group": 0}, "module": "Compressor"}));
    app
}

fn knob(result: &Value, field: &str) -> Value {
    result["knobs"].as_array().unwrap().iter().find(|k| k["field"] == field).unwrap_or_else(|| panic!("no knob {field}")).clone()
}

#[test]
fn set_module_changes_knobs_and_reports_text() {
    let mut app = with_compressor();
    let before = knob(&call(&mut app, "get_chain", json!({"chain": {"group": 0}}))["slots"][0], "threshold");
    let r = one_step(&mut app, "set_module", json!({"chain": {"group": 0}, "slot": 0, "params": {"threshold": 0.5}}), "Set Module");
    let after = knob(&r, "threshold");
    assert_eq!(after["value"], 0.5);
    assert_ne!(after["text"], before["text"]);
    assert_eq!(project(&app).groups[0].slots[0].param("threshold"), Some(0.5));
}

#[test]
fn set_module_params_and_active_is_one_step() {
    let mut app = with_compressor();
    let r = one_step(
        &mut app,
        "set_module",
        json!({"chain": {"group": 0}, "slot": 0, "params": {"mode": "feedback"}, "active": false}),
        "Set Module",
    );
    assert_eq!(r["active"], false);
    assert_eq!(knob(&r, "mode")["value"], 1.0);
    let slot = project(&app).groups[0].slots[0].clone();
    assert_eq!((slot.active, slot.param("mode")), (false, Some(1.0)));
}

#[test]
fn set_module_on_a_sounds_instrument() {
    let mut app = blank();
    call(&mut app, "add_module", json!({"chain": {"group": 0, "sound": 3}, "module": "Kick"}));
    let chain = call(&mut app, "get_chain", json!({"chain": {"group": 0, "sound": 3}}));
    let first = chain["slots"][0]["knobs"][0].clone();
    let field = first["field"].as_str().unwrap();
    let to = if first["value"] == first["max"] { first["min"].clone() } else { first["max"].clone() };
    let r = call(&mut app, "set_module", json!({"chain": {"group": 0, "sound": 3}, "slot": 0, "params": {field: to}}));
    assert_eq!(knob(&r, field)["value"], to);
}

#[test]
fn set_module_bad_values() {
    let mut app = with_compressor();
    let set = |params: Value| json!({"chain": {"group": 0}, "slot": 0, "params": params});
    refused(&mut app, "set_module", set(json!({"threshold": null})), "`threshold` must be a number from 0 to 1");
    refused(&mut app, "set_module", set(json!({"threshold": "loud"})), "`threshold` must be a number");
    refused(&mut app, "set_module", set(json!({"mode": "Vintage"})), "`mode` must be one of Classic, Feedback");
    refused(&mut app, "set_module", set(json!({"treshold": 0.2})), "Compressor has no field `treshold`. Its fields: ");
    // One bad field among good ones: none is set.
    refused(&mut app, "set_module", set(json!({"threshold": 0.9, "nope": 1})), "no field `nope`");
    refused(&mut app, "set_module", json!({"chain": {"group": 0}, "slot": 4, "params": {"threshold": 0.2}}), "no slot 4: the chain has 1");
    refused(&mut app, "set_module", json!({"chain": {"group": 0}, "slot": 0}), "nothing to set");
    // Out of range is brought into range.
    let r = call(&mut app, "set_module", set(json!({"threshold": 7.0})));
    assert_eq!(knob(&r, "threshold")["value"], 1.0);
    let r = call(&mut app, "set_module", set(json!({"threshold": -3})));
    assert_eq!(knob(&r, "threshold")["value"], 0.0);
}

#[test]
fn set_module_on_plugin_slot_is_an_error() {
    let mut app = blank();
    call(&mut app, "add_module", json!({"chain": {"group": 0, "sound": 0}, "module": "Replicant"}));
    let chain = call(&mut app, "get_chain", json!({"chain": {"group": 0, "sound": 0}}));
    assert!(chain["slots"][0]["knobs"].is_null());
    assert!(chain["slots"][0]["note"].as_str().unwrap().contains("plug-in"));
    refused(
        &mut app,
        "set_module",
        json!({"chain": {"group": 0, "sound": 0}, "slot": 0, "params": {"cutoff": 0.5}}),
        "a plug-in's knobs can't be set",
    );
    // Bypassing it needs no knobs.
    let r = call(&mut app, "set_module", json!({"chain": {"group": 0, "sound": 0}, "slot": 0, "active": false}));
    assert_eq!(r["active"], false);
}

#[test]
fn remove_module_then_undo() {
    let mut app = with_compressor();
    one_step(&mut app, "remove_module", json!({"chain": {"group": 0}, "slot": 0}), "Remove Module");
    assert!(project(&app).groups[0].slots.is_empty());
    refused(&mut app, "remove_module", json!({"chain": {"group": 0}, "slot": 0}), "no slot 0: the chain has 0");
}

// ---- transport, undo, redo -----------------------------------------------------------

#[test]
fn undo_tool_undoes_the_last_edit_and_names_it() {
    let mut app = blank();
    let was = project(&app).tempo;
    call(&mut app, "set_tempo", json!({"bpm": 133}));
    assert_eq!(call(&mut app, "undo", json!({})), json!({"undone": "Tempo"}));
    assert_eq!(project(&app).tempo, was);
    assert_eq!(call(&mut app, "redo", json!({})), json!({"redone": "Tempo"}));
    assert_eq!(project(&app).tempo, 133.0);
}

#[test]
fn undo_with_nothing_is_an_error() {
    let mut app = blank();
    while app.doc.as_ref().unwrap().borrow_mut().undo() {}
    refused(&mut app, "undo", json!({}), "nothing to undo");
    let mut app = blank();
    refused(&mut app, "redo", json!({}), "nothing to redo");
}

#[test]
fn transport_says_what_it_plays() {
    let mut app = blank();
    assert_eq!(call(&mut app, "transport", json!({"action": "play"})), json!({"playing": true, "mode": {"what": "scene", "scene": 0}}));
    assert_eq!(
        call(&mut app, "transport", json!({"action": "play", "what": "pattern"})),
        json!({"playing": true, "mode": {"what": "pattern", "group": 0, "pattern": 0}})
    );
    assert_eq!(call(&mut app, "transport", json!({"action": "play", "what": "song"}))["mode"], json!({"what": "song"}));
    assert_eq!(call(&mut app, "transport", json!({"action": "stop"})), json!({"playing": false}));
}

#[test]
fn transport_bad_arguments_are_errors() {
    let mut app = blank();
    refused(&mut app, "transport", json!({"action": "play", "what": "scene", "scene": 4}), "no scene 4");
    refused(&mut app, "transport", json!({"action": "play", "what": "pattern", "pattern": 6}), "no pattern 6");
    refused(&mut app, "transport", json!({"action": "play", "what": "loop"}), "`what` is \"loop\"");
    refused(&mut app, "transport", json!({"action": "pause"}), "`action` must be");
}

// ---- export ----------------------------------------------------------------------------

/// A project with something to hear: a kick on sound 0 playing four notes.
fn with_a_beat() -> App {
    let mut app = blank();
    call(&mut app, "add_module", json!({"chain": {"group": 0, "sound": 0}, "module": "Kick"}));
    let add: Vec<Value> = (0..4).map(|i| note_args(0, i * 960, 60)).collect();
    call(&mut app, "edit_notes", json!({"group": 0, "pattern": 0, "add": add}));
    app
}

fn files(result: &Value) -> Vec<std::path::PathBuf> {
    result["files"].as_array().unwrap().iter().map(|f| std::path::PathBuf::from(f.as_str().unwrap())).collect()
}

#[test]
fn export_midi_writes_one_file_with_a_track_per_loaded_sound() {
    let mut app = with_a_beat();
    let dir = tempfile::tempdir().unwrap();
    let (view, scene) = (app.song_view, app.scene);
    let r = call(&mut app, "export", json!({"kind": "midi", "folder": dir.path()}));
    let files = files(&r);
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].parent(), Some(dir.path()));
    assert_eq!(files[0].extension().unwrap(), "mid");
    let smf = midly::Smf::parse(&std::fs::read(&files[0]).unwrap()).map(|s| s.tracks.len()).unwrap();
    assert!(smf >= 1, "a track for the kick");
    assert_eq!((app.song_view, app.scene), (view, scene), "the view is as it was");
    assert_eq!(r["warnings"], json!([]));
}

#[test]
fn export_audio_groups_writes_a_file_per_group() {
    let mut app = with_a_beat();
    let dir = tempfile::tempdir().unwrap();
    let panel = format!("{:?}", app.export.settings);
    let r = call(&mut app, "export", json!({"kind": "audio", "folder": dir.path().join("stems")}));
    let files = files(&r);
    assert_eq!(files.len(), 1, "one group with sound in it");
    assert!(files[0].starts_with(dir.path().join("stems")));
    assert!(std::fs::metadata(&files[0]).unwrap().len() > 1000, "audio in it");
    assert_eq!(format!("{:?}", app.export.settings), panel, "the Export panel's settings are as they were");
    assert!(app.export.running.is_none());
}

#[test]
fn export_audio_through_the_server_answers_when_the_render_ends() {
    let mut app = with_a_beat();
    let dir = tempfile::tempdir().unwrap();
    let answer = queue(&mut app, "export", json!({"kind": "audio", "source": "master", "folder": dir.path()}));
    let ctx = eframe::egui::Context::default();
    let start = std::time::Instant::now();
    let result = loop {
        app.mcp_poll(&ctx);
        if let Ok(r) = answer.try_recv() {
            break r;
        }
        assert!(app.mcp.exporting(), "rendering until it answers");
        assert!(start.elapsed() < std::time::Duration::from_secs(120));
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    assert_eq!(files(&result.unwrap()).len(), 1);
    assert!(!app.mcp.exporting());
}

#[test]
fn export_range_defaults() {
    let mut app = with_a_beat();
    let dir = tempfile::tempdir().unwrap();
    let scene = files(&call(&mut app, "export", json!({"kind": "audio", "source": "master", "folder": dir.path()})));
    assert!(scene[0].file_name().unwrap().to_string_lossy().contains("Scene 1"), "no sections: the focused scene ({scene:?})");
    app.doc.as_ref().unwrap().borrow_mut().add_section(0).unwrap();
    let song = files(&call(&mut app, "export", json!({"kind": "audio", "source": "master", "folder": dir.path()})));
    assert!(!song[0].file_name().unwrap().to_string_lossy().contains("Scene 1"), "sections: the song ({song:?})");
    let asked = files(&call(&mut app, "export", json!({"kind": "audio", "source": "master", "range": {"scene": 0}, "folder": dir.path()})));
    assert!(asked[0].file_name().unwrap().to_string_lossy().contains("Scene 1"), "the scene asked for ({asked:?})");
    assert_ne!(asked, scene, "a file already there is not overwritten");
    refused(&mut app, "export", json!({"kind": "audio", "range": {"scene": 3}, "folder": dir.path()}), "no scene 3");
    refused(&mut app, "export", json!({"kind": "audio", "range": "all", "folder": dir.path()}), "`range` must be");
}

#[test]
fn export_warns_about_a_scene_tempo() {
    let mut app = with_a_beat();
    let dir = tempfile::tempdir().unwrap();
    app.doc.as_ref().unwrap().borrow_mut().set_scene_tempo(0, Some(140.0)).unwrap();
    let r = call(&mut app, "export", json!({"kind": "midi", "folder": dir.path()}));
    let warnings = r["warnings"].as_array().unwrap();
    assert_eq!(warnings.len(), 1);
    assert!(warnings[0].as_str().unwrap().contains("has its own tempo (140 BPM)"), "{warnings:?}");
}

#[test]
fn second_export_while_one_runs_is_an_error() {
    let mut app = with_a_beat();
    let dir = tempfile::tempdir().unwrap();
    let (release, held) = mpsc::channel::<()>();
    app.export.running = Some(crate::export::Offline::start("Export", move |_, _| {
        let _ = held.recv();
        Ok(Vec::new())
    }));
    refused(&mut app, "export", json!({"kind": "audio", "folder": dir.path()}), "an export is already running");
    assert!(app.export.running.is_some(), "the running one is untouched");
    drop(release);
}

#[test]
fn export_bad_arguments_are_errors() {
    let mut app = with_a_beat();
    refused(&mut app, "export", json!({"kind": "audio", "folder": "stems"}), "`folder` must be an absolute path");
    refused(&mut app, "export", json!({"kind": "video"}), "`kind` is \"video\"");
    refused(&mut app, "export", json!({}), "`kind` must be");
    let dir = tempfile::tempdir().unwrap();
    refused(&mut app, "export", json!({"kind": "audio", "source": "stems", "folder": dir.path()}), "`source` is \"stems\"");
}

#[test]
fn export_nothing_to_export_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    refused(&mut blank(), "export", json!({"kind": "audio", "folder": dir.path()}), "nothing to export");
}

// ---- Preferences -----------------------------------------------------------------------

use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;

#[test]
fn url_and_command_carry_the_port() {
    assert_eq!(crate::mcp::url(7391), "http://127.0.0.1:7391/mcp");
    assert_eq!(crate::mcp::claude_command(7391), "claude mcp add --transport http deckard http://127.0.0.1:7391/mcp");
}

fn preferences(app: App) -> Harness<'static, App> {
    let mut h =
        Harness::builder().with_size(eframe::egui::vec2(700.0, 520.0)).build_ui_state(|ui, app: &mut App| app.mcp_preferences(ui), app);
    h.run();
    h
}

const SWITCH: &str = "Let AI assistants control DECKARD (MCP server)";

#[test]
fn preferences_section_shows_the_switch_and_the_url() {
    let mut h = preferences(blank());
    assert!(h.query_by_label("http://127.0.0.1:7391/mcp").is_none(), "off: nothing to connect to");
    h.get_by_label(SWITCH).click();
    h.run();
    assert!(h.state().settings.mcp_enabled, "the click switched it on");
    h.get_by_label("http://127.0.0.1:7391/mcp");
    h.get_by_label("claude mcp add --transport http deckard http://127.0.0.1:7391/mcp");
    h.get_by_label(SWITCH).click();
    h.run();
    assert!(!h.state().settings.mcp_enabled);
}

#[test]
fn preferences_say_how_to_use_it_before_it_is_on() {
    let mut h = preferences(blank());
    assert!(!h.state().settings.mcp_enabled, "off until the user switches it on");
    h.get_by_label("Off");
    h.get_by_label("How to use it");
    h.get_by_label("1. Switch it on above.");
    h.get_by_label("2. Connect your assistant. The address and the command to copy show here once it is on.");
    h.get_by_label("“Copy pattern 1 and add a fill at the end.”");
    h.get_by_label(SWITCH).click();
    h.run();
    h.get_by_label("On: listening on this computer, port 7391");
    h.get_by_label("2. Connect your assistant, once:");
    h.get_by_label("“Copy pattern 1 and add a fill at the end.”");
}

#[test]
fn preferences_shows_a_start_error() {
    let taken = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = taken.local_addr().unwrap().port();
    let mut app = blank();
    (app.settings.mcp_enabled, app.settings.mcp_port) = (true, port);
    app.mcp_poll(&eframe::egui::Context::default());
    assert_eq!(app.mcp.port(), None);
    let h = preferences(app);
    h.get_by_label(format!("Port {port} is in use by another program. Pick another port.").as_str());
    assert!(h.query_by_label(crate::mcp::url(port).as_str()).is_none());
}

// ---- what the review found ---------------------------------------------------------------

/// An export for a client, rendering (held up until `release` is dropped).
fn rendering_for_a_client(app: &mut App) -> mpsc::Sender<()> {
    let (release, held) = mpsc::channel::<()>();
    let job = crate::export::Offline::start("Export", move |_, _| {
        let _ = held.recv();
        Ok(Vec::new())
    });
    app.mcp.set_export_for_test(job);
    release
}

#[test]
fn the_export_panel_waits_for_a_clients_export() {
    let mut app = with_a_beat();
    let release = rendering_for_a_client(&mut app);
    app.start_export();
    assert!(app.export.running.is_none(), "no second render beside the client's");
    assert_eq!(app.status, "an export is already running");
    let dir = tempfile::tempdir().unwrap();
    refused(&mut app, "export", json!({"kind": "audio", "folder": dir.path()}), "an export is already running");
    drop(release);
}

#[test]
fn lengths_and_positions_have_sane_bounds() {
    let mut app = with_notes();
    let huge = 9_223_372_036_854_775_807i64;
    let big = |key: &str, v: Value| {
        let mut n = note_args(0, 0, 60);
        n[key] = v;
        json!({"group": 0, "pattern": 0, "add": [n]})
    };
    refused(&mut app, "edit_notes", big("length", json!(huge)), "`length` must be a whole number from 1 to 100000000");
    refused(&mut app, "edit_notes", big("position", json!(huge)), "`position` must be a whole number from 0 to 100000000");
    refused(
        &mut app,
        "edit_notes",
        json!({"group": 0, "pattern": 0, "clear": {"from": 9_223_372_036_854_775_808u64}}),
        "`from` is too large",
    );
    refused(
        &mut app,
        "set_pattern_length",
        json!({"group": 0, "pattern": 0, "length": 9_223_372_036_854_775_808u64}),
        "`length` is too large",
    );
    refused(&mut app, "set_pattern_length", json!({"group": 0, "pattern": 0, "length": 200_000_000}), "`length` is too large");
    refused(&mut app, "set_pattern_length", json!({"group": 0, "pattern": 0, "length": 120}), "from 240 to 100000000 ticks");
    refused(&mut app, "add_pattern", json!({"group": 0, "length": 120}), "from 240 to 100000000 ticks");
    assert_eq!(project(&app).groups[0].patterns[0].notes.len(), 2);
}

#[test]
fn an_edit_while_recording_is_its_own_undo_step() {
    let mut app = blank();
    let was = project(&app).tempo;
    {
        let mut d = app.doc.as_ref().unwrap().borrow_mut();
        d.begin_take("Record");
        d.add_note(0, 0, note(0, 0, 60)).unwrap();
    }
    call(&mut app, "set_tempo", json!({"bpm": 99}));
    app.doc.as_ref().unwrap().borrow_mut().end_take();
    assert_eq!(call(&mut app, "undo", json!({})), json!({"undone": "Tempo"}));
    let p = project(&app);
    assert_eq!(p.tempo, was, "the client's edit alone is undone");
    assert_eq!(p.groups[0].patterns[0].notes.len(), 1, "what was recorded before it stays");
}
