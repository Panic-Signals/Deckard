//! The Looper (docs/superpowers/specs/2026-12-01-looper-design.md): an instrument that
//! records what its sound hears into a loop and plays it back as tape would.
//!
//! Start and Stop are for recording only. The loop is tied to the song: it sounds while
//! the song plays, and its place is the song's (counted from where the loop was made,
//! wrapped to its length). Its speed is the song's tempo over the tempo it was made at,
//! times the Speed knob, which glides ([`Motor`]) and may waver.
//!
//! State (version 1, little-endian): `u8` version, `u16` length + the loop file's name
//! (UTF-8), `u32` bars, `f64` tempo, `f64` origin in quarter notes, `u8` whether the
//! loop set the tempo, then (since added: absent in older states) `u32` how often the
//! loop's audio has changed. The audio itself is the app's to keep ([`Engine::loop_copy`],
//! [`Engine::loop_load`]).

use crate::Transport;
use crate::looper_tape::{FADE_SECONDS, Mode, Motor, Tape, guess};
use crate::native::{Class, Engine, InputSource, LooperState, LooperView, Page, Param, Request};
use std::sync::atomic::{AtomicBool, Ordering};

pub const START: u32 = 1;
pub const STOP: u32 = 2;
pub const CLEAR: u32 = 3;
pub const MODE: u32 = 4;
pub const LENGTH: u32 = 5;
pub const FADE: u32 = 6;
pub const SET_TEMPO: u32 = 7;
pub const MONITOR: u32 = 8;
pub const SPEED: u32 = 9;
pub const INERTIA: u32 = 10;
pub const WARBLE: u32 = 11;
pub const LEVEL: u32 = 12;
pub const OFFSET: u32 = 13;
pub const BARS_HALVE: u32 = 14;
pub const BARS_DOUBLE: u32 = 15;

/// The notes that press Start, Stop and Clear (C3, D3, E3).
pub const NOTES: [(u8, &str); 3] = [(60, "Start"), (62, "Stop"), (64, "Clear")];

pub static CLASS: Class = Class {
    cid: *b"DECKARD:Looper01",
    name: "Looper",
    instrument: true,
    params: PARAMS,
    pages: PAGES,
    make: |sr| Box::new(Looper::new(sr)),
    scope: false,
};

/// Whether `id` (a saved `plugin_id`) is the Looper.
pub fn is_looper(id: &str) -> bool {
    id == CLASS.plugin_id()
}

static PARAMS: &[Param] = &[
    Param { id: START, name: "Start", short: "START", default: 0.0, steps: 1 },
    Param { id: STOP, name: "Stop", short: "STOP", default: 0.0, steps: 1 },
    Param { id: CLEAR, name: "Clear", short: "CLEAR", default: 0.0, steps: 1 },
    Param { id: MODE, name: "Mode", short: "MODE", default: 0.0, steps: 2 },
    Param { id: LENGTH, name: "Length", short: "LENGTH", default: 0.0, steps: 5 },
    Param { id: FADE, name: "Fade", short: "FADE", default: 0.7, steps: 0 },
    Param { id: SET_TEMPO, name: "Set Tempo", short: "SET BPM", default: 1.0, steps: 1 },
    Param { id: MONITOR, name: "Monitor", short: "MONITOR", default: 1.0, steps: 1 },
    Param { id: SPEED, name: "Speed", short: "SPEED", default: 0.5, steps: 0 },
    Param { id: INERTIA, name: "Inertia", short: "INERTIA", default: 0.45, steps: 0 },
    Param { id: WARBLE, name: "Warble", short: "WARBLE", default: 0.0, steps: 0 },
    Param { id: LEVEL, name: "Level", short: "LEVEL", default: 0.8, steps: 0 },
    Param { id: OFFSET, name: "Offset", short: "OFFSET", default: 0.5, steps: 0 },
    Param { id: BARS_HALVE, name: "Bars ÷2", short: "BARS ÷2", default: 0.0, steps: 1 },
    Param { id: BARS_DOUBLE, name: "Bars ×2", short: "BARS ×2", default: 0.0, steps: 1 },
];

