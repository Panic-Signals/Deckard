//! DECKARD's own instruments and effects ("native" plug-ins).
//!
//! A native plug-in is stored in a project exactly like a VST3 plug-in: a `PluginHost`
//! module whose `plugin_id` is `"DECKARD:VST3:INSTR:<class id>"` (or `:FX:`) and whose
//! chunk is a `.vstpreset` holding [`Instance::state`] as component state. Maschine
//! sees it as a plug-in that isn't installed and keeps the module byte for byte when
//! it saves the project again (checked with `maschine-ref plant` + `roundtrip`); the
//! same class id can later be published as a real VST3.
//!
//! To add an engine: implement [`Engine`] (sound only; parameter values, state and
//! MIDI bookkeeping are handled here), describe its parameters and pages, and list it
//! in [`CLASSES`] under a class id of its own that never changes.
//!
//! State (version 1, little-endian): `"DKRD"`, `u32` version, `u32` n, then n ×
//! (`u32` parameter id, `f64` normalized value), then `u32` length + the engine's own
//! bytes ([`Engine::save`]). Parameters are found by id, so engines can add
//! parameters (missing ones load at their default) and drop them (ignored).

use crate::{ParamInfo, Transport};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// What an engine that listens wants to hear.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputSource {
    /// Whatever its sound's own audio input is set to (a pair or a channel).
    Sound,
    /// One interface input channel (0-based), heard on both sides.
    Channel(usize),
}

/// The vendor name in a native plug-in's id.
pub const VENDOR: &str = "DECKARD";

/// A parameter of a native plug-in. Values are normalized (0..1) everywhere; the
/// engine maps them to its units.
#[derive(Debug, Clone, Copy)]
pub struct Param {
    /// Stable id (saved in projects; never reuse one for another meaning).
    pub id: u32,
    pub name: &'static str,
    /// Label on a knob, upper case as Maschine shows them.
    pub short: &'static str,
    pub default: f64,
    /// 0 = continuous, else the number of steps (a choice of `steps + 1` values).
    pub steps: i32,
    /// It rests at the middle and goes both ways (a pan, a signed depth): a knob shows its
    /// value from the centre.
    pub centred: bool,
}

impl Param {
    /// A parameter with optional display flags at their defaults (`centred: false`).
    pub const fn new(id: u32, name: &'static str, short: &'static str, default: f64, steps: i32) -> Self {
        Self { id, name, short, default, steps, centred: false }
    }

    /// Mark the parameter as centred (rests at the middle and goes both ways, like a pan).
    pub const fn centred(mut self) -> Self {
        self.centred = true;
        self
    }
}

/// A page of eight knobs: its name, and (parameter id, the section heading starting
/// at that knob, empty for none).
#[derive(Debug, Clone, Copy)]
pub struct Page {
    pub name: &'static str,
    pub knobs: &'static [(u32, &'static str)],
}

/// The sound of a native plug-in.
pub trait Engine: Send {
    /// A parameter changed (normalized value). Called for every parameter before the
    /// first `process`, and whenever one changes.
    fn set_param(&mut self, id: u32, value: f64);

    /// How a value of a parameter reads (`value` normalized).
    fn text(&self, id: u32, value: f64) -> String {
        let _ = id;
        format!("{:.0} %", value * 100.0)
    }

    /// A knob's label now, when it depends on the state (Plaits' change with its
    /// engine); `None` keeps the parameter's own.
    fn label(&self, id: u32) -> Option<&'static str> {
        let _ = id;
        None
    }

    /// Start a note (pitch 0..127, velocity 1..127).
    fn note_on(&mut self, pitch: u8, velocity: u8);

    /// Release a note.
    fn note_off(&mut self, pitch: u8);

    /// A MIDI control change (0..127 each).
    fn control_change(&mut self, number: u8, value: u8) {
        let _ = (number, value);
    }

    /// Pitch bend, -1..1.
    fn pitch_bend(&mut self, bend: f32) {
        let _ = bend;
    }

    /// Channel pressure (aftertouch), 0..1.
    fn channel_pressure(&mut self, pressure: f32) {
        let _ = pressure;
    }

    /// Silence everything now (stop, a new state).
    fn reset(&mut self);

    /// Whether this plug-in takes a side-chain audio input.
    fn has_sidechain(&self) -> bool {
        false
    }

    /// Render a block: `left`/`right` hold the input (an effect's; silence for an
    /// instrument) and get the output.
    fn process(&mut self, left: &mut [f32], right: &mut [f32], transport: &Transport);

    /// How many stereo output buses the engine has (bus 0 is what `process` fills).
    fn outputs(&self) -> usize {
        1
    }

    /// The name of output bus `bus`; `None` leaves it to the host ("Out 2").
    fn output_name(&self, bus: usize) -> Option<String> {
        let _ = bus;
        None
    }

    /// Output bus `bus` (1 and up) after the last `process` of `frames` frames.
    fn output(&self, bus: usize, frames: usize) -> Option<(&[f32], &[f32])> {
        let _ = (bus, frames);
        None
    }

    /// Render a block with an optional side-chain input.
    fn process_sc(&mut self, left: &mut [f32], right: &mut [f32], sidechain: Option<(&[f32], &[f32])>, transport: &Transport) {
        let _ = sidechain;
        self.process(left, right, transport);
    }

    /// Anything to save besides parameter values (a wavetable, a sequence…).
    fn save(&self) -> Vec<u8> {
        Vec::new()
    }

    /// What [`Engine::save`] returned (empty for a new instance).
    fn load(&mut self, data: &[u8]) {
        let _ = data;
    }

    /// CV signal `signal` of the last `process`, as (output channel, values); `None` for a
    /// signal that isn't sent.
    fn cv(&self, signal: usize, frames: usize) -> Option<(usize, &[f32])> {
        let _ = (signal, frames);
        None
    }

    /// Audio coming back from outside, for an engine that listens to it.
    fn input(&mut self, left: &[f32], right: &[f32]) {
        let _ = (left, right);
    }

    /// The input the engine wants to hear.
    fn input_source(&self) -> Option<InputSource> {
        None
    }

    /// What a tuner screen shows.
    fn readout(&self) -> Option<Readout> {
        None
    }

    /// Whether what [`Engine::save`] returns changed by itself (a finished Tune) since
    /// last asked, so the state needs storing.
    fn take_changed(&self) -> bool {
        false
    }

    /// Whether it changed by itself (as [`Engine::take_changed`]) since last asked, without
    /// asking: cheap enough to look at often.
    fn changed(&self) -> bool {
        false
    }

    /// Whether parameter `id` is a trigger: it acts when its value rises past one half,
    /// is never stored, and reads 0.
    fn momentary(&self, id: u32) -> bool {
        let _ = id;
        false
    }

    /// The next thing the engine asks the app to do, if any.
    fn take_request(&mut self) -> Option<Request> {
        None
    }

    /// What a Looper shows.
    fn looper(&self) -> Option<LooperView> {
        None
    }

    /// A Looper's loop for drawing: its lowest and highest in each of `columns`.
    fn loop_peaks(&self, columns: usize, out: &mut Vec<(f32, f32)>) {
        let _ = (columns, out);
    }

    /// A Looper's loop from frame `at` into `out`; how many frames there were.
    fn loop_copy(&self, at: usize, out: &mut [[f32; 2]]) -> usize {
        let _ = (at, out);
        0
    }

    /// Give a Looper its loop back: `frames` at `rate`.
    fn loop_load(&mut self, frames: &[[f32; 2]], rate: u32) {
        let _ = (frames, rate);
    }

    /// The file a Looper's loop is kept in (empty: none yet), and naming it.
    fn loop_file(&self) -> String {
        String::new()
    }
    fn set_loop_file(&mut self, name: &str) {
        let _ = name;
    }

    /// The audio device's input and output latency together, in frames.
    fn latency(&mut self, frames: usize) {
        let _ = frames;
    }
}

