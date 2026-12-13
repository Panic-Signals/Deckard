//! The pictures in the DECKARD manual's "Controlling modular synths" chapter, rendered
//! (`cargo test -p deckard -- --ignored manual_shots`) into `$DECKARD_SHOTS` (else the
//! temporary folder): the CV only outputs, the LFO panel's CV section, Zhora and the
//! Tuner in the window, and the MK3's screens for each.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use deckard_model::mod_matrix::{CvRoute, ModSource};
use deckard_plugins::Transport;
use deckard_plugins::native::TuneState;
use deckard_surface::Action as A;
use eframe::egui;
use egui_kittest::Harness;

use crate::App;
use crate::layout::{Act, AddWhat, ChainTab, apply_acts, native_entry};
use deckard_doc::Chain;

fn dir() -> PathBuf {
    let d = std::env::var_os("DECKARD_SHOTS").map(PathBuf::from).unwrap_or_else(|| std::env::temp_dir().join("deckard-manual"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The Control area, below the arranger.
const CONTROL: (u32, u32, u32, u32) = (10, 390, 1250, 140);

fn drag(h: &mut Harness<'static, App>, from: egui::Pos2, to: egui::Pos2) {
    use egui::{Event, PointerButton};
    h.hover_at(from);
    h.step();
    h.event(Event::PointerButton { pos: from, button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    for i in 1..=10 {
        h.hover_at(from + (to - from) * (i as f32 / 10.0));
        h.step();
    }
    h.event(Event::PointerButton { pos: to, button: PointerButton::Primary, pressed: false, modifiers: Default::default() });
    h.run_steps(3);
}

fn harness(app: App) -> Harness<'static, App> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1500.0 + crate::layout::CONTROLLER_WIDTH, 930.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut App| app.frame(ui), app);
    h.run_steps(6);
    h
}

/// The whole window, then `crop` (x, y, w, h) of it if given.
fn window(h: &mut Harness<'static, App>, name: &str, crop: Option<(u32, u32, u32, u32)>) {
    h.run_steps(4);
    let img = h.render().unwrap();
    let img = match crop {
        Some((x, y, w, ht)) => image::imageops::crop_imm(&img, x, y, w, ht).to_image(),
        None => img,
    };
    let path = dir().join(name);
    img.save(&path).unwrap();
    eprintln!("{}", path.display());
}

/// Both of the MK3's screens, after a few frames, in the Maschine theme (or
/// `$DECKARD_SHOT_THEME`).
fn mk3(h: &mut Harness<'static, App>, name: &str) {
    h.run_steps(4);
    let app = h.state_mut();
    app.surface.set_theme(&std::env::var("DECKARD_SHOT_THEME").unwrap_or("maschine".into()));
    let px = app.surface.picture(&app.surface_view());
    let path = dir().join(name);
    let f = std::fs::File::create(&path).unwrap();
    let mut e = png::Encoder::new(f, 960, 272);
    e.set_color(png::ColorType::Rgba);
    e.set_depth(png::BitDepth::Eight);
    e.write_header().unwrap().write_image_data(&px.concat()).unwrap();
    eprintln!("{}", path.display());
}

/// An output picker's value for channel `ch` (None is 0).
fn on(ch: usize) -> f64 {
    (ch as f64 + 1.0) / 32.0
}

/// A new project on settings for a modular: Out 2 L to Out 4 R CV only, with names, and
/// In 1 L named for what comes back.
fn modular_app() -> App {
    let mut app = App { settings: crate::settings::Settings::default(), ..App::default() };
    for (i, alias) in [(2, "Pitch"), (3, "Gate"), (4, "Clock"), (5, "Env"), (6, "Filter"), (7, "Fold")] {
        app.settings.output_cv_only[i] = true;
        app.settings.output_aliases[i] = alias.into();
    }
    for i in 0..8 {
        app.settings.output_routing[i] = Some(i);
    }
    app.settings.input_aliases[0] = "Modular".into();
    quiet(&mut app);
    app.new_project();
    app
}

/// No audio device: what the plug-ins hear is only what the test feeds them.
fn quiet(app: &mut App) {
    app.output = Some(Err("no audio for the manual's pictures".into()));
}

fn set(app: &mut App, chain: Chain, slot: usize, id: u32, v: f64) {
    apply_acts(app, vec![Act::PluginParamIn(chain, slot, id, v)]);
}

/// Feeds `hz` (none: silence) to the plug-in in `slot` of `chain` until it has
/// analysed `hops` more blocks.
fn feed(app: &mut App, chain: Chain, slot: usize, hz: Option<f64>, hops: u32, effect: bool) {
    let inst = app.samples.plugins.existing(app.plugin_slot_key(chain, slot)).unwrap();
    let rate = app.output_rate();
    let t = Transport { tempo: 120.0, playing: false, quarters: 0.0, numerator: 4, denominator: 4, looped: 0.0 };
    let mut phase = 0.0f64;
    let deadline = Instant::now() + Duration::from_secs(30);
    let start = inst.park(deckard_plugins::Why::Inspect).readout().unwrap().analysed;
    let mut sent = 0u32;
    while inst.park(deckard_plugins::Why::Inspect).readout().unwrap().analysed.wrapping_sub(start) < hops {
        let mut b = [0f32; 1024];
        if let Some(hz) = hz {
            for s in &mut b {
                *s = (0.4 * (phase * std::f64::consts::TAU).sin()) as f32;
                phase = (phase + hz / rate).fract();
            }
        }
        {
            let mut p = inst.park(deckard_plugins::Why::Inspect);
            if effect {
                p.process_input(1024, &t, Some((&b, &b)));
            } else {
                p.input(&b, &b);
                p.process(1024, &t);
            }
        }
        sent += 1;
        if sent % 4 == 0 {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(Instant::now() < deadline, "never analysed");
    }
    // What it shows, now read.
    let mut p = inst.park(deckard_plugins::Why::Inspect);
    if effect {
        p.process_input(16, &t, Some((&[0.0; 16], &[0.0; 16])));
    }
}

/// Runs a Tune on sound 1's Zhora, answered by a simulated oscillator that tracks 1 V
/// an octave from C3 a little flat, until it ends.
fn tune(app: &mut App) {
    let chain = Chain::Sound(0, 0);
    let inst = app.samples.plugins.existing(app.plugin_slot_key(chain, 0)).unwrap();
    let rate = app.output_rate();
    let (mut per, mut r) = (1u32, rate);
    while r > 60_000.0 {
        (per, r) = (per * 2, r / 2.0);
    }
    let t = Transport { tempo: 120.0, playing: false, quarters: 0.0, numerator: 4, denominator: 4, looped: 0.0 };
    inst.park(deckard_plugins::Why::Inspect).process(1024, &t);
    let before = inst.park(deckard_plugins::Why::Inspect).readout().unwrap().analysed;
    app.zhora_press("tune");
    let deadline = Instant::now() + Duration::from_secs(240);
    let (mut hops, mut phase) = (0u32, 0f64);
    loop {
        {
            let mut z = inst.park(deckard_plugins::Why::Inspect);
            z.process(1024, &t);
            if z.readout().unwrap().state != TuneState::Tuning {
                break;
            }
            let v = z.cv(0, 1024).unwrap().1[1023] as f64;
            // An oscillator a little off 1 V/octave, as real ones are.
            let hz = (v.abs() <= 0.3 + 1e-4).then(|| 258.0 * 2f64.powf(v * 10.0 * 0.993));
            let mut b = [0f32; 1024];
            if let Some(hz) = hz {
                for s in &mut b {
                    *s = (0.5 * (phase * std::f64::consts::TAU).sin()) as f32;
                    phase = (phase + hz / rate).fract();
                }
            }
            z.input(&b, &b);
        }
        hops += 1;
        while inst.park(deckard_plugins::Why::Inspect).readout().unwrap().analysed != before.wrapping_add(hops / per) {
            std::thread::sleep(Duration::from_millis(1));
            assert!(Instant::now() < deadline, "the analysis fell silent");
        }
        assert!(Instant::now() < deadline, "the tune never finished");
    }
    app.store_plugin_states();
}

#[test]
#[ignore]
fn manual_shots() {
    use deckard_plugins::zhora::*;
    let mut app = modular_app();

    // LFO 1, a triangle, on Filter CV; ENV 2 on Fold CV.
    app.surface_act(A::Lfo("create", 1, 0.0));
    app.surface_act(A::Lfo("shape", 1, 3.0));
    app.surface_act(A::Lfo("create", 2, 0.0));
    app.surface_act(A::Lfo("env", 2, 0.0));
    app.doc
        .as_ref()
        .unwrap()
        .borrow_mut()
        .set_cv_routes(vec![
            CvRoute { low: -0.25, high: 0.75, ..CvRoute::new(ModSource::Lfo(1), 6) },
            CvRoute { low: 0.0, high: 0.8, ..CvRoute::new(ModSource::Lfo(2), 7) },
        ])
        .unwrap();

    // Zhora on sound 1, its signals on the first four CV channels, listening on In 1 L.
    (app.group, app.sound, app.chain_tab, app.channel) = (0, 0, ChainTab::Sound, false);
    app.add_slot(AddWhat::Plugin(native_entry(&CLASS)));
    app.slot = Some(0);
    app.slot_plugin_in(Chain::Sound(0, 0), 0).unwrap();
    let z = Chain::Sound(0, 0);
    for (id, ch) in [(PITCH_OUT, 2), (GATE_OUT, 3), (CLOCK_OUT, 4), (ENV_OUT, 5)] {
        set(&mut app, z, 0, id, on(ch));
    }
    set(&mut app, z, 0, INPUT, 2.0 / 33.0);
    for (id, v) in [(ATTACK, 0.35), (DECAY, 0.45), (SUSTAIN, 0.6), (RELEASE, 0.55)] {
        set(&mut app, z, 0, id, v);
    }
    app.store_plugin_states();
    tune(&mut app);
    // Holding A3, its oscillator heard a few cents sharp.
    set(&mut app, z, 0, HOLD, 1.0);
    let sharp = Some(220.0 * 2f64.powf(3.0 / 1200.0));
    let mut h = harness(app);
    feed(h.state_mut(), z, 0, sharp, 6, false);
    mk3(&mut h, "mk3-zhora-outs.png");
    window(&mut h, "zhora.png", Some(CONTROL));
    apply_acts(h.state_mut(), vec![Act::PluginPage(1)]);
    feed(h.state_mut(), z, 0, sharp, 6, false);
    mk3(&mut h, "mk3-zhora-env.png");

    // The LFO panel, with its CV section.
    h.state_mut().lfos = true;
    window(&mut h, "cv-lfo-panel.png", Some((10, 45, 1920, 525)));

    // The mod matrix on the MK3 (SHIFT + SOLO), with the CV routes.
    {
        use deckard_mk3::Event;
        for (name, down) in [("BUTTON_SHIFT", true), ("BUTTON_SOLO", true), ("BUTTON_SOLO", false), ("BUTTON_SHIFT", false)] {
            let app = h.state_mut();
            let v = app.surface_view();
            for a in app.surface.event(&Event::Button(name, down), &v, Instant::now()) {
                app.surface_act(a);
            }
        }
        mk3(&mut h, "mk3-cv-routes.png");
    }

    // Preferences ▸ Audio ▸ Routing ▸ Output, made taller to show the CV only channels.
    h.state_mut().lfos = false;
    h.state_mut().prefs = Some(2);
    h.state_mut().routing_outputs = true;
    h.run_steps(4);
    // Its lower right corner, where egui puts the window on this size.
    let corner = egui::pos2(1512.0, 471.0);
    drag(&mut h, corner, corner + egui::vec2(0.0, 380.0));
    window(&mut h, "cv-only.png", Some((15, 322, 390, 280)));
    h.state_mut().prefs = None;

    // The Tuner, on a guitar's low E a little flat.
    let mut app = App { settings: crate::settings::Settings::default(), ..App::default() };
    quiet(&mut app);
    app.new_project();
    (app.group, app.sound, app.chain_tab, app.channel) = (0, 0, ChainTab::Sound, false);
    app.add_slot(AddWhat::Plugin(native_entry(&deckard_plugins::tuner::CLASS)));
    app.slot = Some(0);
    app.slot_plugin_in(Chain::Sound(0, 0), 0).unwrap();
    let flat_e = Some(82.41 * 2f64.powf(-7.0 / 1200.0));
    let mut h = harness(app);
    feed(h.state_mut(), Chain::Sound(0, 0), 0, flat_e, 6, true);
    mk3(&mut h, "mk3-tuner.png");
    feed(h.state_mut(), Chain::Sound(0, 0), 0, flat_e, 6, true);
    window(&mut h, "tuner.png", Some(CONTROL));
}

/// The New Sampler's EDIT page: a 4-bar 120 BPM loop, analysed, in Sync (roadmap 1d).
#[test]
#[ignore]
fn new_sampler_shots() {
    let dir = tempfile::tempdir().unwrap();
    let rate = 44_100u32;
    let beat = rate as usize / 2;
    let frames: Vec<[f32; 2]> = (0..beat * 16)
        .map(|i| {
            let k = i % beat;
            let hit = if k < 3000 { (1.0 - k as f32 / 3000.0) * ((k as f32 * 0.05).sin()) } else { 0.0 };
            let tone = (i as f32 * 110.0 * std::f32::consts::TAU / rate as f32).sin() * 0.2;
            [hit * 0.8 + tone, hit * 0.7 + tone]
        })
        .collect();
    let file = dir.path().join("Bass Loop 120bpm A1.wav");
    deckard_engine::edit::write_wav_channels(&file, &deckard_engine::sample::Sample { rate, frames }, 2).unwrap();
    let mut doc = deckard_doc::Document::new_project().unwrap();
    if doc.project().groups[0].sounds[0].slots.is_empty() {
        doc.add_slot(0, 0, 0, &deckard_doc::NewModule::Sampler).unwrap();
    }
    let spec = deckard_doc::ZoneSpec { from: deckard_doc::ZoneFrom::Template, file: Some(file.clone()), set: Vec::new() };
    doc.set_zones(0, 0, &[spec], "Load").unwrap();
    doc.set_new_sampler(0, 0, Some(&Default::default())).unwrap();
    let path = doc.project().groups[0].sounds[0].sampler.as_ref().unwrap().zones[0].sample.path.clone();
    let meta = deckard_model::new_sampler::ZoneMeta {
        file: path,
        mode: deckard_model::new_sampler::PlayMode::Sync,
        bpm: Some(120.0),
        bpm_source: deckard_model::new_sampler::BpmSource::Name,
        beats: Some(16.0),
        root: Some(45),
        cents: -12.0,
        ..Default::default()
    };
    doc.note_zone_meta(0, 0, 0, &meta).unwrap();
    let mut app = App::default();
    app.doc = Some(std::rc::Rc::new(std::cell::RefCell::new(doc)));
    app.sampling_open = true;
    let mut h = harness(app);
    h.run_steps(10);
    window(&mut h, "new-sampler-edit.png", None);
    // The MK3: SAMPLE, EDIT, its TEMPO / PITCH page; then SHIFT.
    use deckard_mk3::Event;
    let press = |h: &mut Harness<'static, App>, name: &'static str, down: bool| {
        let app = h.state_mut();
        let v = app.surface_view();
        for a in app.surface.event(&Event::Button(name, down), &v, Instant::now()) {
            app.surface_act(a);
        }
        h.run_steps(2);
    };
    for name in ["BUTTON_SAMPLE", "BUTTON_SCREEN_2", "BUTTON_RIGHT", "BUTTON_RIGHT"] {
        press(&mut h, name, true);
        press(&mut h, name, false);
    }
    mk3(&mut h, "mk3-new-sampler-tempo.png");
    press(&mut h, "BUTTON_SHIFT", true);
    mk3(&mut h, "mk3-new-sampler-shift.png");
    press(&mut h, "BUTTON_SHIFT", false);
    // Warp markers on its hits, the third pulled a little late.
    h.state_mut().warp_act(crate::layout::sampling::WarpAct::Detect);
    h.state_mut().warp_act(crate::layout::sampling::WarpAct::Move(2, 0.75));
    h.run_steps(4);
    window(&mut h, "new-sampler-warp.png", Some((200, 560, 1740, 240)));
    // Stem lanes: the separation's result put on the zone, the drums muted, the bass down.
    h.state_mut().warp_act(crate::layout::sampling::WarpAct::Clear);
    h.state_mut().path = Some(dir.path().join("x.mxprj"));
    let n = beat * 16;
    let stems = deckard_stems::Kind::ALL
        .iter()
        .enumerate()
        .map(|(k, &kind)| deckard_stems::Stem {
            kind,
            frames: (0..n)
                .map(|i| {
                    let j = i % (beat * (k + 1) / 2).max(1);
                    let hit = if j < 4000 { 1.0 - j as f32 / 4000.0 } else { 0.0 };
                    [hit * (i as f32 * 0.02 * (k + 1) as f32).sin() * 0.7; 2]
                })
                .collect(),
        })
        .collect();
    h.state_mut().finish_stem_lanes("Bass Loop 120bpm A1", rate, stems, (0, 0, 0));
    h.state_mut().lane_act(0, crate::layout::sampling::LaneAct::Mute);
    h.state_mut().lane_act(2, crate::layout::sampling::LaneAct::Gain(0.5));
    h.run_steps(6);
    window(&mut h, "new-sampler-lanes.png", Some((200, 560, 1740, 240)));
    // The MK3: on to the PLAYBACK knob page, then STEMS (after TEMPO / PITCH and SYNC).
    press(&mut h, "BUTTON_RIGHT", true);
    press(&mut h, "BUTTON_RIGHT", false);
    mk3(&mut h, "mk3-new-sampler-playback.png");
    for name in ["BUTTON_RIGHT", "BUTTON_RIGHT"] {
        press(&mut h, name, true);
        press(&mut h, name, false);
    }
    mk3(&mut h, "mk3-new-sampler-stems.png");
    // A slice of it: what it doesn't play shows dim, the ground behind it barely.
    let doc = h.state().doc.clone().unwrap();
    let (g, snd, z) = (h.state().group, h.state().sound, h.state().zone);
    doc.borrow_mut()
        .set("Start", deckard_doc::Target::Zone(g, snd, z), "play_range/low", mxprj::decode::Value::Float((n / 3) as f64))
        .unwrap();
    h.state_mut().sampling.selection = Some((n / 3, n));
    mk3(&mut h, "mk3-new-sampler-slice.png");
}

/// Ratcheted notes in the pattern editor, with the Ratchet lane and then the Velocity
/// lane under them; and the MK3's Step page, its second knob page.
#[test]
#[ignore]
fn ratchet_shots() {
    use deckard_model::Note;
    use deckard_model::ratchet::{Ratchet, Shape};
    let mut app = App { settings: crate::settings::Settings::default(), ..App::default() };
    quiet(&mut app);
    app.new_project();
    let note = |position, length, velocity, ratchet| Note {
        ratchet,
        expr: None,
        sound: 0,
        position,
        length,
        pitch: 60,
        velocity,
        probability: 100,
    };
    let down = Ratchet { repeats: 4, shape: Shape::Down, floor: 20, ceiling: 127 };
    let up = Ratchet { repeats: 8, shape: Shape::Up, floor: 0, ceiling: 127 };
    let notes = vec![note(0, 960, 110, down), note(1920, 1920, 40, up), note(1440, 240, 100, Ratchet::default())];
    apply_acts(&mut app, vec![Act::EditNotes { g: 0, p: 0, label: "t", remove: Vec::new(), add: notes.clone() }]);
    app.selected = vec![notes[0]];
    let mut h = harness(app);
    // (The first frame shows the sound's saved lane.)
    h.state_mut().lane = crate::layout::Lane::Ratchet;
    window(&mut h, "ratchet-lane.png", Some((0, 520, 1950, 410)));
    h.state_mut().lane = crate::layout::Lane::Velocity;
    window(&mut h, "ratchet-velocity.png", Some((0, 520, 1950, 410)));
    // The MK3: STEP, then the second knob page.
    use deckard_mk3::Event;
    for name in ["BUTTON_STEP", "BUTTON_RIGHT"] {
        for down in [true, false] {
            let app = h.state_mut();
            let v = app.surface_view();
            for a in app.surface.event(&Event::Button(name, down), &v, Instant::now()) {
                app.surface_act(a);
            }
            h.run_steps(2);
        }
    }
    mk3(&mut h, "mk3-ratchet.png");
}

/// The Session Recorder window (manual: "Session recording"), mid-set: a running set
/// timer, the scrolling waveform and the L/R meters, in the default Maschine theme. The
/// window reads `session.view`, so no audio engine is needed — the state is set directly.
#[test]
#[ignore]
fn session_recorder_shots() {
    use crate::session_record::{SessionPhase, SessionView, bytes_per_second};
    use std::collections::VecDeque;

    let mut app = App { settings: crate::settings::Settings::default(), ..App::default() };
    quiet(&mut app);
    app.new_project();
    let mut h = harness(app);

    // A believable mid-set stereo waveform: per-bucket (left peak, right peak), the two
    // channels pulsing a little differently.
    let rate = 48_000u32;
    let mut wave: VecDeque<(f32, f32)> = VecDeque::new();
    for i in 0..180u32 {
        let t = i as f32 / 180.0;
        let env = 0.30 + 0.55 * (t * std::f32::consts::TAU * 3.0).sin().abs() * (0.6 + 0.4 * (t * 37.0).sin().abs());
        let l = (env * (0.7 + 0.3 * (t * 101.0).sin()).abs()).min(0.97);
        let r = (env * (0.7 + 0.3 * (t * 61.0).cos()).abs()).min(0.97);
        wave.push_back((l, r));
    }

    let app = h.state_mut();
    app.session_window_open = true;
    app.session.view = SessionView {
        phase: SessionPhase::Recording,
        elapsed: 2537.0, // 00:42:17
        started_label: "22:14".into(),
        meter: (0.62, 0.48),
        peak: (0.86, 0.74),
        bytes: 2537 * bytes_per_second(rate),
        free: 212_000_000_000,
        reserve: 1_000_000_000,
        rate,
        path: Some(std::path::PathBuf::from("session-night-run-2026-11-17-2214.wav")),
        wave,
        error: None,
        stopped: None,
    };
    // Cropped to the Recorder window, which egui lays out at the top-left.
    window(&mut h, "session-recorder.png", Some((6, 14, 406, 383)));
}

/// A frame sequence of the play/pause flow (arm → record → pause → resume), one PNG per
/// frame (`flow-000.png` …) in `$DECKARD_SHOTS`, for assembling into a demo GIF with
/// ffmpeg. The clock advances a second per recording frame and holds while paused; the
/// stereo waveform scrolls while recording and freezes while paused.
#[test]
#[ignore]
fn session_recorder_flow_frames() {
    use crate::session_record::{SessionPhase, SessionView, bytes_per_second};
    use std::collections::VecDeque;

    let mut app = App { settings: crate::settings::Settings::default(), ..App::default() };
    quiet(&mut app);
    app.new_project();
    let mut h = harness(app);
    let rate = 48_000u32;

    const CAP: usize = 180;
    // A continuous stereo signal: global bucket index `g` -> (left peak, right peak).
    let sig = |g: f32, amp: f32| -> (f32, f32) {
        let env = amp * (0.35 + 0.5 * (g * 0.11).sin().abs() * (0.6 + 0.4 * (g * 0.027).sin().abs()));
        let l = (env * (0.7 + 0.3 * (g * 0.9).sin()).abs()).min(0.97);
        let r = (env * (0.7 + 0.3 * (g * 0.5).cos()).abs()).min(0.97);
        (l, r)
    };

    h.state_mut().session_window_open = true;

    let mut g = 0.0f32;
    let mut elapsed = 0.0f64;
    let mut wave: VecDeque<(f32, f32)> = (0..CAP).map(|_| (0.012, 0.012)).collect();
    let mut frame = 0u32;

    // (phase, frames to hold, is the transport running, waveform amplitude).
    let beats = [
        (SessionPhase::Armed, 3u32, false, 0.0f32),
        (SessionPhase::Recording, 9, true, 0.95),
        (SessionPhase::Paused, 4, false, 0.0),
        (SessionPhase::Recording, 9, true, 0.95),
    ];
    for (phase, frames, running, amp) in beats {
        for _ in 0..frames {
            if running {
                for _ in 0..22 {
                    wave.push_back(sig(g, amp));
                    g += 1.0;
                    if wave.len() > CAP {
                        wave.pop_front();
                    }
                }
                elapsed += 1.0;
            }
            let (meter, peak) = if running {
                let p = 0.45 + 0.25 * (g * 0.3).sin().abs();
                ((p * 0.8, p * 0.66), (p.min(0.97), (p * 0.85).min(0.97)))
            } else {
                ((0.015, 0.015), (0.0, 0.0))
            };
            h.state_mut().session.view = SessionView {
                phase,
                elapsed,
                started_label: "22:14".into(),
                meter,
                peak,
                bytes: (elapsed as u64) * bytes_per_second(rate),
                free: 212_000_000_000,
                reserve: 1_000_000_000,
                rate,
                path: Some(std::path::PathBuf::from("session-night-run-2026-11-19-2214.wav")),
                wave: wave.clone(),
                error: None,
                stopped: None,
            };
            window(&mut h, &format!("flow-{frame:03}.png"), Some((6, 14, 406, 383)));
            frame += 1;
        }
    }
}

/// The whole window in the desktop theme `$DECKARD_SHOT_DESKTOP` (LCD: `$DECKARD_SHOT_LCD`):
/// the Ideas, Song, Mix and LFO views, and the Sampling page.
#[test]
#[ignore]
fn desktop_theme_shots() {
    let theme = std::env::var("DECKARD_SHOT_DESKTOP").unwrap_or("palenight".into());
    let mut app = App { settings: crate::settings::Settings::default(), ..App::default() };
    app.settings.desktop_theme = theme.clone();
    if let Ok(mode) = std::env::var("DECKARD_SHOT_LCD") {
        app.settings.lcd_mode = mode;
    }
    quiet(&mut app);
    app.new_project();
    let mut h = harness(app);
    window(&mut h, &format!("desktop-{theme}-ideas.png"), None);
    h.state_mut().song_view = true;
    window(&mut h, &format!("desktop-{theme}-song.png"), None);
    h.state_mut().song_view = false;
    h.state_mut().mixer = true;
    window(&mut h, &format!("desktop-{theme}-mix.png"), None);
    h.state_mut().mixer = false;
    h.state_mut().lfos = true;
    window(&mut h, &format!("desktop-{theme}-lfos.png"), None);
    h.state_mut().lfos = false;
    h.state_mut().sampling_open = true;
    window(&mut h, &format!("desktop-{theme}-sampling.png"), None);
}

/// The Modulation chapter's LFOs page: the LFO panel over the modulation matrix, with a
/// stepped LFO at its playhead, and the same LFO on the MK3's screens.
#[test]
#[ignore]
fn lfo_matrix_shots() {
    use deckard_model::lfo::{Lfo, RATES, Shape};
    use deckard_model::mod_matrix::{ModRoute, ModSource};

    let mut app = App { settings: crate::settings::Settings::default(), ..App::default() };
    quiet(&mut app);
    app.new_project();
    {
        let doc = app.doc.clone().unwrap();
        let mut d = doc.borrow_mut();
        for s in 0..2 {
            if d.project().groups[0].sounds[s].slots.is_empty() {
                d.add_slot(0, s, 0, &deckard_doc::NewModule::Sampler).unwrap();
            }
        }
        let n = d.project().groups[0].sounds[0].slots.len();
        d.add_slot(0, 0, n, &deckard_doc::NewModule::Effect("Filter")).unwrap();
    }
    let half = RATES.iter().position(|r| r.0 == "1/2").unwrap();
    let stepped = Lfo { shape: Shape::Triangle, sync: true, rate: half, phase: 90.0, level: 0.8, quantize: 8, ..Lfo::new(1) };
    apply_acts(&mut app, vec![Act::SetLfo(stepped), Act::SetLfo(Lfo::new(2)), Act::FocusLfo(1), Act::ToggleLfos]);
    (app.group, app.sound) = (0, 0);

    // LFO 1 on sound 1's filter, LFO 2 on its Sampler and on sound 2's.
    let route = |app: &App, s: usize, slot: usize, knob: &str, source: ModSource| {
        let all = crate::mod_slots::destinations(app, 0, s, slot);
        let names: Vec<&str> = all.iter().map(|d| d.name.as_str()).collect();
        let d = all.iter().find(|d| d.name.eq_ignore_ascii_case(knob)).unwrap_or_else(|| panic!("no {knob} in {names:?}"));
        ModRoute::new(source, slot, &d.module, d.param.clone())
    };
    let filter = app.doc.as_ref().unwrap().borrow().project().groups[0].sounds[0].slots.len() - 1;
    let first = vec![
        ModRoute { low: 0.2, high: 0.9, ..route(&app, 0, filter, "Cutoff", ModSource::Lfo(1)) },
        ModRoute { low: 0.4, high: 0.6, ..route(&app, 0, 0, "Tune", ModSource::Lfo(2)) },
    ];
    let second = vec![ModRoute { low: 0.3, high: 1.0, ..route(&app, 1, 0, "Pan", ModSource::Pressure) }];
    apply_acts(&mut app, vec![Act::ModRoutes(0, 0, first), Act::ModRoutes(0, 1, second)]);

    let mut h = harness(app);
    window(&mut h, "lfos-full.png", None);
    {
        use deckard_mk3::Event;
        for (name, down) in [("BUTTON_SHIFT", true), ("BUTTON_SELECT", true), ("BUTTON_SELECT", false), ("BUTTON_SHIFT", false)] {
            let app = h.state_mut();
            let v = app.surface_view();
            for a in app.surface.event(&Event::Button(name, down), &v, Instant::now()) {
                app.surface_act(a);
            }
        }
        mk3(&mut h, "mk3-lfo.png");
    }
}

/// Sampling ▸ RECORD with Source App (manual: "Sampling from another app"): a stand-in
/// list of applications, so nothing from this machine shows, and no real capture.
#[test]
#[ignore]
fn record_app_shots() {
    use crate::layout::sampling::RecParam;
    use deckard_app_capture::{AppId, AppInfo, Format, Target};

    fn apps() -> Result<Vec<AppInfo>, String> {
        let app = |id: &str, name: &str| AppInfo { id: AppId(id.into()), name: name.into(), live: false };
        Ok(vec![app("com.apple.Music", "Music"), app("org.mozilla.firefox", "Firefox"), app("com.spotify.client", "Spotify")])
    }
    fn open(_: &Target, _: crate::recorder::AppErrorFn) -> Result<Format, String> {
        Ok(Format { rate: 48_000, channels: 2 })
    }

    let mut app = App { settings: crate::settings::Settings::default(), ..App::default() };
    quiet(&mut app);
    app.new_project();
    app.sampling_open = true;
    app.sampling.tab = 0;
    app.recorder.with_app_lister(apps);
    app.recorder.with_app_opener(open);
    app.recorder.view.set(RecParam::Source, crate::recorder::SOURCE_APP as i64);
    let mut h = harness(app);
    h.run_steps(10);
    window(&mut h, "sampling-record-app.png", Some((208, 535, 900, 385)));
}

/// The synths chapter's Tribe pictures: its Voice page in the Control area and on the
/// MK3, and its Side-Chain Input page with another sound chosen as the partner.
#[test]
#[ignore]
fn tribe_shots() {
    let tribe = deckard_plugins::native::CLASSES.iter().copied().find(|c| c.name == "Tribe").unwrap();
    let mut app = App { settings: crate::settings::Settings::default(), ..App::default() };
    quiet(&mut app);
    app.new_project();
    // A Tribe on sound 2 as the partner, then the one shown on sound 1, hearing it.
    for sound in [1, 0] {
        (app.group, app.sound, app.chain_tab, app.channel) = (0, sound, ChainTab::Sound, false);
        app.add_slot(AddWhat::Plugin(native_entry(tribe)));
    }
    app.slot = Some(0);
    app.slot_plugin_in(Chain::Sound(0, 0), 0).unwrap();
    app.doc.as_ref().unwrap().borrow_mut().set_chain_sidechain(Chain::Sound(0, 0), 0, Some(deckard_model::ScSource::Sound(0, 1))).unwrap();
    // Ring Mod (parameter 20) up, as the partner page would be used.
    set(&mut app, Chain::Sound(0, 0), 0, 20, 0.6);
    let mut h = harness(app);
    mk3(&mut h, "mk3-tribe.png");
    window(&mut h, "tribe.png", Some(CONTROL));
    apply_acts(h.state_mut(), vec![Act::PluginPage(3)]);
    window(&mut h, "tribe-partner.png", Some(CONTROL));
    apply_acts(h.state_mut(), vec![Act::PluginPage(4)]);
    window(&mut h, "tribe-side-chain.png", Some(CONTROL));
}

/// What's New's pictures for 0.11.0: the Ideas view's grid of pattern places, and the
/// Mixer's large meters.
#[test]
#[ignore]
fn whats_new_0_11_shots() {
    use crate::layout::Channel;
    use deckard_doc::Target;
    let mut app = App { settings: crate::settings::Settings::default(), ..App::default() };
    quiet(&mut app);
    app.new_project();
    let names = ["Drums", "Bass", "Keys", "Lead", "Vox", "FX"];
    {
        let mut d = app.doc.as_ref().unwrap().borrow_mut();
        while d.project().groups.len() < names.len() {
            d.add_group().unwrap();
        }
        let places: [&[(usize, &str)]; 6] = [
            &[(0, "Intro"), (1, "Main"), (2, "Fill"), (4, "Break")],
            &[(1, "Main"), (2, "Octaves")],
            &[(0, "Pads"), (1, "Stabs"), (4, "Swell")],
            &[(1, "Hook"), (3, "Answer")],
            &[(1, "Chops")],
            &[(0, "Riser"), (4, "Sweep")],
        ];
        for (g, places) in places.iter().enumerate() {
            d.rename(Target::Group(g), names[g]).unwrap();
            for &(slot, name) in *places {
                let pattern = d.add_pattern_in_slot(g, 0, slot, name).unwrap();
                if slot == 1 {
                    d.assign_pattern(0, g, Some(pattern)).unwrap();
                }
            }
        }
    }
    (app.group, app.sound, app.scene, app.pattern) = (0, 0, 0, 1);
    let mut h = harness(app);
    window(&mut h, "ideas-grid.png", Some((11, 44, 654, 342)));

    h.state_mut().mixer = true;
    h.state_mut().mixer_sounds = false;
    h.state_mut().mixer_sections.large_meters = true;
    h.run_steps(4);
    let levels = [0.82f32, 0.6, 0.45, 0.52, 0.38, 0.24];
    let app = h.state_mut();
    app.meters = levels.iter().map(|&l| vec![(l, l * 0.9)]).collect();
    app.rms_meters = levels.iter().map(|&l| vec![(l * 0.45, l * 0.4)]).collect();
    (app.master_meter, app.master_rms) = ((0.9, 0.86), (0.45, 0.42));
    for (g, &l) in levels.iter().enumerate() {
        app.headroom.insert(Channel::Group(g), l * 1.12);
        app.peaks.insert(Channel::Group(g), [(l * 1.12, Instant::now()), (l * 1.05, Instant::now())]);
    }
    app.headroom.insert(Channel::Master, 0.98);
    app.peaks.insert(Channel::Master, [(0.98, Instant::now()), (0.95, Instant::now())]);
    app.meters_at = Some(Instant::now());
    h.step();
    let img = image::imageops::crop_imm(&h.render().unwrap(), 11, 72, 466, 420).to_image();
    img.save(dir().join("mixer-large-meters.png")).unwrap();
}