static PAGES: &[Page] = &[
    Page {
        name: "LOOPER",
        knobs: &[
            (MODE, "LOOP"),
            (LENGTH, ""),
            (FADE, ""),
            (SET_TEMPO, "SONG"),
            (MONITOR, ""),
            (SPEED, "TAPE"),
            (INERTIA, ""),
            (WARBLE, ""),
        ],
    },
    Page { name: "TAPE", knobs: &[(LEVEL, "OUTPUT"), (OFFSET, "TIMING")] },
    // The triggers, for MIDI learn and the controller (the app's panel has buttons).
    Page { name: "TRIGGERS", knobs: &[(START, "RECORD"), (STOP, ""), (CLEAR, ""), (BARS_HALVE, "BARS"), (BARS_DOUBLE, "")] },
];

/// The bar counts Length offers after Free.
const LENGTHS: [u32; 5] = [1, 2, 4, 8, 16];
/// The longest loop, in seconds.
const SECONDS: f64 = 120.0;
/// Input kept between its arriving and the block that takes it, in frames.
const RING: usize = 1 << 15;
/// The most a loop may be taken for.
const MOST_BARS: u32 = 64;

/// What Speed's knob gives: 0.5× to 2×, 1× in the middle (and a little either side).
fn speed_of(v: f64) -> f64 {
    if (v - 0.5).abs() < 0.01 { 1.0 } else { 2f64.powf(2.0 * v - 1.0) }
}