/// What an engine asks the app to do ([`Engine::take_request`]).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Request {
    /// Set the project's tempo.
    Tempo(f64),
    /// Start the song: from its start, or from where it stands.
    Play { from_start: bool },
}

/// What a Looper is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LooperState {
    #[default]
    Empty,
    /// A press waiting for the bar line.
    Armed,
    /// The first pass.
    Recording,
    /// Holding a loop: it sounds with the song.
    Loaded,
    /// A pass onto the loop.
    Dubbing,
}

/// What a Looper shows ([`Engine::looper`]).
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct LooperView {
    pub state: LooperState,
    /// Where the loop is, 0..1 round it.
    pub place: f32,
    /// The speed it plays at now (0 while the song is stopped).
    pub rate: f32,
    /// The reels' angle in turns, 0..1.
    pub turns: f32,
    /// The bars the loop is taken for (0: not whole bars).
    pub bars: u32,
    /// The tempo the loop was made at.
    pub tempo: f64,
    pub seconds: f32,
    /// Goes up whenever the loop's audio has changed.
    pub version: u64,
    /// The loop is in its file ([`Engine::loop_file`]) as it is now.
    pub filed: bool,
    /// The rate the loop's frames are at.
    pub sample_rate: u32,
}

/// What a synth's scope draws: the waveform of a held note and the note's amplitude
/// envelope over time.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Scope {
    /// The lowest and highest signal in each column, -1..1 (0 the middle line).
    pub wave: Vec<(f32, f32)>,
    /// The preview note's level in each column, 0..1.
    pub envelope: Vec<f32>,
}

/// The preview note: an A4 held for [`PREVIEW_HOLD`] seconds of a [`PREVIEW_SECONDS`]-second
/// render.
pub const PREVIEW_SECONDS: f64 = 1.0;
pub const PREVIEW_HOLD: f64 = 0.6;
pub const PREVIEW_NOTE: u8 = 69;
pub const PREVIEW_VELOCITY: u8 = 100;
/// Samples the waveform shows, and how much louder than the signal it is drawn.
const SCOPE_WINDOW: usize = 1024;
const SCOPE_GAIN: f32 = 6.0;

/// What a Tune or Check is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuneState {
    Idle,
    Tuning,
    Checking,
    NotTuned,
}

/// What a tuning instrument reports to its screens.
#[derive(Debug, Clone, PartialEq)]
pub struct Readout {
    /// The nearest note heard on the input, and the cents above it.
    pub note: Option<(u8, f32)>,
    pub state: TuneState,
    pub worst_cents: Option<f32>,
    /// When the table was made, in seconds since the Unix epoch.
    pub tuned_at: Option<u64>,
    pub range: Option<(u8, u8)>,
    /// `Some` while tuning live: whether it is locked on.
    pub live_locked: Option<bool>,
    /// The note playing lies outside the tuned range.
    pub clamped: bool,
    pub message: Option<&'static str>,
    /// The notes over target in the last Tune or Check.
    pub off: Vec<u8>,
    /// Hold has the outputs (the Tuner: Mute is on).
    pub holding: bool,
    /// Hops of input the analysis has finished: what feeding it in a closed loop (a
    /// test) waits for.
    pub analysed: u32,
}

/// A native plug-in: its identity, parameters and how to make its engine.
pub struct Class {
    /// The VST3 class id (saved in projects; never change it).
    pub cid: [u8; 16],
    pub name: &'static str,
    /// An instrument (plays notes), else an effect.
    pub instrument: bool,
    pub params: &'static [Param],
    pub pages: &'static [Page],
    /// A new engine at `sample_rate`.
    pub make: fn(sample_rate: f64) -> Box<dyn Engine>,
    /// Whether this class renders a preview for its scope (built-in synths only).
    pub scope: bool,
    /// Must render live on the audio thread rather than being rendered ahead (e.g. CV
    /// outputs or live state).
    pub live_only: bool,
}

