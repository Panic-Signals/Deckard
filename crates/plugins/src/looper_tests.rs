//! The Looper (docs/superpowers/specs/2026-12-01-looper-design.md): its states, its
//! triggers, how it follows the song and what it asks of the app.

use crate::Transport;
use crate::looper::{BARS_DOUBLE, BARS_HALVE, CLASS, CLEAR, INERTIA, LENGTH, MODE, MONITOR, SET_TEMPO, SPEED, START, STOP};
use crate::native::{Instance, LooperState, LooperView, Request};

const SR: f64 = 48_000.0;
/// A bar of 4/4 at 120 BPM.
const BAR: usize = 96_000;
const BLOCK: usize = 256;

/// A Looper with a transport: 120 BPM, 4/4, the song stopped at its start.
struct Rig {
    inst: Instance,
    t: Transport,
    /// Frames run so far (what `input` is asked for).
    clock: usize,
}

impl Rig {
    fn new() -> Rig {
        let t = Transport { tempo: 120.0, playing: false, quarters: 0.0, numerator: 4, denominator: 4, looped: 0.0 };
        Rig { inst: Instance::new(&CLASS, SR), t, clock: 0 }
    }

    /// Run `frames`, the input `input(frame)` on both sides; the left output.
    fn run_with(&mut self, frames: usize, input: impl Fn(usize) -> f32) -> Vec<f32> {
        let mut out = Vec::with_capacity(frames);
        let mut done = 0;
        while done < frames {
            let n = BLOCK.min(frames - done);
            let x: Vec<f32> = (0..n).map(|i| input(self.clock + i)).collect();
            self.inst.input(&x, &x);
            let (l, _) = self.inst.process_input(n, &self.t, None);
            out.extend_from_slice(l);
            if self.t.playing {
                self.t.quarters += n as f64 * self.t.tempo / 60.0 / SR;
            }
            self.clock += n;
            done += n;
        }
        out
    }

    fn run(&mut self, frames: usize) -> Vec<f32> {
        self.run_with(frames, |_| 0.0)
    }

    /// A press and release of trigger `id`, then a block for it to be taken in.
    fn press(&mut self, id: u32) {
        self.inst.set_param(id, 1.0);
        self.inst.set_param(id, 0.0);
        self.run(BLOCK);
    }

    fn view(&self) -> LooperView {
        self.inst.looper().expect("a Looper")
    }

    fn state(&self) -> LooperState {
        self.view().state
    }

    fn requests(&mut self) -> Vec<Request> {
        std::iter::from_fn(|| self.inst.take_request()).collect()
    }

    fn loop_frames(&self) -> Vec<[f32; 2]> {
        let mut all = Vec::new();
        let mut part = vec![[0.0; 2]; 4096];
        loop {
            let k = self.inst.loop_copy(all.len(), &mut part);
            if k == 0 {
                return all;
            }
            all.extend_from_slice(&part[..k]);
        }
    }

    /// With the song stopped: a first pass of `frames` of `input`, closed with Stop.
    /// Monitor is turned off after, so what plays is the loop alone.
    fn recorded(frames: usize, input: impl Fn(usize) -> f32) -> Rig {
        let mut r = Rig::new();
        r.inst.set_param(START, 1.0);
        r.inst.set_param(START, 0.0);
        r.run_with(frames, input);
        r.inst.set_param(STOP, 1.0);
        r.inst.set_param(STOP, 0.0);
        r.run(BLOCK);
        r.inst.set_param(MONITOR, 0.0);
        r
    }
}

#[test]
fn it_is_listed_as_an_instrument_that_hears_its_sounds_input() {
    assert!(CLASS.instrument);
    assert_eq!(crate::native::CLASSES.last().map(|c| c.name), Some("Looper"));
    let r = Rig::new();
    assert_eq!(r.inst.input_source(), Some(crate::native::InputSource::Sound));
    assert_eq!(r.state(), LooperState::Empty);
}