/// Offset's knob in milliseconds: ±50.
fn offset_ms(v: f64) -> f64 {
    (v - 0.5) * 100.0
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Empty,
    /// The first pass.
    Recording,
    Loaded,
    /// A pass onto the loop (waiting for the song, while it is stopped).
    Dubbing,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Press {
    Start,
    Stop,
    Clear,
    Halve,
    Double,
}

const TRIGGERS: [(u32, Press); 5] =
    [(START, Press::Start), (STOP, Press::Stop), (CLEAR, Press::Clear), (BARS_HALVE, Press::Halve), (BARS_DOUBLE, Press::Double)];

pub struct Looper {
    sr: f64,
    tape: Tape,
    motor: Motor,
    state: State,
    /// Start or Stop pressed with the song playing: it waits for the bar line.
    armed: Option<Press>,
    /// The first pass still takes the input (Stop before a set length is up ends that),
    /// and goes on to dub when it closes.
    writing: bool,
    then_dub: bool,
    /// The first pass began with the song playing, at this place in it (quarter notes).
    with_song: Option<f64>,
    /// A set length's first pass closes at this many frames (0: when told).
    target: usize,

    mode: Mode,
    length: u32,
    keep: f32,
    set_tempo: bool,
    monitor: bool,
    speed: f64,
    inertia: f64,
    warble: f64,
    level: f32,
    offset: f64,
    latency: usize,

    /// Each trigger's level as last set, and the presses waiting for the next block.
    high: [bool; TRIGGERS.len()],
    presses: [Option<Press>; 8],
    /// The input waiting to be taken.
    ring: Vec<[f32; 2]>,
    ring_at: usize,
    ring_len: usize,

    /// The loop's facts: the tempo it was made at, the bars it is taken for (0: not
    /// whole bars), where in the song its start falls (quarter notes), whether it set
    /// the tempo, and the file the app keeps it in.
    tempo: f64,
    bars: u32,
    origin: f64,
    made_tempo: bool,
    file: String,

    was_playing: bool,
    last_bar: Option<i64>,
    /// Off the song's place (Speed moved): back on it at the loop's next start.
    free: bool,
    /// The dub's own fade in and out.
    edge: f32,
    rate: f64,
    turns: f64,
    requests: [Option<Request>; 4],
    version: u64,
    /// How often the loop's audio has changed (saved, so a dub is a change to store).
    edits: u32,
    /// The version the loop's file holds.
    filed: Option<u64>,
    news: AtomicBool,
}

impl Looper {
    fn new(sr: f64) -> Looper {
        Looper {
            sr,
            tape: Tape::new(sr, SECONDS),
            motor: Motor::new(sr),
            state: State::Empty,
            armed: None,
            writing: false,
            then_dub: true,
            with_song: None,
            target: 0,
            mode: Mode::Overdub,
            length: 0,
            keep: 0.7,
            set_tempo: true,
            monitor: true,
            speed: 1.0,
            inertia: 0.45,
            warble: 0.0,
            level: 1.0,
            offset: 0.0,
            latency: 0,
            high: [false; TRIGGERS.len()],
            presses: [None; 8],
            ring: vec![[0.0; 2]; RING],
            ring_at: 0,
            ring_len: 0,
            tempo: 0.0,
            bars: 0,
            origin: 0.0,
            made_tempo: false,
            file: String::new(),
            was_playing: false,
            last_bar: None,
            free: false,
            edge: 0.0,
            rate: 0.0,
            turns: 0.0,
            requests: [None; 4],
            version: 0,
            edits: 0,
            filed: None,
            news: AtomicBool::new(false),
        }
    }

    fn queue(&mut self, p: Press) {
        if let Some(slot) = self.presses.iter_mut().find(|s| s.is_none()) {
            *slot = Some(p);
        }
    }

    fn ask(&mut self, r: Request) {
        if let Some(slot) = self.requests.iter_mut().find(|s| s.is_none()) {
            *slot = Some(r);
        }
    }

    /// The loop's audio or its facts changed: something for the app to store.
    fn changed_now(&mut self) {
        self.version += 1;
        self.edits = self.edits.wrapping_add(1);
        self.news.store(true, Ordering::Relaxed);
    }

    /// How far behind the song what comes in is, in frames: the device's latency and
    /// Offset, and never so little that a dub is read back as it is written.
    fn behind(&self) -> f64 {
        (self.latency as f64 + self.offset * self.sr / 1000.0).max(4.0)
    }

    /// The loop's length in quarter notes of the tempo it was made at.
    fn quarters(&self) -> f64 {
        self.tape.len() as f64 / self.sr * self.tempo / 60.0
    }

    /// Where in the loop the song at `q` quarter notes is, in frames.
    fn place_at(&self, q: f64) -> f64 {
        let lq = self.quarters();
        if lq <= 0.0 {
            return 0.0;
        }
        (q - self.origin).rem_euclid(lq) / lq * self.tape.len() as f64
    }

    fn press(&mut self, p: Press, t: &Transport, bar: f64) {
        match p {
            Press::Clear => {
                self.tape.clear();
                // (Emptied in place: nothing is freed on the audio thread.)
                self.file.clear();
                (self.state, self.armed, self.filed) = (State::Empty, None, None);
                (self.bars, self.tempo, self.origin, self.made_tempo) = (0, 0.0, 0.0, false);
                self.changed_now();
            }
            Press::Halve | Press::Double => self.rebar(p == Press::Double, bar),
            // With the song playing a pass starts and ends on a bar line: the press
            // waits for it, and the same press again takes it back.
            Press::Start if t.playing => self.armed = (self.armed != Some(p)).then_some(p),
            Press::Start => self.start(t.quarters, t, bar),
            Press::Stop if t.playing => match self.state {
                State::Recording if self.target > 0 => (self.writing, self.then_dub) = (false, false),
                State::Recording | State::Dubbing => self.armed = (self.armed != Some(p)).then_some(p),
                // (A Start that waits is taken back.)
                State::Empty | State::Loaded => self.armed = None,
            },
            Press::Stop => self.stop(t, bar),
        }
    }

    /// Start, now (the song stopped, or at its bar line `q`).
    fn start(&mut self, q: f64, t: &Transport, bar: f64) {
        match self.state {
            State::Empty => {
                self.tape.clear();
                self.state = State::Recording;
                (self.writing, self.then_dub) = (true, true);
                self.with_song = t.playing.then_some(q);
                self.target = match self.length {
                    0 => 0,
                    bars => ((f64::from(bars) * bar * 60.0 / t.tempo.max(1.0) * self.sr).round() as usize).min(self.tape.capacity()),
                };
            }
            // (A set length closes itself, and then dubs.)
            State::Recording if self.target > 0 => (self.writing, self.then_dub) = (true, true),
            State::Recording => self.close(t, bar, true),
            State::Loaded => {
                self.state = State::Dubbing;
                if !t.playing {
                    self.ask(Request::Play { from_start: false });
                }
            }
            State::Dubbing => self.end_dub(),
        }
    }

    fn stop(&mut self, t: &Transport, bar: f64) {
        match self.state {
            State::Recording if self.target > 0 => (self.writing, self.then_dub) = (false, false),
            State::Recording => self.close(t, bar, false),
            State::Dubbing => self.end_dub(),
            State::Empty | State::Loaded => {}
        }
    }

    fn end_dub(&mut self) {
        self.state = State::Loaded;
        self.changed_now();
    }

    /// Close the first pass as the loop.
    fn close(&mut self, t: &Transport, bar: f64, dub: bool) {
        let len = if self.target > 0 { self.target } else { self.tape.recorded() };
        if len == 0 {
            self.tape.clear();
            self.state = State::Empty;
            return;
        }
        self.tape.close(len);
        let seconds = len as f64 / self.sr;
        // The bars a loop at `tempo` is, when it is whole bars.
        let whole = |tempo: f64| {
            let bars = seconds * tempo / 60.0 / bar;
            ((bars - bars.round()).abs() < 0.01 && bars.round() >= 1.0).then_some(bars.round() as u32).unwrap_or(0)
        };
        (self.origin, self.made_tempo) = (self.with_song.unwrap_or(0.0), false);
        if self.with_song.is_some() {
            (self.tempo, self.bars) = (t.tempo, whole(t.tempo));
            // What was played to the song was heard, and arrives, late: the pass belongs
            // that much earlier in the song.
            self.origin -= self.behind() / self.sr * t.tempo / 60.0;
        } else {
            if self.target > 0 {
                (self.tempo, self.bars) = (t.tempo, self.length);
            } else if self.set_tempo {
                (self.bars, self.tempo) = guess(seconds, bar);
                self.made_tempo = true;
                self.ask(Request::Tempo(self.tempo));
            } else {
                (self.tempo, self.bars) = (t.tempo, whole(t.tempo));
            }
            // What was just played loops at once: the song starts with it.
            self.ask(Request::Play { from_start: true });
        }
        (self.target, self.with_song) = (0, None);
        self.state = if dub { State::Dubbing } else { State::Loaded };
        self.changed_now();
    }

    /// Take a tempo-setting loop for half or twice the bars, the tempo with it.
    fn rebar(&mut self, double: bool, bar: f64) {
        if !self.made_tempo || self.tape.len() == 0 {
            return;
        }
        let bars = if double { self.bars * 2 } else { self.bars / 2 };
        if !(1..=MOST_BARS).contains(&bars) {
            return;
        }
        self.bars = bars;
        self.tempo = f64::from(bars) * bar * 60.0 / (self.tape.len() as f64 / self.sr);
        self.ask(Request::Tempo(self.tempo));
        self.changed_now();
    }

    /// The song has stopped: a pass ends as Stop would end it; the loop stays.
    fn song_stopped(&mut self, t: &Transport, bar: f64) {
        match self.state {
            State::Recording if self.with_song.is_some() => {
                self.target = 0;
                self.close(t, bar, false);
            }
            State::Dubbing => self.end_dub(),
            _ => {}
        }
        (self.armed, self.last_bar, self.edge) = (None, None, 0.0);
    }
}

impl Engine for Looper {
    fn set_param(&mut self, id: u32, value: f64) {
        if let Some(i) = TRIGGERS.iter().position(|t| t.0 == id) {
            let now = value > 0.5;
            if now && !std::mem::replace(&mut self.high[i], now) {
                self.queue(TRIGGERS[i].1);
            }
            self.high[i] = now;
            return;
        }
        match id {
            MODE => self.mode = [Mode::Overdub, Mode::Replace, Mode::Tape][(value * 2.0).round().clamp(0.0, 2.0) as usize],
            LENGTH => {
                let i = (value * LENGTHS.len() as f64).round() as usize;
                self.length = if i == 0 { 0 } else { LENGTHS[(i - 1).min(LENGTHS.len() - 1)] };
            }
            FADE => self.keep = value as f32,
            SET_TEMPO => self.set_tempo = value > 0.5,
            MONITOR => self.monitor = value > 0.5,
            SPEED => self.speed = speed_of(value),
            INERTIA => self.inertia = value,
            WARBLE => self.warble = value,
            LEVEL => self.level = (value / 0.8) as f32,
            OFFSET => self.offset = offset_ms(value),
            _ => {}
        }
    }

    fn momentary(&self, id: u32) -> bool {
        TRIGGERS.iter().any(|t| t.0 == id)
    }

    fn text(&self, id: u32, value: f64) -> String {
        let on = |v: f64| (if v > 0.5 { "On" } else { "Off" }).to_string();
        match id {
            MODE => ["Overdub", "Replace", "Tape"][(value * 2.0).round().clamp(0.0, 2.0) as usize].into(),
            LENGTH => match (value * LENGTHS.len() as f64).round() as usize {
                0 => "Free".into(),
                1 => "1 bar".into(),
                i => format!("{} bars", LENGTHS[(i - 1).min(LENGTHS.len() - 1)]),
            },
            SET_TEMPO | MONITOR => on(value),
            SPEED => format!("{:.2}×", speed_of(value)),
            OFFSET => format!("{:+.0} ms", offset_ms(value)),
            // A trigger reads as what a press of it does.
            START | STOP | CLEAR | BARS_HALVE | BARS_DOUBLE if value <= 0.5 => "Ready".into(),
            START => "Record".into(),
            STOP => "Stop".into(),
            CLEAR => "Clear".into(),
            BARS_HALVE => "Halve".into(),
            BARS_DOUBLE => "Double".into(),
            _ => format!("{:.0} %", value * 100.0),
        }
    }

    fn note_on(&mut self, pitch: u8, _: u8) {
        let presses = [Press::Start, Press::Stop, Press::Clear];
        if let Some(i) = NOTES.iter().position(|n| n.0 == pitch) {
            self.queue(presses[i]);
        }
    }

    fn note_off(&mut self, _: u8) {}

    /// A stop or a restart of the song: nothing rings on. The loop is never emptied here.
    fn reset(&mut self) {
        self.edge = 0.0;
    }

    fn input(&mut self, left: &[f32], right: &[f32]) {
        // What an earlier block left untaken (the app had the instance) is stale by now:
        // kept, it would stand in the ring as delay from then on.
        (self.ring_at, self.ring_len) = (0, 0);
        for (&l, &r) in left.iter().zip(right) {
            let at = (self.ring_at + self.ring_len) % RING;
            self.ring[at] = [l, r];
            if self.ring_len < RING {
                self.ring_len += 1;
            } else {
                self.ring_at = (self.ring_at + 1) % RING;
            }
        }
    }

    fn input_source(&self) -> Option<InputSource> {
        Some(InputSource::Sound)
    }

    fn latency(&mut self, frames: usize) {
        self.latency = frames;
    }

    fn process(&mut self, left: &mut [f32], right: &mut [f32], t: &Transport) {
        // A bar in quarter notes, and a frame in quarter notes.
        let bar = (f64::from(t.numerator.max(1)) * 4.0 / f64::from(t.denominator.max(1))).max(0.25);
        let step = t.tempo / 60.0 / self.sr;
        if t.playing && !self.was_playing {
            self.tape.seek_now(self.place_at(t.quarters));
            self.motor.set(self.speed);
            (self.last_bar, self.free) = (None, false);
        } else if !t.playing && self.was_playing {
            self.song_stopped(t, bar);
        }
        self.was_playing = t.playing;
        for i in 0..self.presses.len() {
            if let Some(p) = self.presses[i].take() {
                self.press(p, t, bar);
            }
        }
        let mut playing = t.playing && self.tape.len() > 0 && self.tempo > 0.0;
        if playing {
            // On the song's place while Speed leaves it there (wavering wanders a little).
            if self.speed != 1.0 || (self.motor.rate() - 1.0).abs() > 1e-3 {
                self.free = true;
            } else if !self.free {
                let (len, want) = (self.tape.len() as f64, self.place_at(t.quarters));
                let off = (self.tape.place() - want).rem_euclid(len);
                if off.min(len - off) > (16.0 + 800.0 * self.warble) * self.sr / 48_000.0 {
                    self.tape.seek(want);
                }
            }
            self.tape.set_offset(self.behind() as usize);
        } else {
            (self.rate, self.edge) = (0.0, 0.0);
        }
        let fade = 1.0 / (FADE_SECONDS * self.sr) as f32;
        let level = self.level;
        for f in 0..left.len() {
            let x = if self.ring_len > 0 {
                let x = self.ring[self.ring_at];
                (self.ring_at, self.ring_len) = ((self.ring_at + 1) % RING, self.ring_len - 1);
                x
            } else {
                [0.0; 2]
            };
            if t.playing {
                let q = t.quarters + f as f64 * step;
                let b = (q / bar + 1e-9).floor() as i64;
                if self.last_bar.is_some_and(|last| last != b) {
                    match self.armed.take() {
                        Some(Press::Start) => self.start(q, t, bar),
                        Some(_) => self.stop(t, bar),
                        None => {}
                    }
                }
                self.last_bar = Some(b);
            }
            // A pass that just closed (at this bar line, or on the frame before): the loop
            // plays from this very frame, where the song is.
            if !playing && t.playing && self.state != State::Recording && self.tape.len() > 0 && self.tempo > 0.0 {
                playing = true;
                self.tape.set_offset(self.behind() as usize);
                self.tape.seek_now(self.place_at(t.quarters + f as f64 * step));
                self.motor.set(self.speed);
                self.free = self.speed != 1.0;
            }
            let mut y = [0.0f32; 2];
            if self.state == State::Recording {
                if !self.tape.record(if self.writing { x } else { [0.0; 2] }) || (self.target > 0 && self.tape.recorded() >= self.target) {
                    let dub = self.then_dub;
                    self.close(t, bar, dub);
                }
            } else if playing && self.tape.len() > 0 {
                let rate = self.motor.next(self.speed, self.inertia, self.warble) * t.tempo / self.tempo;
                self.edge = if self.state == State::Dubbing { (self.edge + fade).min(1.0) } else { (self.edge - fade).max(0.0) };
                if self.edge > 0.0 {
                    self.tape.dub(x, self.mode, self.keep, self.edge, rate);
                }
                let before = self.tape.place();
                y = self.tape.play(rate);
                // Back on the song's place once Speed is: from the loop's next start.
                if self.free && self.speed == 1.0 && (self.motor.rate() - 1.0).abs() <= 1e-3 && self.tape.place() < before {
                    self.free = false;
                }
                self.rate = rate;
                self.turns = (self.turns + rate / (bar * 60.0 / self.tempo * self.sr)).fract();
            }
            let dry = if self.monitor { 1.0 } else { 0.0 };
            (left[f], right[f]) = (y[0] * level + x[0] * dry, y[1] * level + x[1] * dry);
        }
    }

    fn take_request(&mut self) -> Option<Request> {
        let r = self.requests[0].take();
        self.requests.rotate_left(1);
        r
    }

    fn looper(&self) -> Option<LooperView> {
        let len = self.tape.len();
        let state = match self.state {
            State::Empty | State::Loaded if self.armed == Some(Press::Start) => LooperState::Armed,
            State::Empty => LooperState::Empty,
            State::Recording => LooperState::Recording,
            State::Loaded => LooperState::Loaded,
            State::Dubbing => LooperState::Dubbing,
        };
        Some(LooperView {
            state,
            place: if len > 0 { (self.tape.place() / len as f64) as f32 } else { 0.0 },
            rate: self.rate as f32,
            turns: self.turns as f32,
            bars: self.bars,
            tempo: self.tempo,
            seconds: if len > 0 { (len as f64 / self.sr) as f32 } else { (self.tape.recorded() as f64 / self.sr) as f32 },
            version: self.version,
            filed: !self.file.is_empty() && self.filed == Some(self.version),
            sample_rate: self.sr.round() as u32,
        })
    }

    fn loop_peaks(&self, columns: usize, out: &mut Vec<(f32, f32)>) {
        self.tape.peaks(columns, out);
    }

    fn loop_copy(&self, at: usize, out: &mut [[f32; 2]]) -> usize {
        self.tape.copy(at, out)
    }

    fn loop_load(&mut self, frames: &[[f32; 2]], rate: u32) {
        if rate as f64 == self.sr || rate == 0 {
            self.tape.load(frames);
        } else {
            // (At a project's opening, off the audio thread: it may allocate.)
            let n = (frames.len() as f64 * self.sr / f64::from(rate)).round() as usize;
            let at = |i: usize| frames[i.min(frames.len() - 1)];
            let resampled: Vec<[f32; 2]> = (0..if frames.is_empty() { 0 } else { n })
                .map(|i| {
                    let p = i as f64 * f64::from(rate) / self.sr;
                    let (a, b, t) = (at(p as usize), at(p as usize + 1), p.fract() as f32);
                    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
                })
                .collect();
            self.tape.load(&resampled);
        }
        if self.tape.len() == 0 {
            self.state = State::Empty;
            return;
        }
        if self.tempo <= 0.0 {
            (self.tempo, self.bars, self.origin, self.made_tempo) = (120.0, 0, 0.0, false);
        }
        (self.state, self.armed) = (State::Loaded, None);
        self.version += 1;
        self.filed = Some(self.version);
    }

    fn loop_file(&self) -> String {
        self.file.clone()
    }

    fn set_loop_file(&mut self, name: &str) {
        if self.file != name {
            self.file = name.to_string();
            self.news.store(true, Ordering::Relaxed);
        }
        self.filed = Some(self.version);
    }

    fn save(&self) -> Vec<u8> {
        let mut out = vec![1u8];
        let name = &self.file.as_bytes()[..self.file.len().min(usize::from(u16::MAX))];
        out.extend((name.len() as u16).to_le_bytes());
        out.extend(name);
        out.extend(self.bars.to_le_bytes());
        out.extend(self.tempo.to_le_bytes());
        out.extend(self.origin.to_le_bytes());
        out.push(u8::from(self.made_tempo));
        out.extend(self.edits.to_le_bytes());
        out
    }

    fn load(&mut self, data: &[u8]) {
        let parsed = (|| {
            let (&version, rest) = data.split_first()?;
            let n = usize::from(u16::from_le_bytes(rest.get(..2)?.try_into().ok()?));
            let name = std::str::from_utf8(rest.get(2..2 + n)?).ok()?.to_string();
            let rest = rest.get(2 + n..)?;
            let edits = rest.get(21..25).map_or(0, |b| u32::from_le_bytes(b.try_into().unwrap_or_default()));
            let rest = rest.get(..21)?;
            let f = |at: usize| f64::from_le_bytes(rest[at..at + 8].try_into().unwrap_or_default());
            (version == 1).then(|| (name, u32::from_le_bytes(rest[..4].try_into().unwrap_or_default()), f(4), f(12), rest[20] != 0, edits))
        })();
        let (name, bars, tempo, origin, made, edits) = parsed.unwrap_or_default();
        // A loop in memory (or being made) stays, whatever state is applied over it: an
        // undo must never cost a loop that is in no file yet. Only Clear empties it.
        if self.state != State::Empty {
            return;
        }
        self.tape.clear();
        (self.bars, self.tempo, self.origin, self.made_tempo) = (bars, tempo, origin, made);
        (self.file, self.filed, self.armed, self.edits) = (name, None, None, edits);
    }

    fn take_changed(&self) -> bool {
        self.news.swap(false, Ordering::Relaxed)
    }

    fn changed(&self) -> bool {
        self.news.load(Ordering::Relaxed)
    }
}