impl Class {
    /// Maschine's `plugin_id` for it.
    pub fn plugin_id(&self) -> String {
        let role = if self.instrument { "INSTR" } else { "FX" };
        format!("{VENDOR}:VST3:{role}:{}", self.cid.iter().map(|b| format!("{b:02X}")).collect::<String>())
    }
}

/// Every native plug-in.
pub static CLASSES: &[&Class] = &[
    &crate::replicant::CLASS,
    &crate::plaits::CLASS,
    &crate::zhora::CLASS,
    &crate::tuner::CLASS,
    &crate::tribe::CLASS,
    &crate::vinyl_emulation::CLASS,
    &crate::looper::CLASS,
];

/// The native plug-in with class id `cid`.
pub fn find(cid: &[u8; 16]) -> Option<&'static Class> {
    CLASSES.iter().copied().find(|c| &c.cid == cid)
}

/// Whether `plugin_id` names a native plug-in that must render live (never rendered ahead).
pub fn is_live_only(plugin_id: &str) -> bool {
    CLASSES.iter().any(|c| c.live_only && c.plugin_id() == plugin_id)
}

const MAGIC: &[u8; 4] = b"DKRD";
const VERSION: u32 = 1;

/// A running native plug-in.
pub struct Instance {
    class: &'static Class,
    engine: Box<dyn Engine>,
    /// Normalized values, in `class.params` order.
    values: Vec<f64>,
    /// What modulation gives each, when it drives it (the engine plays that instead).
    modded: Vec<Option<f64>>,
    held: [bool; 128],
    /// Sustain pedal down, and notes it holds.
    pedal: bool,
    sustained: [bool; 128],
    out: (Vec<f32>, Vec<f32>),
    sample_rate: f64,
    dirty: std::sync::atomic::AtomicBool,
    /// One second of the preview note at the current knob values: what the scope draws.
    preview: Option<Vec<f32>>,
    /// Counts the knob changes that dropped the preview: a render from older values
    /// isn't kept. Shared, so the screens can tell a picture is still current without
    /// taking the instance ([`crate::SharedPlugin::scope_rev`]).
    preview_version: Arc<AtomicU64>,
    /// The Maschine chunk last applied.
    pub(crate) chunk: Vec<u8>,
}

impl Instance {
    pub fn new(class: &'static Class, sample_rate: f64) -> Instance {
        let mut engine = (class.make)(sample_rate);
        let values: Vec<f64> = class.params.iter().map(|p| p.default).collect();
        for (p, v) in class.params.iter().zip(&values) {
            engine.set_param(p.id, *v);
        }
        Instance {
            class,
            engine,
            modded: vec![None; values.len()],
            values,
            held: [false; 128],
            pedal: false,
            sustained: [false; 128],
            out: (vec![0.0; crate::MAX_BLOCK], vec![0.0; crate::MAX_BLOCK]),
            sample_rate,
            dirty: Default::default(),
            preview: None,
            preview_version: Default::default(),
            chunk: Vec::new(),
        }
    }

