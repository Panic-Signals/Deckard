use super::*;
use deckard_model::AudioSource;
use deckard_plugins::native::{Class, Engine as NativeEngine};

#[derive(Default)]
struct NoteGate(bool);

impl NativeEngine for NoteGate {
    fn set_param(&mut self, _: u32, _: f64) {}

    fn note_on(&mut self, pitch: u8, _: u8) {
        self.0 |= pitch == 60;
    }

    fn note_off(&mut self, pitch: u8) {
        if pitch == 60 {
            self.reset();
        }
    }

    fn reset(&mut self) {
        self.0 = false;
    }

    fn has_note_input(&self) -> bool {
        true
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], _: &Transport) {
        if !self.0 {
            left.fill(0.0);
            right.fill(0.0);
        }
    }
}

static NOTE_GATE: Class = Class {
    cid: *b"DKRDTESTNOTEFX01",
    name: "NoteGate",
    instrument: false,
    params: &[],
    pages: &[],
    make: |_| Box::<NoteGate>::default(),
    scope: false,
    live_only: false,
};

fn render_blocks(engine: &mut Engine, blocks: usize) -> f32 {
    let mut out = vec![0.0; blocks * 512 * 2];
    for block in out.chunks_exact_mut(1024) {
        engine.process(block);
    }
    rms(&out)
}

fn play(engine: &mut Engine, sound: usize, pitch: i64, length: i64) {
    engine.schedule(0, Live::NoteOn { group: 0, sound, pitch, velocity: 100, length });
}

fn gate_project() -> (Project, SampleCache) {
    let mut p = project();
    p.master_level = 0.75;
    p.groups[0].patterns[0].notes.clear();
    p.groups[0].sounds[0].slots.push(plugin_slot(&NOTE_GATE));
    let id = deckard_plugins::state::PluginId::parse(&NOTE_GATE.plugin_id(), NOTE_GATE.name).unwrap();
    let gate = deckard_plugins::Plugin::native(&NOTE_GATE, id, NOTE_GATE.name, 48_000.0).shared();
    let mut cache = SampleCache::default();
    cache.test_plugins.push((Slot::Chain { group: 0, sound: 0, slot: 0 }, gate));
    (p, cache)
}

#[test]
fn live_notes_open_and_release_an_effect_on_the_target_sound() {
    let (mut p, mut cache) = gate_project();
    let s = &mut p.groups[0].sounds[0];
    s.sampler = None;
    s.channel.audio_in = AudioSource::Ext(0);
    p.groups[0].sounds.push(Sound::default());
    let (mut e, report) = Engine::new(&p, None, 48_000, Mode::Arrangement, &mut cache);
    assert!(report.chains[0][0]);
    e.stop();
    let input = LiveIn::default();
    e.live_in = Some(input.clone());
    let render = |e: &mut Engine| {
        let mut frame = [0.0; 32];
        frame[0] = 0.5;
        input.lock().unwrap().extend(std::iter::repeat_n(frame, 512));
        render_blocks(e, 1)
    };
    play(&mut e, 1, 60, HELD);
    assert!(render(&mut e) < 1e-6, "a different Sound's note must not open the gate");
    play(&mut e, 0, 60, HELD);
    assert!(render(&mut e) > 0.01, "the target Sound's note opens the gate");
    e.schedule(0, Live::NoteRelease { group: 0, sound: 0, pitch: 60 });
    assert!(render(&mut e) < 1e-6, "the release closes the gate");
    play(&mut e, 0, 60, HELD);
    assert!(render(&mut e) > 0.01);
    e.stop();
    assert!(render(&mut e) < 1e-6, "stopping releases the held effect note");

    play(&mut e, 0, 60, HELD);
    assert!(render(&mut e) > 0.01);
    p.groups[0].sounds[0].slots[0].active = false;
    e.update(&p, None, &mut cache);
    for _ in 0..4 {
        assert!(render(&mut e) > 0.01, "bypass passes the input through");
    }
    p.groups[0].sounds[0].slots[0].active = true;
    e.update(&p, None, &mut cache);
    for _ in 0..4 {
        render(&mut e);
    }
    assert!(render(&mut e) < 1e-6, "re-enabling the effect cannot reopen its previous note");
}

#[test]
fn timed_effect_gate_releases_the_latest_retrigger_here_and_ahead() {
    for ahead in [false, true] {
        let (p, mut cache) = gate_project();
        let (mut e, _) = Engine::new(&p, None, 48_000, Mode::Arrangement, &mut cache);
        set_sample(&mut e, vec![[0.5; 2]; 48_000], &[], true);
        e.stop();
        if ahead {
            e.render_ahead(1024, 1, 512, true);
            assert!(e.link_ahead(0, 0).is_some());
        }
        play(&mut e, 0, 60, 120);
        assert!(render_blocks(&mut e, 4) > 0.01, "the initial note opens the gate, ahead={ahead}");
        play(&mut e, 0, 60, 600);
        assert!(render_blocks(&mut e, 8) > 0.01);
        assert!(render_blocks(&mut e, 4) > 0.01, "the older note-off does not close the new gate, ahead={ahead}");
        render_blocks(&mut e, 32);
        assert!(render_blocks(&mut e, 4) < 1e-6, "the new note-off closes the gate, ahead={ahead}");
    }
}
