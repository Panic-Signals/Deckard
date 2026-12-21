//! The Looper on screen: its cassette in the mixer's panel and for the controller.

use super::*;
use deckard_plugins::native::{LooperState, LooperView};

/// Where `name` of the first sound's Looper panel was drawn.
fn part(h: &Harness<'static, App>, name: &str) -> egui::Rect {
    h.ctx.data(|d| d.get_temp(layout::strip::looper_drawn((0, 0, 0), name))).unwrap_or_else(|| panic!("{name} drawn"))
}

/// The audio thread's part: `frames` more of `level` on the Looper's input, the song stopped.
fn run(h: &mut Harness<'static, App>, frames: usize, level: f32) -> LooperState {
    let inst = h.state_mut().slot_plugin(0, 0, 0).unwrap();
    let t = deckard_plugins::Transport { tempo: 120.0, playing: false, quarters: 0.0, numerator: 4, denominator: 4, looped: 0.0 };
    let block = [level; 256];
    let mut g = inst.peek_wait();
    for _ in 0..frames / 256 {
        g.input(&block, &block);
        g.process(256, &t);
    }
    // (What it asks of the app isn't these tests': the song stays stopped.)
    while g.take_request().is_some() {}
    g.looper().unwrap().state
}

/// A click on `name` of the panel.
fn press(h: &mut Harness<'static, App>, name: &str) {
    let at = part(h, name).center();
    click(h, at);
}

/// A new project with a Looper on its first sound, focused.
fn looper_harness() -> Harness<'static, App> {
    let mut h = blank_harness(false);
    // (No audio device: its thread would run the Looper too, at times of its own.)
    h.state_mut().output = Some(Err("no audio in this test".into()));
    (h.state_mut().group, h.state_mut().sound, h.state_mut().chain_tab) = (0, 0, layout::ChainTab::Sound);
    h.state_mut().add_slot(layout::AddWhat::Plugin(layout::native_entry(&deckard_plugins::looper::CLASS)));
    h.run_steps(4);
    h
}

#[test]
fn the_mixer_draws_a_loopers_cassette_beside_its_knobs() {
    let mut h = looper_harness();
    let p = project_of(&h);
    assert!(p.groups[0].sounds[0].slots[0].is_instrument(), "{}", h.state().status);
    h.state_mut().mixer = true;
    h.run_steps(4);
    let r = part(&h, "cassette");
    assert!(r.width() > 100.0 && (r.width() / r.height() - 1.6).abs() < 0.01, "{r:?}");
    // Under it, its buttons and its loop's waveform, all in the panel's left part.
    let (rec, wave) = (part(&h, "record"), part(&h, "wave"));
    assert!(rec.top() >= r.bottom() && wave.top() >= rec.bottom(), "{r:?} {rec:?} {wave:?}");
    assert!(part(&h, "double").right() <= wave.right() + 0.5, "the buttons fit the panel's left part");
    if let Some(dir) = render_dir() {
        // (With a loop in it: four bars at 120, a decaying strum on each beat.)
        let frames: Vec<[f32; 2]> = (0..8 * 48_000)
            .map(|i| {
                let t = (i % 24_000) as f32 / 48_000.0;
                [(t * 880.0).sin() * (-t * 6.0).exp() * 0.8 * (0.5 + 0.5 * ((i / 24_000) % 4) as f32 / 3.0); 2]
            })
            .collect();
        // Recorded the usual way, so it has its bars and tempo.
        let inst = h.state_mut().slot_plugin(0, 0, 0).unwrap();
        {
            let mut g = inst.peek_wait();
            let t = deckard_plugins::Transport { tempo: 120.0, playing: false, quarters: 0.0, numerator: 4, denominator: 4, looped: 0.0 };
            g.set_param(deckard_plugins::looper::START, 1.0);
            for block in frames.chunks(256) {
                let x: Vec<f32> = block.iter().map(|f| f[0]).collect();
                g.input(&x, &x);
                g.process(block.len(), &t);
            }
            g.set_param(deckard_plugins::looper::STOP, 1.0);
            g.process(256, &t);
            while g.take_request().is_some() {}
        }
        h.run_steps(4);
        h.render().unwrap().save(dir.join("looper-mix.png")).unwrap();
    }
}

#[test]
fn the_controller_gets_the_focused_loopers_cassette() {
    let mut h = looper_harness();
    h.state_mut().slot = Some(0);
    let tape = h.state().focused_cassette().expect("a Looper is focused");
    assert!(!tape.loaded && !tape.lit && tape.label.is_empty(), "{tape:?}");
    // A loop put in it shows on the label.
    let inst = h.state_mut().slot_plugin(0, 0, 0).unwrap();
    inst.peek_wait().loop_load(&vec![[0.1f32; 2]; 96_000], 48_000);
    assert!(h.state().focused_cassette().unwrap().loaded);
    // Another sound focused: none.
    h.state_mut().sound = 1;
    assert_eq!(h.state().focused_cassette(), None);
}