    pub fn class(&self) -> &'static Class {
        self.class
    }

    pub(crate) fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    /// The saved form of the current settings (see the module docs).
    pub fn save(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend(MAGIC);
        out.extend(VERSION.to_le_bytes());
        out.extend((self.values.len() as u32).to_le_bytes());
        for (p, v) in self.class.params.iter().zip(&self.values) {
            out.extend(p.id.to_le_bytes());
            out.extend(v.to_le_bytes());
        }
        let extra = self.engine.save();
        out.extend((extra.len() as u32).to_le_bytes());
        out.extend(extra);
        out
    }

    /// Restore settings from [`Instance::save`]'s bytes (empty: the defaults).
    pub fn load(&mut self, data: &[u8]) -> Result<(), String> {
        let mut values: Vec<f64> = self.class.params.iter().map(|p| p.default).collect();
        let (saved, extra) = read_state(data).map_err(|e| format!("{}: {e}", self.class.name))?;
        for (id, v) in saved {
            if let Some(i) = self.class.params.iter().position(|p| p.id == id) {
                values[i] = v;
            }
        }
        self.engine.reset();
        self.engine.load(extra);
        for (p, v) in self.class.params.iter().zip(&values) {
            self.engine.set_param(p.id, *v);
        }
        self.values = values;
        self.drop_preview();
        self.held = [false; 128];
        self.sustained = [false; 128];
        self.pedal = false;
        Ok(())
    }

    pub(crate) fn set_state(&mut self, state: &crate::state::State) -> Result<(), String> {
        self.load(&state.component)
    }

    pub(crate) fn state(&self) -> crate::state::State {
        crate::state::State { component: self.save(), controller: Vec::new() }
    }

    pub(crate) fn parameter_list(&self, _automatable: bool) -> Vec<ParamInfo> {
        self.class
            .params
            .iter()
            .map(|p| ParamInfo {
                id: p.id,
                title: p.name.to_string(),
                short: p.short.to_string(),
                units: String::new(),
                steps: p.steps,
                default: p.default,
                centred: p.centred,
            })
            .collect()
    }

    pub(crate) fn pages(&self) -> Vec<(String, Vec<(u32, String)>)> {
        self.class.pages.iter().map(|pg| (pg.name.to_string(), pg.knobs.iter().map(|(id, s)| (*id, s.to_string())).collect())).collect()
    }

    pub(crate) fn param_value(&self, id: u32) -> f64 {
        self.class.params.iter().position(|p| p.id == id).map_or(0.0, |i| self.values[i])
    }

    pub(crate) fn param_text(&self, id: u32, v: f64) -> String {
        self.engine.text(id, v)
    }

    pub(crate) fn param_label(&self, id: u32) -> Option<String> {
        self.engine.label(id).map(str::to_string)
    }

    pub(crate) fn set_param(&mut self, id: u32, v: f64) {
        let Some(i) = self.class.params.iter().position(|p| p.id == id) else { return };
        // A trigger: the engine hears every press; nothing is kept, stored or undone.
        if self.engine.momentary(id) {
            return self.engine.set_param(id, v.clamp(0.0, 1.0));
        }
        let p = &self.class.params[i];
        let v = if p.steps > 0 { (v.clamp(0.0, 1.0) * p.steps as f64).round() / p.steps as f64 } else { v.clamp(0.0, 1.0) };
        if self.values[i] != v {
            self.values[i] = v;
            self.drop_preview();
            // Modulation holds it until it lets go (then the knob's value plays).
            if self.modded[i].is_none() {
                self.engine.set_param(id, v);
            }
            self.dirty.store(true, std::sync::atomic::Ordering::Relaxed);
        }
    }

    pub(crate) fn modulate(&mut self, id: u32, v: f64) {
        let Some(i) = self.class.params.iter().position(|p| p.id == id) else { return };
        let v = v.clamp(0.0, 1.0);
        if self.modded[i] != Some(v) {
            self.modded[i] = Some(v);
            self.engine.set_param(id, v);
        }
    }

    pub(crate) fn unmodulate(&mut self, id: u32) {
        let Some(i) = self.class.params.iter().position(|p| p.id == id) else { return };
        if self.modded[i].take().is_some() {
            self.engine.set_param(id, self.values[i]);
        }
    }

    pub(crate) fn modulated(&self, id: u32) -> Option<f64> {
        self.class.params.iter().position(|p| p.id == id).and_then(|i| self.modded[i])
    }

    /// Whether the state changed since last asked: a knob, or the engine by itself.
    pub(crate) fn take_dirty(&self) -> bool {
        let knob = self.dirty.swap(false, std::sync::atomic::Ordering::Relaxed);
        self.engine.take_changed() || knob
    }

    pub(crate) fn take_touched(&self) -> Option<u32> {
        None
    }

    pub(crate) fn note_on(&mut self, pitch: i64, velocity: i64) {
        let p = pitch.clamp(0, 127) as usize;
        if self.held[p] || self.sustained[p] {
            self.engine.note_off(p as u8);
        }
        self.held[p] = true;
        self.sustained[p] = false;
        self.engine.note_on(p as u8, velocity.clamp(1, 127) as u8);
    }

    pub(crate) fn note_off(&mut self, pitch: i64) {
        let p = pitch.clamp(0, 127) as usize;
        if !std::mem::take(&mut self.held[p]) {
            return;
        }
        if self.pedal {
            self.sustained[p] = true;
        } else {
            self.engine.note_off(p as u8);
        }
    }

    pub(crate) fn all_notes_off(&mut self) {
        self.held = [false; 128];
        self.sustained = [false; 128];
        self.pedal = false;
        self.engine.pitch_bend(0.0);
        self.engine.channel_pressure(0.0);
        self.engine.reset();
    }

    /// Native engines take every controller (the sustain pedal is handled here).
    pub(crate) fn takes_controller(&self, _number: usize) -> bool {
        true
    }

    pub(crate) fn control_change(&mut self, number: u8, value: u8) {
        if number == 64 {
            self.pedal = value >= 64;
            if !self.pedal {
                for p in 0..128 {
                    if std::mem::take(&mut self.sustained[p]) {
                        self.engine.note_off(p as u8);
                    }
                }
            }
            return;
        }
        self.engine.control_change(number.min(127), value.min(127));
    }

    pub(crate) fn pitch_bend(&mut self, value: u16) {
        self.engine.pitch_bend((value.min(16383) as f32 - 8192.0) / 8192.0);
    }

    pub(crate) fn channel_pressure(&mut self, value: u8) {
        self.engine.channel_pressure(f32::from(value.min(127)) / 127.0);
    }

    pub(crate) fn has_sidechain(&self) -> bool {
        self.engine.has_sidechain()
    }

    #[cfg(test)]
    pub(crate) fn process_input(&mut self, frames: usize, transport: &Transport, input: Option<(&[f32], &[f32])>) -> (&[f32], &[f32]) {
        self.process_input_sc(frames, transport, input, None)
    }

    pub(crate) fn process_input_sc(
        &mut self,
        frames: usize,
        transport: &Transport,
        input: Option<(&[f32], &[f32])>,
        sidechain: Option<(&[f32], &[f32])>,
    ) -> (&[f32], &[f32]) {
        let n = frames.min(crate::MAX_BLOCK);
        let (l, r) = (&mut self.out.0[..n], &mut self.out.1[..n]);
        l.fill(0.0);
        r.fill(0.0);
        if let Some((il, ir)) = input {
            let k = n.min(il.len()).min(ir.len());
            l[..k].copy_from_slice(&il[..k]);
            r[..k].copy_from_slice(&ir[..k]);
        }
        self.engine.process_sc(l, r, sidechain, transport);
        (&self.out.0[..n], &self.out.1[..n])
    }

    pub(crate) fn output_bus(&self, bus: usize, frames: usize) -> Option<(&[f32], &[f32])> {
        let n = frames.min(crate::MAX_BLOCK);
        if bus == 0 {
            return Some((&self.out.0[..n], &self.out.1[..n]));
        }
        self.engine.output(bus, n)
    }

    pub(crate) fn output_count(&self) -> usize {
        self.engine.outputs()
    }

    pub(crate) fn output_name(&self, bus: usize) -> Option<String> {
        self.engine.output_name(bus)
    }

    pub(crate) fn cv(&self, signal: usize, frames: usize) -> Option<(usize, &[f32])> {
        self.engine.cv(signal, frames)
    }

    pub(crate) fn input(&mut self, left: &[f32], right: &[f32]) {
        self.engine.input(left, right);
    }

    pub(crate) fn input_source(&self) -> Option<InputSource> {
        self.engine.input_source()
    }

    pub(crate) fn readout(&self) -> Option<Readout> {
        self.engine.readout()
    }

    /// What the synth's scope draws: the preview note last rendered for the current knob
    /// values, downsampled to `columns`. `None` for a plug-in without a scope, and while
    /// the knobs have moved since the last render ([`Self::preview_job`] says what to
    /// render). It never renders: the audio thread waits on whoever holds the instance.
    pub(crate) fn scope(&self, columns: usize) -> Option<Scope> {
        if columns == 0 || !self.class.scope {
            return None;
        }
        self.preview.as_deref().map(|mono| scope_of(mono, columns))
    }

    /// What to render for the scope, when the preview is out of date: a copy of the knob
    /// values, to render with the instance let go ([`PreviewJob::render`]) and hand back
    /// ([`Self::set_preview`]). `None` with a preview that is current, or no scope.
    pub(crate) fn preview_job(&self) -> Option<PreviewJob> {
        (self.class.scope && self.preview.is_none()).then(|| PreviewJob {
            class: self.class,
            values: self.values.clone(),
            sample_rate: self.sample_rate,
            version: self.preview_version.load(Ordering::Relaxed),
        })
    }

    /// Keep a rendered preview, unless a knob moved since its job was taken (the next
    /// look renders it again). Whether it was kept.
    pub(crate) fn set_preview(&mut self, rendered: Preview) -> bool {
        let current = rendered.version == self.preview_version.load(Ordering::Relaxed) && std::ptr::eq(rendered.class, self.class);
        if current {
            self.preview = Some(rendered.mono);
        }
        current
    }

    /// The scope as the screens get it: the preview rendered first, if it is out of date.
    #[cfg(test)]
    pub(crate) fn rendered_scope(&mut self, columns: usize) -> Option<Scope> {
        if let Some(job) = self.preview_job() {
            assert!(self.set_preview(job.render()));
        }
        self.scope(columns)
    }

    /// The preview no longer shows the knobs: the next look renders it again.
    fn drop_preview(&mut self) {
        self.preview = None;
        self.preview_version.fetch_add(1, Ordering::Relaxed);
    }

    /// The preview's version, for a plug-in with a scope.
    pub(crate) fn scope_rev(&self) -> Option<Arc<AtomicU64>> {
        self.class.scope.then(|| self.preview_version.clone())
    }

    pub(crate) fn changed(&self) -> bool {
        self.engine.changed()
    }

    pub(crate) fn take_request(&mut self) -> Option<Request> {
        self.engine.take_request()
    }

    pub(crate) fn looper(&self) -> Option<LooperView> {
        self.engine.looper()
    }

    pub(crate) fn loop_peaks(&self, columns: usize, out: &mut Vec<(f32, f32)>) {
        self.engine.loop_peaks(columns, out);
    }

    pub(crate) fn loop_copy(&self, at: usize, out: &mut [[f32; 2]]) -> usize {
        self.engine.loop_copy(at, out)
    }

    pub(crate) fn loop_load(&mut self, frames: &[[f32; 2]], rate: u32) {
        self.engine.loop_load(frames, rate);
    }

    pub(crate) fn loop_file(&self) -> String {
        self.engine.loop_file()
    }

    pub(crate) fn set_loop_file(&mut self, name: &str) {
        self.engine.set_loop_file(name);
    }

    pub(crate) fn latency(&mut self, frames: usize) {
        self.engine.latency(frames);
    }
}