/// With the song stopped: Start records, Stop closes the loop, Start waits to dub with
/// the song, Start again lets go, Clear empties.
#[test]
fn start_and_stop_record() {
    let mut r = Rig::new();
    r.press(STOP);
    assert_eq!(r.state(), LooperState::Empty, "Stop with nothing recording");
    r.press(START);
    assert_eq!(r.state(), LooperState::Recording);
    r.run(4 * BAR);
    r.press(STOP);
    assert_eq!(r.state(), LooperState::Loaded);
    r.press(STOP);
    assert_eq!(r.state(), LooperState::Loaded, "Stop does nothing to a loop");
    r.press(START);
    assert_eq!(r.state(), LooperState::Dubbing);
    r.press(START);
    assert_eq!(r.state(), LooperState::Loaded, "Start ends a dub");
    r.press(CLEAR);
    assert_eq!(r.state(), LooperState::Empty);
    assert!(r.loop_frames().is_empty());
}

/// Start closes a first pass too, and goes straight on to dub.
#[test]
fn start_closes_the_first_pass_and_dubs() {
    let mut r = Rig::new();
    r.press(START);
    r.run(4 * BAR);
    r.press(START);
    assert_eq!(r.state(), LooperState::Dubbing);
    assert!(r.view().seconds > 7.9);
}

#[test]
fn clear_empties_from_any_state() {
    for presses in [&[START][..], &[START, STOP], &[START, STOP, START]] {
        let mut r = Rig::new();
        for &p in presses {
            r.press(p);
            r.run(BAR);
        }
        r.press(CLEAR);
        assert_eq!(r.state(), LooperState::Empty, "after {presses:?}");
    }
}

/// A trigger acts once as its value rises, reads 0 after, and is nothing to store.
#[test]
fn a_trigger_fires_once_a_press() {
    let mut r = Rig::new();
    r.inst.take_dirty();
    r.inst.set_param(START, 1.0);
    r.run(BLOCK);
    assert_eq!(r.state(), LooperState::Recording);
    assert_eq!(r.inst.param_value(START), 0.0);
    assert!(!r.inst.take_dirty(), "nothing to store or undo");
    r.inst.set_param(START, 0.0);
    r.run(BLOCK);
    assert_eq!(r.state(), LooperState::Recording, "the release does nothing");
    // Held high and set high again (a controller repeating itself): not a new press.
    r.inst.set_param(STOP, 1.0);
    r.inst.set_param(STOP, 1.0);
    r.run(BLOCK);
    assert_eq!(r.state(), LooperState::Loaded);
}

/// Two presses within one block both count.
#[test]
fn two_presses_in_a_block_both_count() {
    let mut r = Rig::new();
    for _ in 0..2 {
        r.inst.set_param(START, 1.0);
        r.inst.set_param(START, 0.0);
    }
    r.run(BLOCK);
    assert_ne!(r.state(), LooperState::Recording, "started and closed");
}

#[test]
fn notes_press_the_triggers() {
    let mut r = Rig::new();
    r.inst.note_on(60, 100);
    r.run(BLOCK);
    assert_eq!(r.state(), LooperState::Recording);
    r.run(BAR);
    r.inst.note_on(62, 100);
    r.run(BLOCK);
    assert_eq!(r.state(), LooperState::Loaded);
    r.inst.note_on(64, 100);
    r.run(BLOCK);
    assert_eq!(r.state(), LooperState::Empty);
}

/// The first pass with the song stopped sets the tempo from its length and starts the song.
#[test]
fn the_first_pass_sets_the_tempo_and_starts_the_song() {
    let mut r = Rig::recorded(8 * 48_000, |_| 0.1);
    assert_eq!(r.requests(), vec![Request::Tempo(120.0), Request::Play { from_start: true }]);
    let v = r.view();
    assert_eq!((v.bars, v.tempo), (4, 120.0));
    assert!((v.seconds - 8.0).abs() < 0.01);
    // 13 s: 8 bars near 148, not 4 at 74.
    let mut r = Rig::recorded(13 * 48_000, |_| 0.1);
    let Some(Request::Tempo(t)) = r.requests().first().copied() else { panic!("a tempo") };
    assert!((t - 147.69).abs() < 0.05, "{t}");
    assert_eq!(r.view().bars, 8);
}