#[test]
fn a_cassette_says_what_its_looper_is_doing() {
    let view = |state, bars, tempo: f64| LooperView { state, bars, tempo, seconds: 8.0, place: 0.5, turns: 0.25, ..Default::default() };
    let c = crate::looper::cassette_of(&view(LooperState::Loaded, 4, 120.0), 0.0);
    assert_eq!((c.label.as_str(), c.loaded, c.lit, c.place, c.turns), ("4 bars · 120.00", true, false, 0.5, 0.25));
    assert_eq!(crate::looper::cassette_of(&view(LooperState::Loaded, 1, 97.5), 0.0).label, "1 bar · 97.50");
    assert_eq!(crate::looper::cassette_of(&view(LooperState::Loaded, 0, 120.0), 0.0).label, "8.0 s", "not whole bars");
    let rec = crate::looper::cassette_of(&view(LooperState::Recording, 0, 0.0), 0.0);
    assert!(rec.lit && rec.loaded && rec.label == "8.0 s");
    assert!(crate::looper::cassette_of(&view(LooperState::Dubbing, 4, 120.0), 0.0).lit);
    // Armed: the light blinks.
    let armed = view(LooperState::Armed, 4, 120.0);
    assert!(crate::looper::cassette_of(&armed, 0.1).lit && !crate::looper::cassette_of(&armed, 0.3).lit);
    let empty = crate::looper::cassette_of(&view(LooperState::Empty, 0, 0.0), 0.0);
    assert!(!empty.loaded && !empty.lit && empty.label.is_empty());
}

/// Record is one button: a press records, the next stops. Clear empties the loop.
#[test]
fn the_record_button_starts_and_then_stops() {
    let mut h = looper_harness();
    h.state_mut().mixer = true;
    h.run_steps(4);
    assert_eq!(run(&mut h, 256, 0.0), LooperState::Empty);
    press(&mut h, "record");
    assert_eq!(run(&mut h, 48_000, 0.25), LooperState::Recording);
    press(&mut h, "record");
    assert_eq!(run(&mut h, 256, 0.0), LooperState::Loaded, "the same button stops it");
    // On a loop it dubs (waiting for the song here), and stops that too.
    press(&mut h, "record");
    assert_eq!(run(&mut h, 256, 0.0), LooperState::Dubbing);
    press(&mut h, "record");
    assert_eq!(run(&mut h, 256, 0.0), LooperState::Loaded);
    press(&mut h, "clear");
    assert_eq!(run(&mut h, 256, 0.0), LooperState::Empty);
    // The settings page has no trigger among its knobs.
    let knobs: Vec<(String, egui::Rect)> = h.ctx.data(|d| d.get_temp(egui::Id::new("deckard-knobs"))).unwrap_or_default();
    assert!(!knobs.iter().any(|(n, _)| ["START", "STOP", "CLEAR"].contains(&n.as_str())), "{knobs:?}");
}

/// The waveform drags to another sound as a take: a file of its own that holds the loop.
#[test]
fn the_waveform_drags_out_as_a_take() {
    let tmp = tempfile::tempdir().unwrap();
    let mut h = looper_harness();
    h.state_mut().path = Some(tmp.path().join("Song.mxprj"));
    h.state_mut().mixer = true;
    let inst = h.state_mut().slot_plugin(0, 0, 0).unwrap();
    let frames: Vec<[f32; 2]> = (0..44_100).map(|i| [(i as f32 * 0.01).sin() * 0.5; 2]).collect();
    inst.peek_wait().loop_load(&frames, 44_100);
    h.run_steps(4);
    let wave = part(&h, "wave");
    let slot = deckard_plugins::Slot::Sound { group: 0, sound: 0 };
    assert_eq!(h.state().loop_wave(slot, 100).len(), 100);
    let take = h.state().loop_take(slot).expect("a take written");
    assert!(take.starts_with(tmp.path().join("Recordings")), "{take:?}");
    let written = deckard_engine::sample::Sample::load(&take).unwrap();
    assert_eq!((written.rate, written.frames.len()), (44_100, 44_100));
    assert!(written.frames.iter().zip(&frames).skip(2_000).take(40_000).all(|(a, b)| a == b), "the loop, sample for sample");
    // A drag from the waveform carries a take.
    h.hover_at(wave.center());
    h.step();
    h.event(Event::PointerButton { pos: wave.center(), button: PointerButton::Primary, pressed: true, modifiers: Default::default() });
    h.step();
    for k in 1..=4 {
        h.event(Event::PointerMoved(wave.center() + egui::Vec2::new(0.0, -20.0 * k as f32)));
        h.step();
    }
    assert!(egui::DragAndDrop::has_payload_of_type::<layout::sampling::DraggedTake>(&h.ctx), "the drag carries the loop");
}