/// A synth's knob values, copied out of its instance to render its preview note from
/// with the instance let go: a render takes far longer than the audio thread can wait.
pub struct PreviewJob {
    class: &'static Class,
    values: Vec<f64>,
    sample_rate: f64,
    version: u64,
}

/// A rendered preview note, for [`Instance::set_preview`].
pub struct Preview {
    class: &'static Class,
    mono: Vec<f32>,
    version: u64,
}

impl PreviewJob {
    /// Render the preview note with the copied knob values, on an engine of its own: an
    /// A4 held for part of the second, then released, as mono samples.
    pub fn render(self) -> Preview {
        let mut engine = (self.class.make)(self.sample_rate);
        for (p, v) in self.class.params.iter().zip(&self.values) {
            engine.set_param(p.id, *v);
        }
        let total = (self.sample_rate * PREVIEW_SECONDS).round() as usize;
        let hold = (self.sample_rate * PREVIEW_HOLD).round() as usize;
        let mut mono = Vec::with_capacity(total);
        let transport = Transport::default();
        let mut left = vec![0.0f32; crate::MAX_BLOCK];
        let mut right = vec![0.0f32; crate::MAX_BLOCK];
        engine.note_on(PREVIEW_NOTE, PREVIEW_VELOCITY);
        let mut done = 0;
        let mut released = false;
        while done < total {
            if !released && done >= hold {
                engine.note_off(PREVIEW_NOTE);
                released = true;
            }
            let until = if released { total } else { hold.min(total) };
            let n = (until - done).min(crate::MAX_BLOCK);
            let (l, r) = (&mut left[..n], &mut right[..n]);
            l.fill(0.0);
            r.fill(0.0);
            engine.process(l, r, &transport);
            mono.extend(l.iter().zip(r.iter()).map(|(a, b)| 0.5 * (a + b)));
            done += n;
        }
        Preview { class: self.class, mono, version: self.version }
    }
}

impl Preview {
    /// The picture of it, `columns` wide.
    pub fn scope(&self, columns: usize) -> Scope {
        scope_of(&self.mono, columns)
    }
}