#[test]
fn with_set_tempo_off_the_tempo_is_left_alone() {
    let mut r = Rig::new();
    r.inst.set_param(SET_TEMPO, 0.0);
    r.press(START);
    r.run(3 * 48_000);
    r.press(STOP);
    assert_eq!(r.requests(), vec![Request::Play { from_start: true }]);
    assert_eq!(r.view().tempo, 120.0, "made at the project's tempo");
}

/// A loop sounds only while the song plays, and is at its start when the song is.
#[test]
fn the_loop_plays_with_the_song() {
    let ramp = |i: usize| i as f32 / (8.0 * 48_000.0);
    let mut r = Rig::recorded(8 * 48_000, ramp);
    r.requests();
    let quiet = r.run(BAR);
    assert!(quiet.iter().all(|&v| v == 0.0), "silent with the song stopped");
    assert_eq!(r.view().rate, 0.0);
    r.t.playing = true;
    r.t.quarters = 0.0;
    let out = r.run(BAR);
    // (Past the loop's faded start; the pass began a block after the press.)
    for i in [1_000, 20_000, 90_000] {
        assert!((out[i] - ramp(i)).abs() < 1e-3, "frame {i}: {} for {}", out[i], ramp(i));
    }
    assert!((r.view().rate - 1.0).abs() < 1e-6);
    // The whole loop on: back at its start.
    r.run(3 * BAR);
    let out = r.run(BAR);
    assert!((out[20_000] - ramp(20_000)).abs() < 1e-3, "{}", out[20_000]);
    // A jump in the song takes the loop with it.
    r.t.quarters = 8.0;
    r.run(BLOCK);
    let place = r.view().place;
    assert!((place - 0.5).abs() < 0.01, "two bars into four: {place}");
    // Stopped, and sent back to the start: the loop starts over with it.
    r.t.playing = false;
    r.run(BLOCK);
    r.t.quarters = 0.0;
    r.t.playing = true;
    let out = r.run(BAR);
    assert!((out[20_000] - ramp(20_000)).abs() < 1e-3, "{}", out[20_000]);
}

/// With the song playing a press waits for the bar line; the loop is whole bars and the
/// tempo is left alone.
#[test]
fn with_the_song_playing_passes_take_whole_bars() {
    let mut r = Rig::new();
    r.t.playing = true;
    r.run(BAR / 2);
    r.press(START);
    assert_eq!(r.state(), LooperState::Armed);
    r.run(BAR / 2 - 2 * BLOCK);
    assert_eq!(r.state(), LooperState::Armed, "still before the bar line");
    r.run(2 * BLOCK);
    assert_eq!(r.state(), LooperState::Recording);
    r.run(BAR + BAR / 2);
    r.press(STOP);
    assert_eq!(r.state(), LooperState::Recording, "until the bar line");
    r.run(BAR / 2);
    assert_eq!(r.state(), LooperState::Loaded);
    let v = r.view();
    assert_eq!(v.bars, 2);
    assert!((v.seconds - 4.0).abs() < 0.001, "{}", v.seconds);
    assert_eq!(r.requests(), vec![], "nothing asked of the app");
}

/// The same trigger again before the bar line takes the press back.
#[test]
fn a_waiting_press_can_be_taken_back() {
    let mut r = Rig::new();
    r.t.playing = true;
    r.run(BAR / 2);
    r.press(START);
    assert_eq!(r.state(), LooperState::Armed);
    r.press(START);
    assert_eq!(r.state(), LooperState::Empty);
    r.run(BAR);
    assert_eq!(r.state(), LooperState::Empty);
}