/// A preview note (mono) as a scope draws it: the waveform of a slice, and the note's
/// envelope over all of it.
pub fn scope_of(mono: &[f32], columns: usize) -> Scope {
    let n = mono.len();
    let mut wave = Vec::with_capacity(columns);
    let mut envelope = Vec::with_capacity(columns);
    for c in 0..columns {
        let a = c * n / columns;
        let b = ((c + 1) * n / columns).max(a + 1).min(n);
        let mut peak = 0.0f32;
        for &x in &mono[a..b] {
            if x.is_finite() {
                peak = peak.max(x.abs());
            }
        }
        envelope.push((peak * SCOPE_GAIN).clamp(0.0, 1.0));
    }
    // Show a slice of the note, at 30 % of its length (the familiar triggered picture),
    // from a rising zero crossing.
    let start = (n * 3 / 10).min(n);
    let window = &mono[start..(start + SCOPE_WINDOW).min(n)];
    let at = (1..window.len()).find(|&i| window[i - 1] < 0.0 && window[i] >= 0.0).unwrap_or(0);
    let window = &window[at..];
    for c in 0..columns {
        let a = c * window.len() / columns;
        let b = ((c + 1) * window.len() / columns).max(a + 1).min(window.len());
        let (mut lo, mut hi) = (f32::INFINITY, f32::NEG_INFINITY);
        for &x in &window[a..b] {
            if !x.is_finite() {
                continue;
            }
            let x = x * SCOPE_GAIN;
            lo = lo.min(x);
            hi = hi.max(x);
        }
        if lo.is_finite() && hi.is_finite() {
            wave.push((lo.clamp(-1.0, 1.0), hi.clamp(-1.0, 1.0)));
        } else {
            wave.push((0.0, 0.0));
        }
    }
    Scope { wave, envelope }
}

/// A saved state's parameter values (id, normalized; non-finite ones left out) and the
/// engine's own bytes (see the module docs). Empty: none.
fn read_state(data: &[u8]) -> Result<(Vec<(u32, f64)>, &[u8]), String> {
    if data.is_empty() {
        return Ok((Vec::new(), &[]));
    }
    let mut r = Reader(data);
    if r.take(4)? != MAGIC {
        return Err("not a DECKARD state".into());
    }
    let version = r.u32()?;
    if version > VERSION {
        return Err(format!("saved by a newer DECKARD (state version {version})"));
    }
    let mut values = Vec::new();
    for _ in 0..r.u32()? {
        let (id, v) = (r.u32()?, f64::from_le_bytes(r.take(8)?.try_into().unwrap()));
        if v.is_finite() {
            values.push((id, v.clamp(0.0, 1.0)));
        }
    }
    let n = r.u32()? as usize;
    Ok((values, r.take(n)?))
}