/// A loop recorded from the song's second bar plays where it was played.
#[test]
fn a_loop_made_mid_song_plays_where_it_was_played() {
    let mut r = Rig::new();
    r.t.playing = true;
    r.run(BAR / 2);
    r.press(START);
    // From the bar line (frame BAR) the input is a ramp over two bars.
    let ramp = |i: usize| i.saturating_sub(BAR) as f32 / (2.0 * BAR as f32);
    r.run_with(BAR / 2 - BLOCK, ramp);
    r.run_with(BAR + BAR / 2, ramp);
    r.press(STOP);
    // (One block past the bar line, where the pass ends.)
    r.run_with(BAR / 2, ramp);
    assert_eq!(r.state(), LooperState::Loaded);
    r.inst.set_param(MONITOR, 0.0);
    // A block into bar 3: the loop is a block past its own start again.
    let out = r.run(BAR);
    let want = (20_000 + BLOCK) as f32 / (2.0 * BAR as f32);
    assert!((out[20_000] - want).abs() < 1e-3, "{} for {want}", out[20_000]);
}

/// Overdub adds to the loop while the song plays; stopping the song ends the pass and
/// keeps the loop.
#[test]
fn a_dub_adds_to_the_loop_and_the_songs_stop_ends_it() {
    let mut r = Rig::recorded(8 * 48_000, |_| 0.25);
    assert_eq!(r.requests().len(), 2);
    r.t.playing = true;
    r.run(BAR + BAR / 2);
    r.press(START);
    assert_eq!(r.state(), LooperState::Armed);
    r.run_with(BAR, |_| 0.5);
    assert_eq!(r.state(), LooperState::Dubbing);
    r.run_with(BAR, |_| 0.5);
    r.t.playing = false;
    r.run(BLOCK);
    assert_eq!(r.state(), LooperState::Loaded, "the song's stop ends the pass");
    let frames = r.loop_frames();
    assert_eq!(frames.len(), 8 * 48_000);
    assert!((frames[BAR / 2][0] - 0.25).abs() < 1e-6, "before the dub: {}", frames[BAR / 2][0]);
    assert!((frames[2 * BAR + BAR / 2][0] - 0.75).abs() < 1e-6, "in the dub: {}", frames[2 * BAR + BAR / 2][0]);
    // A transport reset (a stop, a restart) silences; it never empties.
    r.inst.all_notes_off();
    assert_eq!(r.loop_frames().len(), 8 * 48_000);
    assert_eq!(r.state(), LooperState::Loaded);
}

#[test]
fn replace_overwrites_and_tape_fades_what_was_there() {
    for (mode, want) in [(0.5, 0.5), (1.0, 0.25 * 0.7 + 0.5)] {
        let mut r = Rig::recorded(8 * 48_000, |_| 0.25);
        r.inst.set_param(MODE, mode);
        r.t.playing = true;
        r.press(START);
        r.run_with(BAR - BLOCK, |_| 0.5);
        r.run_with(BAR, |_| 0.5);
        r.press(STOP);
        r.run(BAR);
        let got = r.loop_frames()[BAR + BAR / 2][0];
        assert!((got - want).abs() < 1e-5, "mode {mode}: {got} for {want}");
    }
}

/// With the song stopped, Start on a loop asks for the song and dubs once it plays.
#[test]
fn start_on_a_loop_with_the_song_stopped_starts_the_song() {
    let mut r = Rig::recorded(8 * 48_000, |_| 0.25);
    r.requests();
    r.press(START);
    assert_eq!(r.requests(), vec![Request::Play { from_start: false }]);
    assert_eq!(r.state(), LooperState::Dubbing);
    r.run_with(BAR, |_| 0.5);
    assert!((r.loop_frames()[BAR / 2][0] - 0.25).abs() < 1e-6, "nothing written until the song plays");
    r.t.playing = true;
    r.run_with(BAR, |_| 0.5);
    assert!((r.loop_frames()[BAR / 2][0] - 0.75).abs() < 1e-6);
}

/// A set Length closes the first pass by itself and goes on dubbing.
#[test]
fn a_set_length_closes_the_pass_itself() {
    let mut r = Rig::new();
    r.inst.set_param(LENGTH, 2.0 / 5.0); // 2 bars
    r.press(START);
    r.run(2 * BAR - 2 * BLOCK);
    assert_eq!(r.state(), LooperState::Recording);
    r.run(2 * BLOCK);
    assert_eq!(r.state(), LooperState::Dubbing);
    let v = r.view();
    assert_eq!((v.bars, v.tempo), (2, 120.0));
    assert!((v.seconds - 4.0).abs() < 0.001);
    assert_eq!(r.requests(), vec![Request::Play { from_start: true }], "the tempo is the project's");
    // Stop before the length is up: nothing more is written, the loop is as long.
    let mut r = Rig::new();
    r.inst.set_param(LENGTH, 2.0 / 5.0);
    r.press(START);
    r.run_with(BAR, |_| 0.5);
    r.press(STOP);
    r.run_with(BAR, |_| 0.5);
    assert_eq!(r.state(), LooperState::Loaded);
    let frames = r.loop_frames();
    assert_eq!(frames.len(), 2 * BAR);
    assert!(frames[BAR / 2][0] > 0.4 && frames[BAR + BAR / 2][0] == 0.0);
}

/// The loop keeps in time with a new tempo by changing speed, as tape would.
#[test]
fn a_new_tempo_changes_the_loops_speed() {
    let mut r = Rig::recorded(8 * 48_000, |_| 0.1);
    r.inst.set_param(INERTIA, 0.0);
    r.t.playing = true;
    r.t.tempo = 240.0;
    r.run(48_000);
    assert!((r.view().rate - 2.0).abs() < 1e-3, "{}", r.view().rate);
}

/// Speed glides, and takes the loop off the song's place.
#[test]
fn speed_pulls_the_loop_gradually() {
    let mut r = Rig::recorded(8 * 48_000, |_| 0.1);
    r.inst.set_param(INERTIA, 0.5);
    r.t.playing = true;
    r.run(BAR);
    r.inst.set_param(SPEED, 1.0);
    let mut last = r.view().rate;
    let mut moved = false;
    for _ in 0..200 {
        r.run(BLOCK);
        let now = r.view().rate;
        assert!(now >= last && now - last < 0.1, "from {last} to {now}");
        moved |= now > last;
        last = now;
    }
    assert!(moved && last > 1.2 && last < 2.0, "on its way: {last}");
    r.run(4 * 48_000);
    assert!((r.view().rate - 2.0).abs() < 0.01, "{}", r.view().rate);
}

/// The reels turn once a bar at full speed and stand still with the song.
#[test]
fn the_reels_turn_with_the_loop() {
    let mut r = Rig::recorded(8 * 48_000, |_| 0.1);
    let still = r.view().turns;
    r.run(BAR);
    assert_eq!(r.view().turns, still, "the song is stopped");
    r.t.playing = true;
    r.run(BAR / 2);
    let half = (r.view().turns - still).rem_euclid(1.0);
    assert!((half - 0.5).abs() < 0.01, "{half}");
}

/// Bars ÷2 and ×2 change what a tempo-setting loop is taken for, and the tempo with it.
#[test]
fn the_bar_count_can_be_halved_and_doubled() {
    let mut r = Rig::recorded(8 * 48_000, |_| 0.1);
    r.requests();
    r.press(BARS_HALVE);
    assert_eq!(r.view().bars, 2);
    assert_eq!(r.requests(), vec![Request::Tempo(60.0)]);
    r.press(BARS_DOUBLE);
    r.press(BARS_DOUBLE);
    assert_eq!(r.view().bars, 8);
    assert_eq!(r.requests(), vec![Request::Tempo(120.0), Request::Tempo(240.0)]);
    // A loop that didn't set the tempo is left alone.
    let mut r = Rig::new();
    r.inst.set_param(SET_TEMPO, 0.0);
    r.press(START);
    r.run(4 * BAR);
    r.press(STOP);
    r.requests();
    let before = r.view();
    r.press(BARS_HALVE);
    assert_eq!(r.view().bars, before.bars);
    assert_eq!(r.requests(), vec![]);
}