/// The parameter values (id, normalized) saved in a native plug-in's Maschine chunk, as
/// [`Instance::load`] reads them; parameters not saved are left out.
pub fn saved_params(chunk: &[u8]) -> Result<Vec<(u32, f64)>, String> {
    let state = crate::state::unwrap_chunk(chunk, crate::state::Format::Vst3)?;
    Ok(read_state(&state.component)?.0)
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        if self.0.len() < n {
            return Err("DECKARD state is truncated".into());
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Ok(a)
    }

    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Host, Slot};
    use std::sync::Arc;

    /// A native engine with three output buses (the last two unnamed or named).
    struct Multi {
        aux: (Vec<f32>, Vec<f32>),
    }

    impl Engine for Multi {
        fn set_param(&mut self, _: u32, _: f64) {}
        fn note_on(&mut self, _: u8, _: u8) {}
        fn note_off(&mut self, _: u8) {}
        fn reset(&mut self) {}
        fn process(&mut self, _: &mut [f32], _: &mut [f32], _: &Transport) {}
        fn outputs(&self) -> usize {
            3
        }
        fn output_name(&self, bus: usize) -> Option<String> {
            match bus {
                0 => Some("Main".into()),
                2 => Some("Aux 2".into()),
                _ => None,
            }
        }
        fn output(&self, bus: usize, frames: usize) -> Option<(&[f32], &[f32])> {
            (bus == 1 || bus == 2).then(|| (&self.aux.0[..frames], &self.aux.1[..frames]))
        }
    }

    struct Plain;

    impl Engine for Plain {
        fn set_param(&mut self, _: u32, _: f64) {}
        fn note_on(&mut self, _: u8, _: u8) {}
        fn note_off(&mut self, _: u8) {}
        fn reset(&mut self) {}
        fn process(&mut self, _: &mut [f32], _: &mut [f32], _: &Transport) {}
    }

    static MULTI: Class = Class {
        cid: [7; 16],
        name: "Multi",
        instrument: true,
        params: &[],
        pages: &[],
        make: |_| Box::new(Multi { aux: (vec![0.25; crate::MAX_BLOCK], vec![0.5; crate::MAX_BLOCK]) }),
        scope: false,
        live_only: false,
    };

    static PLAIN: Class = Class {
        cid: [8; 16],
        name: "Plain",
        instrument: true,
        params: &[],
        pages: &[],
        make: |_| Box::new(Plain),
        scope: false,
        live_only: false,
    };

    /// A native plug-in says how many output buses it has and what they're called.
    #[test]
    fn native_plugin_reports_extra_buses() {
        let id = |c: &Class| crate::PluginId::parse(&c.plugin_id(), c.name).unwrap();
        let p = crate::Plugin::native(&MULTI, id(&MULTI), "Multi", 48_000.0);
        assert_eq!(p.output_count(), 3);
        assert_eq!(p.output_name(0), "Main");
        assert_eq!(p.output_name(1), "Out 2");
        assert_eq!(p.output_name(2), "Aux 2");
        let (l, r) = p.output_bus(2, 16).unwrap();
        assert_eq!((l, r), (&[0.25f32; 16][..], &[0.5f32; 16][..]));
        assert!(p.output_bus(3, 16).is_none());
        let q = crate::Plugin::native(&PLAIN, id(&PLAIN), "Plain", 48_000.0);
        assert_eq!(q.output_count(), 1);
        assert_eq!(q.output_name(0), "Out 1");
        assert!(q.output_bus(1, 16).is_none());
    }

    /// Channel pressure reaches a native engine as 0..1, and "all notes off" lets it go.
    #[test]
    fn channel_pressure_reaches_a_native_engine_and_all_notes_off_lets_go() {
        use std::sync::atomic::{AtomicU32, Ordering};
        static SEEN: AtomicU32 = AtomicU32::new(u32::MAX);
        struct Pressed;
        impl Engine for Pressed {
            fn set_param(&mut self, _: u32, _: f64) {}
            fn note_on(&mut self, _: u8, _: u8) {}
            fn note_off(&mut self, _: u8) {}
            fn channel_pressure(&mut self, pressure: f32) {
                SEEN.store(pressure.to_bits(), Ordering::Relaxed);
            }
            fn reset(&mut self) {}
            fn process(&mut self, _: &mut [f32], _: &mut [f32], _: &Transport) {}
        }
        static PRESSED: Class = Class {
            cid: [9; 16],
            name: "Pressed",
            instrument: true,
            params: &[],
            pages: &[],
            make: |_| Box::new(Pressed),
            scope: false,
            live_only: false,
        };
        let id = crate::PluginId::parse(&PRESSED.plugin_id(), PRESSED.name).unwrap();
        let mut p = crate::Plugin::native(&PRESSED, id, "Pressed", 48_000.0);
        p.channel_pressure(127);
        assert_eq!(f32::from_bits(SEEN.load(Ordering::Relaxed)), 1.0);
        p.channel_pressure(200);
        assert_eq!(f32::from_bits(SEEN.load(Ordering::Relaxed)), 1.0, "clamped");
        p.all_notes_off();
        assert_eq!(f32::from_bits(SEEN.load(Ordering::Relaxed)), 0.0);
    }

    /// The saved values read from a chunk without making the plug-in; a state from a newer
    /// DECKARD is refused, and one that isn't a chunk is an error.
    #[test]
    fn saved_params_reads_a_chunk() {
        let class = CLASSES[0];
        let param = class.params.iter().find(|p| p.steps == 0).unwrap().id;
        let id = crate::state::PluginId::parse(&class.plugin_id(), class.name).unwrap();
        let mut p = crate::Plugin::native(class, id, class.name, 48_000.0);
        p.set_param(param, 0.25);
        let saved = saved_params(&p.save_chunk()).unwrap();
        assert_eq!(saved.len(), class.params.len());
        assert!(saved.contains(&(param, 0.25)));
        assert!(saved_params(&[]).unwrap().is_empty());
        let mut newer = Instance::new(class, 48_000.0).save();
        newer[4..8].copy_from_slice(&(VERSION + 1).to_le_bytes());
        assert!(read_state(&newer).unwrap_err().contains("newer"));
        let mut odd = Instance::new(class, 48_000.0).save();
        odd[16..24].copy_from_slice(&f64::NAN.to_le_bytes());
        assert_eq!(read_state(&odd).unwrap().0.len(), class.params.len() - 1, "a value that isn't finite is left out");
    }

    /// A native plug-in's state goes through Maschine's chunk (a `.vstpreset` in the
    /// `PluginHost`) and back; an empty chunk, as Maschine re-saves one it never ran,
    /// loads the defaults.
    #[test]
    fn chunks_load_through_the_host() {
        let class = CLASSES[0];
        let id = class.plugin_id();
        let param = class.params.iter().find(|p| p.steps == 0).unwrap().id;
        let mut host = Host::default();
        let a = host.instance(Slot::Sound { group: 0, sound: 0 }, &id, class.name, &[], 48_000.0).unwrap();
        let chunk = {
            let mut p = a.park(crate::Why::Test);
            assert!(p.is_native());
            p.set_param(param, 0.123);
            assert!(p.take_dirty());
            p.save_chunk()
        };
        let b = host.instance(Slot::Sound { group: 0, sound: 1 }, &id, class.name, &chunk, 48_000.0).unwrap();
        assert_eq!(b.park(crate::Why::Test).param_value(param), 0.123);
        assert_eq!(b.park(crate::Why::Test).save_chunk(), chunk);
        let empty = [1u32.to_le_bytes(), 1u32.to_le_bytes(), 0u32.to_le_bytes()].concat();
        let c = host.instance(Slot::Sound { group: 0, sound: 2 }, &id, class.name, &empty, 48_000.0).unwrap();
        let default = class.params.iter().find(|p| p.id == param).unwrap().default;
        assert_eq!(c.park(crate::Why::Test).param_value(param), default);
        // The same slot with another chunk reloads in place.
        let again = host.instance(Slot::Sound { group: 0, sound: 2 }, &id, class.name, &chunk, 48_000.0).unwrap();
        assert!(Arc::ptr_eq(&c, &again));
        assert_eq!(again.park(crate::Why::Test).param_value(param), 0.123);
    }

    /// Modulation moves what the engine plays, not the knob (nor the saved state);
    /// let go, the engine has the knob's value again.
    #[test]
    fn modulation_leaves_the_knob() {
        let class = CLASSES[0];
        let param = class.params.iter().find(|p| p.steps == 0).unwrap().id;
        let mut p = crate::Plugin::native(class, crate::PluginId::parse(&class.plugin_id(), class.name).unwrap(), class.name, 48_000.0);
        let knob = p.param_value(param);
        p.modulate(param, 0.9);
        assert_eq!(p.modulated(param), Some(0.9));
        assert_eq!(p.param_value(param), knob);
        assert!(!p.take_dirty(), "no edit of the state");
        p.unmodulate(param);
        assert_eq!(p.modulated(param), None);
    }

    /// A knob turned while modulation holds the parameter is what plays after it.
    #[test]
    fn a_knob_turned_while_modulated_plays_after() {
        let class = CLASSES[0];
        let param = class.params.iter().find(|p| p.steps == 0).unwrap().id;
        let mut p = crate::Plugin::native(class, crate::PluginId::parse(&class.plugin_id(), class.name).unwrap(), class.name, 48_000.0);
        p.modulate(param, 0.9);
        p.set_param(param, 0.3);
        assert_eq!(p.modulated(param), Some(0.9), "modulation still holds it");
        p.unmodulate(param);
        assert_eq!(p.param_value(param), 0.3);
    }

    /// The picture keeps NaNs out: a column with no finite sample is zero, never an
    /// inverted low/high pair.
    #[test]
    fn the_scope_picture_keeps_nan_out() {
        let s = scope_of(&[0.1, f32::NAN, -0.1, f32::NAN], 4);
        assert!(s.wave.iter().all(|(lo, hi)| lo.is_finite() && hi.is_finite() && lo <= hi));
        assert!(s.envelope.iter().all(|v| v.is_finite()));
    }

    /// The preview renders once and is reused: a redraw only asks for columns.
    #[test]
    fn the_preview_renders_once_until_a_knob_changes() {
        let mut inst = Instance::new(&crate::replicant::CLASS, 48_000.0);
        inst.rendered_scope(8);
        assert!(inst.preview_job().is_none(), "rendered: nothing to render");
        inst.preview = Some(vec![0.5; 32]);
        inst.rendered_scope(16);
        assert_eq!(inst.preview.as_deref(), Some(&[0.5f32; 32][..]), "the cached preview is reused");
        let id = inst.class.params[0].id;
        inst.set_param(id, 1.0);
        assert!(inst.preview.is_none(), "a knob drops the preview");
        assert!(inst.scope(16).is_none(), "and there is no picture of the old values");
        inst.rendered_scope(16);
        assert!(inst.preview.as_ref().is_some_and(|p| p.len() != 32), "the next look renders it again");
    }

    /// Loading a state drops the preview with the values it was rendered from.
    #[test]
    fn loading_a_state_drops_the_preview() {
        let mut inst = Instance::new(&crate::replicant::CLASS, 48_000.0);
        inst.rendered_scope(8);
        inst.load(&[]).unwrap();
        assert!(inst.preview.is_none());
    }

    /// Engines made for [`COUNTED`]: one for the instance, one more for each render.
    static MADE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    static COUNTED: Class = Class {
        cid: [10; 16],
        name: "Counted",
        instrument: true,
        params: &[],
        pages: &[],
        make: |_| {
            MADE.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Box::new(Plain)
        },
        scope: true,
        live_only: false,
    };

    /// The preview is never rendered with the plug-in locked, which the audio thread
    /// waits on: looking at the scope makes no engine and plays nothing; the render runs
    /// on a copy of the knobs, with the lock free (here taken by someone else meanwhile),
    /// and is stored afterwards.
    #[test]
    fn the_preview_renders_with_the_plugin_unlocked() {
        let made = || MADE.load(std::sync::atomic::Ordering::SeqCst);
        let id = crate::PluginId::parse(&COUNTED.plugin_id(), COUNTED.name).unwrap();
        let shared = std::sync::Arc::new(std::sync::Mutex::new(crate::Plugin::native(&COUNTED, id, "Counted", 48_000.0)));
        let before = made();
        let job = {
            let p = shared.lock().unwrap();
            assert!(p.scope(8).is_none(), "nothing rendered yet");
            p.preview_job().expect("a preview to render")
        };
        assert_eq!(made(), before, "neither the look nor the job rendered anything");
        let rendered = {
            // (As the audio thread has it for a block: the render doesn't need it.)
            let _audio = shared.try_lock().expect("not held");
            job.render()
        };
        assert_eq!(made(), before + 1, "the render has an engine of its own");
        let mut p = shared.lock().unwrap();
        assert!(p.set_preview(rendered));
        assert_eq!(p.scope(8).map(|s| s.wave.len()), Some(8));
        assert!(p.preview_job().is_none());
        assert_eq!(made(), before + 1, "showing it renders nothing more");
    }

    /// A render from knob values that have moved since isn't kept: the next look renders
    /// the new ones.
    #[test]
    fn a_stale_render_is_not_kept() {
        let mut inst = Instance::new(&crate::replicant::CLASS, 48_000.0);
        let job = inst.preview_job().unwrap();
        let id = inst.class.params[0].id;
        inst.set_param(id, 1.0);
        assert!(!inst.set_preview(job.render()));
        assert!(inst.scope(8).is_none() && inst.preview_job().is_some());
    }

    #[test]
    fn live_only_identifies_live_native_plugins() {
        assert!(is_live_only(&crate::zhora::CLASS.plugin_id()));
        assert!(!is_live_only(&crate::replicant::CLASS.plugin_id()));
        assert!(!is_live_only(&crate::plaits::CLASS.plugin_id()));
        assert!(!is_live_only(&crate::tribe::CLASS.plugin_id()));
        assert!(!is_live_only(&crate::tuner::CLASS.plugin_id()));
        assert!(!is_live_only("Other:VST3:INSTR:00"));
    }

    #[test]
    fn param_builder_and_param_info_defaults() {
        const PLAIN: Param = Param::new(1, "Cutoff", "CUTOFF", 0.5, 0);
        const CENTRED: Param = Param::new(2, "Pan", "PAN", 0.5, 0).centred();
        assert!(!PLAIN.centred);
        assert_eq!((PLAIN.id, PLAIN.name, PLAIN.short, PLAIN.default, PLAIN.steps), (1, "Cutoff", "CUTOFF", 0.5, 0));
        assert!(CENTRED.centred);
        assert_eq!((CENTRED.id, CENTRED.name, CENTRED.short), (2, "Pan", "PAN"));

        let info = ParamInfo { id: 3, title: "Level".into(), default: 0.75, ..Default::default() };
        assert_eq!(info.id, 3);
        assert_eq!(info.title, "Level");
        assert!(info.short.is_empty() && info.units.is_empty());
        assert_eq!(info.steps, 0);
        assert_eq!(info.default, 0.75);
        assert!(!info.centred);
    }
}