#[test]
fn monitor_passes_the_input_through() {
    let mut r = Rig::new();
    let out = r.run_with(BLOCK, |_| 0.3);
    assert!((out[100] - 0.3).abs() < 1e-6, "on by default: {}", out[100]);
    r.inst.set_param(MONITOR, 0.0);
    let out = r.run_with(BLOCK, |_| 0.3);
    assert_eq!(out[100], 0.0);
}

/// What is saved is the loop's facts and its file's name; the audio comes back from the app.
#[test]
fn its_state_keeps_the_loops_facts_and_file() {
    let mut r = Rig::recorded(8 * 48_000, |i| (i as f32 * 0.001).sin() * 0.5);
    r.requests();
    assert!(r.inst.take_dirty(), "a new loop is something to store");
    assert!(!r.inst.take_dirty());
    let version = r.view().version;
    r.inst.set_loop_file("Loop 1.wav");
    let saved = r.inst.save();
    let frames = r.loop_frames();

    let mut again = Rig::new();
    again.inst.load(&saved).unwrap();
    assert_eq!(again.inst.loop_file(), "Loop 1.wav");
    assert_eq!(again.state(), LooperState::Empty, "no audio yet");
    again.inst.loop_load(&frames, 48_000);
    let v = again.view();
    assert_eq!((v.state, v.bars, v.tempo), (LooperState::Loaded, 4, 120.0));
    assert_eq!(again.loop_frames(), frames);

    // The same state applied again (an undo of something else) keeps the loop in memory.
    r.inst.load(&saved).unwrap();
    assert_eq!(r.loop_frames(), frames);
    assert_eq!(r.state(), LooperState::Loaded);
    assert!(r.view().version >= version);
}

/// A loop from a file at another rate plays at its own pitch.
#[test]
fn a_loop_at_another_rate_is_resampled() {
    let mut r = Rig::new();
    let frames: Vec<[f32; 2]> = (0..44_100).map(|i| [i as f32 / 44_100.0; 2]).collect();
    r.inst.loop_load(&frames, 44_100);
    let got = r.loop_frames();
    assert_eq!(got.len(), 48_000);
    assert!((got[24_000][0] - 0.5).abs() < 1e-3);
}

#[test]
fn its_values_read_as_what_they_are() {
    let r = Rig::new();
    let text = |id, v| r.inst.param_text(id, v);
    assert_eq!(text(MODE, 0.0), "Overdub");
    assert_eq!(text(MODE, 0.5), "Replace");
    assert_eq!(text(MODE, 1.0), "Tape");
    assert_eq!(text(LENGTH, 0.0), "Free");
    assert_eq!(text(LENGTH, 3.0 / 5.0), "4 bars");
    assert_eq!(text(SPEED, 0.5), "1.00×");
    assert_eq!(text(SPEED, 1.0), "2.00×");
    assert_eq!(text(SET_TEMPO, 1.0), "On");
}

/// A state from before the loop (an undo), or one naming another file, never takes a
/// loop out of memory: only Clear does.
#[test]
fn an_older_state_keeps_the_loop_in_memory() {
    let mut r = Rig::recorded(8 * 48_000, |i| (i as f32 * 0.001).sin() * 0.5);
    let empty = Rig::new().inst.save();
    r.inst.set_loop_file("Loop 2.wav");
    let frames = r.loop_frames();
    for name in ["", "Loop 1.wav"] {
        let mut other = Rig::new();
        other.inst.set_loop_file(name);
        let old = if name.is_empty() { empty.clone() } else { other.inst.save() };
        r.inst.load(&old).unwrap();
        assert_eq!(r.state(), LooperState::Loaded, "{name:?}");
        assert_eq!(r.loop_frames(), frames, "{name:?}");
        assert_eq!(r.inst.loop_file(), "Loop 2.wav", "the file is still the one that holds this loop");
        assert_eq!((r.view().bars, r.view().tempo), (4, 120.0));
    }
}

/// The app writes a loop to a file when it isn't in one: a new loop, or one changed since.
#[test]
fn the_view_says_whether_the_loop_is_in_its_file() {
    let mut r = Rig::recorded(2 * BAR, |_| 0.25);
    assert!(!r.view().filed, "a new loop");
    assert_eq!(r.view().sample_rate, 48_000);
    r.inst.set_loop_file("Loop 1.wav");
    assert!(r.view().filed);
    r.t.playing = true;
    r.run(BAR + BAR / 2);
    r.press(START);
    r.run_with(BAR, |_| 0.5);
    r.press(START);
    r.run(BAR);
    assert_eq!(r.state(), LooperState::Loaded);
    assert!(!r.view().filed, "dubbed onto since");
    // A loop read from its file is in it.
    let (saved, frames) = (r.inst.save(), r.loop_frames());
    let mut again = Rig::new();
    again.inst.load(&saved).unwrap();
    again.inst.loop_load(&frames, 48_000);
    assert!(again.view().filed);
    again.press(CLEAR);
    assert!(!again.view().filed);
    assert_eq!(again.inst.loop_file(), "");
}

/// A trigger is shown as a choice of two: both have to read as something.
#[test]
fn a_triggers_two_values_have_names() {
    let r = Rig::new();
    for (id, press) in [(START, "Record"), (STOP, "Stop"), (CLEAR, "Clear"), (BARS_HALVE, "Halve"), (BARS_DOUBLE, "Double")] {
        assert_eq!(r.inst.param_text(id, 0.0), "Ready");
        assert_eq!(r.inst.param_text(id, 1.0), press);
    }
}

/// The settings come first; the triggers (for MIDI learn and the controller) are a page
/// of their own at the end.
#[test]
fn the_triggers_have_their_own_page_after_the_settings() {
    let triggers = [START, STOP, CLEAR, BARS_HALVE, BARS_DOUBLE];
    let pages = CLASS.pages;
    assert_eq!(pages.iter().map(|p| p.name).collect::<Vec<_>>(), ["LOOPER", "TAPE", "TRIGGERS"]);
    assert!(pages[..2].iter().all(|p| p.knobs.iter().all(|k| !triggers.contains(&k.0))));
    assert_eq!(pages[2].knobs.iter().map(|k| k.0).collect::<Vec<_>>(), triggers);
    // Every parameter is on a page.
    assert!(CLASS.params.iter().all(|p| pages.iter().any(|pg| pg.knobs.iter().any(|k| k.0 == p.id))));
}

/// Input that wasn't taken (a block the audio thread skipped) is dropped when the next
/// arrives: it never queues up as delay.
#[test]
fn input_left_over_is_dropped_not_delayed() {
    let mut r = Rig::new();
    r.inst.input(&[0.9; BLOCK], &[0.9; BLOCK]);
    r.inst.input(&[0.3; BLOCK], &[0.3; BLOCK]);
    let (l, _) = r.inst.process_input(BLOCK, &r.t.clone(), None);
    assert!(l.iter().all(|&v| v == 0.3), "{:?}", &l[..4]);
    r.inst.input(&[0.1; BLOCK], &[0.1; BLOCK]);
    let (l, _) = r.inst.process_input(BLOCK, &r.t.clone(), None);
    assert!(l.iter().all(|&v| v == 0.1), "{:?}", &l[..4]);
}

/// A pass that closes in the middle of a block plays on from that very frame.
#[test]
fn a_loop_closed_mid_block_plays_at_once() {
    let mut r = Rig::new();
    r.inst.set_param(MONITOR, 0.0);
    r.t.playing = true;
    // (A hundred frames into the song, so its bar lines fall inside blocks.)
    r.t.quarters = 100.0 * 2.0 / 48_000.0;
    r.press(START);
    r.run_with(BAR, |_| 0.5);
    assert_eq!(r.state(), LooperState::Recording);
    r.press(STOP);
    let out = r.run_with(BAR, |_| 0.5);
    assert_eq!(r.state(), LooperState::Loaded);
    // The song was 612 frames into bar 1 when `out` began: bar 2 is at BAR - 612 in it.
    let k = BAR - 612;
    // (The loop's first 5 ms fade in: 240 frames.)
    assert!((out[k + 60] - 0.5 * 60.0 / 240.0).abs() < 0.02, "fading in from its first frame: {}", out[k + 60]);
    assert!(out[k + 242..k + 256].iter().all(|v| (v - 0.5).abs() < 1e-3), "{:?}", &out[k + 242..k + 256]);
}

/// Stop takes a waiting Start back (the panel's one button sends Stop while it waits).
#[test]
fn stop_takes_a_waiting_start_back() {
    let mut r = Rig::new();
    r.t.playing = true;
    r.press(START);
    assert_eq!(r.state(), LooperState::Armed);
    r.press(STOP);
    assert_eq!(r.state(), LooperState::Empty);
    r.run(BAR);
    assert_eq!(r.state(), LooperState::Empty, "nothing started at the bar line");
}

/// With a set length, a second Start before it is up changes nothing: the pass closes
/// at its length and goes on to dub.
#[test]
fn start_during_a_set_length_waits_for_the_length() {
    let mut r = Rig::new();
    r.inst.set_param(LENGTH, 2.0 / 5.0);
    r.press(START);
    r.run_with(BAR / 2, |_| 0.25);
    r.press(START);
    assert_eq!(r.state(), LooperState::Recording);
    r.run_with(2 * BAR, |_| 0.25);
    assert_eq!(r.state(), LooperState::Dubbing);
    assert_eq!(r.loop_frames().len(), 2 * BAR);
}

/// What was played against the song is heard that much late: a pass made with the song
/// playing is placed earlier by the latency, so it plays back where it was played.
#[test]
fn a_pass_with_the_song_allows_for_the_latency() {
    let mut r = Rig::new();
    r.inst.latency(480);
    r.t.playing = true;
    r.press(START);
    r.run_with(BAR, |_| 0.5);
    r.press(STOP);
    r.run(BAR);
    assert_eq!(r.state(), LooperState::Loaded);
    // The song is 512 frames into bar 2: the loop is that and the latency into itself.
    let place = f64::from(r.view().place) * BAR as f64;
    assert!((place - 992.0).abs() < 24.0, "{place}");
}

/// A dub changes what the Looper saves, so the project knows it has changed.
#[test]
fn a_dub_changes_the_saved_state() {
    let mut r = Rig::recorded(2 * BAR, |_| 0.25);
    r.inst.take_dirty();
    let before = r.inst.save();
    r.t.playing = true;
    r.run(BAR + BAR / 2);
    r.press(START);
    r.run_with(BAR, |_| 0.5);
    r.press(START);
    r.run(BAR);
    assert_eq!(r.state(), LooperState::Loaded);
    assert!(r.inst.take_dirty());
    assert_ne!(r.inst.save(), before);
    // An older state without the count still loads.
    let mut old = Rig::new();
    old.inst.load(&before).unwrap();
    assert_eq!(old.view().bars, 2);
}

/// What is being dubbed isn't heard back through the loop on the same pass (it would
/// double the monitored input).
#[test]
fn a_dub_is_not_heard_through_the_loop_as_it_is_made() {
    let mut r = Rig::recorded(2 * BAR, |_| 0.0);
    r.t.playing = true;
    r.run(BAR + BAR / 2);
    r.press(START);
    let out = r.run_with(BAR, |_| 0.5);
    assert_eq!(r.state(), LooperState::Dubbing);
    assert!(out.iter().all(|v| v.abs() < 1e-6), "{:?}", out.iter().find(|v| v.abs() >= 1e-6));
}
