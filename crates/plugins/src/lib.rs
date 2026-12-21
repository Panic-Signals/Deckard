//! Hosting the plug-ins a Maschine project uses (VST3; VST2 plug-ins through their
//! VST3 versions, see [`state`]; Audio Units on macOS, see [`au`]).
//!
//! [`Host`] keeps one [`Plugin`] instance per slot of the project (a sound's
//! instrument, say), so they survive the engine being rebuilt after every edit.
//! Instances are created and given their state on the main thread; the audio thread
//! calls [`Plugin::process`] under the instance's mutex.

#[cfg(target_os = "macos")]
pub mod au;
pub mod com;
pub mod editor;
pub mod kontakt;
pub mod module;
pub mod native;
pub mod nks;
mod reaktor_factory;
#[cfg(windows)]
mod reaktor_preset;
pub mod spectrum;
pub mod tuner;
mod vinyl_emulation;
#[cfg(test)]
mod vinyl_emulation_tests;
pub mod zhora;
/// Mutable Instruments' licence (Plaits), for the About box.
pub use deckard_mi::LICENSE as MUTABLE_INSTRUMENTS_LICENSE;
pub mod held;
pub mod looper;
mod looper_tape;
#[cfg(test)]
mod looper_tape_tests;
#[cfg(test)]
mod looper_tests;
mod plaits;
pub mod queue;
pub mod quiet;
mod replicant;
#[cfg(target_os = "linux")]
pub mod runloop;
pub mod scan;
pub mod seh;
mod shared;
pub mod state;
pub mod tap;
mod tribe;
pub use held::{Held, LongHold, Why, note_counts, take_long_holds};
pub use seh::set_fault_logger;

pub use shared::{Shared, SharedPlugin};

use com::{ComponentHandler, Edits, EventList, HostApp, ParameterChanges, Stream};
use module::Module;
use state::{PluginId, State};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use vst3::Steinberg::Vst::*;
use vst3::Steinberg::*;
use vst3::{ComPtr, ComWrapper, Interface};

#[cfg(not(windows))]
unsafe extern "C" {
    fn _exit(code: i32) -> !;
}

/// End the process now. Unlike `std::process::exit`, this skips the exit-time
/// destructors of loaded plug-ins: some (NI's, whose editors use their own Qt) crash
/// or hang in them once the host has started tearing down. Call it instead of returning
/// from `main` in programs that may have loaded plug-ins.
pub fn exit(code: i32) -> ! {
    use std::io::Write;
    let _ = std::io::stdout().flush();
    let _ = std::io::stderr().flush();
    // Windows' `_exit` is `ExitProcess`, which still detaches every DLL, running those
    // destructors; only `TerminateProcess` doesn't.
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::System::Threading::{GetCurrentProcess, TerminateProcess};
        TerminateProcess(GetCurrentProcess(), code as u32);
        std::process::abort()
    }
    #[cfg(not(windows))]
    unsafe {
        _exit(code)
    }
}

/// Whether this is the process's main thread (where plug-ins must be created).
pub fn on_main_thread() -> bool {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn pthread_main_np() -> i32;
        }
        unsafe { pthread_main_np() != 0 }
    }
    #[cfg(target_os = "linux")]
    {
        // The main thread's id is the process's.
        unsafe { libc::gettid() == libc::getpid() }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        // Known once `mark_main_thread` has run; until then, trust the caller.
        MAIN_THREAD.get().is_none_or(|t| *t == std::thread::current().id())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
static MAIN_THREAD: std::sync::OnceLock<std::thread::ThreadId> = std::sync::OnceLock::new();

/// Call first thing in `main` on systems that can't tell the main thread apart
/// (Windows), so [`on_main_thread`] can.
pub fn mark_main_thread() {
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = MAIN_THREAD.set(std::thread::current().id());
}

/// Largest block passed to a plug-in; longer requests are split by the caller.
pub const MAX_BLOCK: usize = 1024;

/// The song position, for tempo-synced plug-ins.
#[derive(Debug, Clone, Copy, Default)]
pub struct Transport {
    pub tempo: f64,
    pub playing: bool,
    /// Position in quarter notes.
    pub quarters: f64,
    pub numerator: i32,
    pub denominator: i32,
    /// Quarter notes the song played before `quarters` last went back to a loop's start
    /// (0 if it hasn't), so [`Transport::song`] counts on through the loops.
    pub looped: f64,
}

impl Transport {
    /// The song's position in quarter notes, counting on through loops: what a hosted
    /// plug-in is told. A phrase longer than the pattern (a Kontakt guitar's strum
    /// pattern) plays through instead of starting over at every pass.
    pub fn song(&self) -> f64 {
        self.quarters + self.looped
    }
}

/// Parameters of one plug-in modulation can drive at once.
pub(crate) const MODDED: usize = 64;

/// Saved knob bases for the parameters currently modulated. A packed atomic keeps
/// identity and value coherent while the UI reads without the instance mutex.
struct KnobBases([AtomicU64; MODDED]);
impl Default for KnobBases {
    fn default() -> Self {
        Self(std::array::from_fn(|_| AtomicU64::new(u64::MAX)))
    }
}
impl KnobBases {
    fn get(&self, id: u32) -> Option<f64> {
        self.0.iter().find_map(|c| {
            let v = c.load(Ordering::Relaxed);
            (v != u64::MAX && (v >> 32) as u32 == id).then(|| f32::from_bits(v as u32) as f64)
        })
    }
    fn set(&self, id: u32, value: f64) {
        let c = self
            .0
            .iter()
            .find(|c| {
                let v = c.load(Ordering::Relaxed);
                v != u64::MAX && (v >> 32) as u32 == id
            })
            .or_else(|| self.0.iter().find(|c| c.load(Ordering::Relaxed) == u64::MAX));
        if let Some(c) = c {
            c.store(((id as u64) << 32) | (value as f32).to_bits() as u64, Ordering::Relaxed);
        }
    }
    fn remove(&self, id: u32) {
        for c in &self.0 {
            let v = c.load(Ordering::Relaxed);
            if v != u64::MAX && (v >> 32) as u32 == id {
                c.store(u64::MAX, Ordering::Relaxed);
            }
        }
    }
}

/// A running VST3 plug-in.
struct Vst3 {
    label: String,
    faulted: Arc<AtomicBool>,
    component: std::mem::ManuallyDrop<ComPtr<IComponent>>,
    processor: std::mem::ManuallyDrop<ComPtr<IAudioProcessor>>,
    controller: Option<ComPtr<IEditController>>,
    /// The controller is a separate object (not the component itself).
    separate: bool,
    /// Processor and controller talk through these when separate.
    connection: Option<(ComPtr<IConnectionPoint>, ComPtr<IConnectionPoint>)>,
    _host: ComWrapper<HostApp>,
    /// Keeps the factory alive as long as its instances.
    _module: Arc<Module>,
    _handler: ComWrapper<ComponentHandler>,
    edits: Arc<Mutex<Edits>>,
    events: ComWrapper<EventList>,
    params_in: ComWrapper<ParameterChanges>,
    /// Parameters modulation drives (id, value, the knob's own value), room made with
    /// the plug-in.
    modded: Vec<(u32, f64, f64)>,
    /// Times a parameter started being modulated (for a state read without the instance
    /// to tell a modulation that began meanwhile).
    mod_starts: u64,
    knob_bases: Arc<KnobBases>,
    params_out: ComWrapper<ParameterChanges>,
    /// [bus][channel] buffers of MAX_BLOCK frames, and pointers to them.
    inputs: Vec<Vec<Vec<f32>>>,
    outputs: Vec<Vec<Vec<f32>>>,
    /// The plug-in's name for each output bus.
    output_names: Vec<String>,
    in_ptrs: Vec<Vec<*mut f32>>,
    out_ptrs: Vec<Vec<*mut f32>>,
    in_buses: Vec<AudioBusBuffers>,
    out_buses: Vec<AudioBusBuffers>,
    sample_rate: f64,
    /// Samples processed so far.
    clock: i64,
    held: [bool; 128],
    /// The parameter each MIDI controller drives (0..=127, then 128 aftertouch, 129
    /// pitch bend), from the plug-in's `IMidiMapping`: VST3 has no MIDI controller
    /// messages, so hosts send them as parameter changes.
    midi_map: [Option<ParamID>; 130],
    /// Controllers moved away from their resting value (to reset on stop).
    moved: [bool; 130],
    active: bool,
    /// The Maschine chunk last applied (to reuse the instance when it hasn't changed).
    chunk: Vec<u8>,
}

// VST3 objects may be used from any thread as long as calls are not concurrent, which
// the mutex around each instance ensures. Processing happens on the audio thread.
unsafe impl Send for Vst3 {}

/// One running plug-in: a VST3, one of DECKARD's own ([`native`]) or an Audio Unit
/// ([`au`]).
pub struct Plugin {
    pub name: String,
    pub id: PluginId,
    kind: Kind,
    spectrum_tap: Option<spectrum::Tap>,
    /// Where its audio goes for the UI to look at ([`Plugin::set_tap`]).
    tap: Option<tap::Tap>,
    /// A fingerprint of its chunk ([`SharedPlugin::chunk_is`]).
    chunk_fp: Arc<AtomicU64>,
}

enum Kind {
    Vst3(Box<Vst3>),
    Native(Box<native::Instance>),
    #[cfg(target_os = "macos")]
    AudioUnit(Box<au::AudioUnit>),
}

/// Call `$e` on whichever plug-in runs.
macro_rules! each {
    ($self:ident, $p:ident => $e:expr) => {
        match &$self.kind {
            Kind::Vst3($p) => $e,
            Kind::Native($p) => $e,
            #[cfg(target_os = "macos")]
            Kind::AudioUnit($p) => $e,
        }
    };
    (mut $self:ident, $p:ident => $e:expr) => {
        match &mut $self.kind {
            Kind::Vst3($p) => $e,
            Kind::Native($p) => $e,
            #[cfg(target_os = "macos")]
            Kind::AudioUnit($p) => $e,
        }
    };
}

impl Plugin {
    /// Create an instance of `id`'s class from `module`, ready to process at
    /// `sample_rate`, with no state set yet.
    pub fn new(module: &Arc<Module>, id: PluginId, name: &str, sample_rate: f64) -> Result<Plugin, String> {
        let v = Vst3::new(module, &id, name, sample_rate)?;
        Ok(Plugin { name: name.to_string(), id, kind: Kind::Vst3(Box::new(v)), spectrum_tap: None, tap: None, chunk_fp: held::empty_fp() })
    }

    /// True if this instance hit a native hardware fault and has been quarantined.
    pub fn is_faulted(&self) -> bool {
        match &self.kind {
            Kind::Vst3(p) => p.faulted.load(Ordering::Relaxed),
            _ => false,
        }
    }

    pub(crate) fn faulted_flag(&self) -> Option<Arc<AtomicBool>> {
        match &self.kind {
            Kind::Vst3(p) => Some(p.faulted.clone()),
            _ => None,
        }
    }

    /// An instance of one of DECKARD's own plug-ins, at its default settings.
    pub fn native(class: &'static native::Class, id: PluginId, name: &str, sample_rate: f64) -> Plugin {
        Plugin {
            name: name.to_string(),
            id,
            kind: Kind::Native(Box::new(native::Instance::new(class, sample_rate))),
            spectrum_tap: None,
            tap: None,
            chunk_fp: held::empty_fp(),
        }
    }

    /// An instance of the Audio Unit `id` names, ready to process at `sample_rate`, with
    /// no state set yet.
    #[cfg(target_os = "macos")]
    pub fn audio_unit(id: PluginId, name: &str, sample_rate: f64) -> Result<Plugin, String> {
        let au = au::AudioUnit::new(&id, sample_rate)?;
        Ok(Plugin {
            name: name.to_string(),
            id,
            kind: Kind::AudioUnit(Box::new(au)),
            spectrum_tap: None,
            tap: None,
            chunk_fp: held::empty_fp(),
        })
    }

    /// What an Audio Unit shares with its window; none for any other plug-in.
    #[cfg(target_os = "macos")]
    pub(crate) fn audio_unit_shared(&self) -> Option<Arc<au::Shared>> {
        match &self.kind {
            Kind::AudioUnit(p) => Some(p.shared().clone()),
            _ => None,
        }
    }

    /// Process a few blocks of silence, here rather than on the audio thread: many
    /// plug-ins set themselves up on their first blocks (2–3 ms each for some, most of
    /// a 128-frame block's time). Only for an instance nothing else plays yet.
    pub fn warm_up(&mut self) {
        let was_dirty = match &self.kind {
            Kind::Vst3(v) => v.edits.lock().is_ok_and(|e| e.dirty),
            _ => false,
        };
        let silence = [0f32; MAX_BLOCK];
        for _ in 0..2 {
            self.process_input(MAX_BLOCK, &Transport::default(), Some((&silence, &silence)));
        }
        let running = Transport { tempo: 120.0, playing: true, quarters: 0.0, numerator: 4, denominator: 4, looped: 0.0 };
        let stopped = Transport { playing: false, ..running };
        for _ in 0..2 {
            self.process_input(256, &running, Some((&silence[..256], &silence[..256])));
        }
        for _ in 0..2 {
            self.process_input(256, &stopped, Some((&silence[..256], &silence[..256])));
        }
        if let Kind::Vst3(v) = &mut self.kind {
            if !was_dirty && let Ok(mut e) = v.edits.lock() {
                e.dirty = false;
            }
            v.clock = 0;
        }
    }

    /// Whether this is one of DECKARD's own plug-ins.
    pub fn is_native(&self) -> bool {
        matches!(self.kind, Kind::Native(_))
    }

    pub fn sample_rate(&self) -> f64 {
        each!(self, p => p.sample_rate())
    }

    /// Give the plug-in the state Maschine saved for it (a `PluginHost` chunk), and
    /// start processing.
    pub fn load_chunk(&mut self, chunk: &[u8]) -> Result<(), String> {
        #[cfg(target_os = "macos")]
        if let Kind::AudioUnit(p) = &mut self.kind {
            let r = p.load_chunk(chunk);
            p.chunk = chunk.to_vec();
            self.chunk_fp.store(held::fingerprint(chunk), Ordering::Relaxed);
            return r;
        }
        let state = state::unwrap_chunk(chunk, self.id.format)?;
        let r = self.set_state(&state);
        each!(mut self, p => p.chunk = chunk.to_vec());
        self.chunk_fp.store(held::fingerprint(chunk), Ordering::Relaxed);
        r
    }

    /// Set component (and controller) state, and start processing.
    pub fn set_state(&mut self, state: &State) -> Result<(), String> {
        each!(mut self, p => p.set_state(state))
    }

    /// A reader for a VST3's state that doesn't hold the instance (VST3 lets the UI
    /// thread read it while the plug-in processes): take it under the instance, read it
    /// after letting go. It reads the raw state: a modulated knob is saved at its
    /// modulated value, so only for a plug-in with none ([`Plugin::state`] otherwise).
    /// For a VST3 none of whose parameters is modulated now, a mark that moves when one
    /// starts to be: the same before and after a [`StateReader::read`], no modulated value
    /// can have been read as a knob's own. `None` otherwise.
    pub(crate) fn unmodulated_mark(&self) -> Option<u64> {
        match &self.kind {
            Kind::Vst3(v) if v.modded.is_empty() => Some(v.mod_starts),
            _ => None,
        }
    }

    pub fn state_reader(&self) -> Option<StateReader> {
        let Kind::Vst3(p) = &self.kind else { return None };
        if p.faulted.load(Ordering::Relaxed) {
            return None;
        }
        Some(StateReader {
            label: p.label.clone(),
            faulted: p.faulted.clone(),
            component: (*p.component).clone(),
            controller: if p.separate { p.controller.clone() } else { None },
            _ui: std::marker::PhantomData,
        })
    }

    /// The plug-in's current state.
    pub fn state(&mut self) -> State {
        each!(mut self, p => p.state())
    }

    /// The plug-in's current state, wrapped as Maschine saves it.
    pub fn save_chunk(&mut self) -> Vec<u8> {
        #[cfg(target_os = "macos")]
        if let Kind::AudioUnit(p) = &self.kind {
            return p.save_chunk();
        }
        state::wrap_chunk(&self.state(), self.id.format, &self.id.cid)
    }

    /// Record that `chunk` (from [`Plugin::save_chunk`]) is now what the project holds,
    /// so the instance isn't reloaded from it.
    pub fn mark_saved(&mut self, chunk: Vec<u8>) {
        self.chunk_fp.store(held::fingerprint(&chunk), Ordering::Relaxed);
        each!(mut self, p => p.chunk = chunk)
    }

    /// The Maschine chunk this instance was loaded from.
    pub fn chunk(&self) -> &[u8] {
        each!(self, p => &p.chunk)
    }

    /// The plug-in's parameters a host may show and change (automatable, not hidden,
    /// read-only, bypass or program change), in the controller's order.
    pub fn parameters(&self) -> Vec<ParamInfo> {
        self.parameter_list(true)
    }

    /// Every parameter of the plug-in, or (`automatable`) those [`Plugin::parameters`]
    /// lists.
    pub fn parameter_list(&self, automatable: bool) -> Vec<ParamInfo> {
        each!(self, p => p.parameter_list(automatable))
    }

    /// Whether the plug-in reports any automatable parameters (some VST3 plug-ins,
    /// such as Omnisphere, expose them only after a preset state is loaded).
    pub fn has_automatable_params(&self) -> bool {
        match &self.kind {
            Kind::Vst3(v) => v.has_automatable_params(),
            _ => true,
        }
    }

    /// The plug-in's own pages of parameters (DECKARD's plug-ins have them): a name,
    /// and up to eight knobs (parameter id, the section heading starting there).
    pub fn pages(&self) -> Vec<(String, Vec<(u32, String)>)> {
        match &self.kind {
            Kind::Native(n) => n.pages(),
            _ => Vec::new(),
        }
    }

    /// A parameter's value (normalized 0..1).
    pub fn param_value(&self, id: u32) -> f64 {
        each!(self, p => p.param_value(id))
    }

    /// A parameter's unmodulated knob value (normalized 0..1), even while modulated.
    pub fn knob_value(&self, id: u32) -> f64 {
        match &self.kind {
            Kind::Vst3(p) => p.knob_value(id),
            _ => self.param_value(id),
        }
    }

    /// How the plug-in shows value `v` of parameter `id`.
    pub fn param_text(&self, id: u32, v: f64) -> String {
        each!(self, p => p.param_text(id, v))
    }

    /// A knob's label as the plug-in's state has it now (DECKARD's Plaits names its
    /// knobs by engine), or `None` for its own.
    pub fn param_label(&self, id: u32) -> Option<String> {
        match &self.kind {
            Kind::Native(n) => n.param_label(id),
            _ => None,
        }
    }

    /// Change a parameter from the host (a knob): the controller shows it and the
    /// processor gets it at the next `process`. Counts as an edit of the state.
    pub fn set_param(&mut self, id: u32, v: f64) {
        each!(mut self, p => p.set_param(id, v))
    }

    /// Something was edited in the plug-in since `take_dirty` was last called.
    pub fn take_dirty(&self) -> bool {
        each!(self, p => p.take_dirty())
    }

    /// The last parameter touched in the plug-in's own editor since last asked (for Learn).
    pub fn take_touched(&self) -> Option<u32> {
        each!(self, p => p.take_touched())
    }

    /// Modulation (the audio thread): parameter `id` plays at `v` (normalized) from
    /// the next `process`, leaving the knob (the controller, the saved state) as it is.
    pub fn modulate(&mut self, id: u32, v: f64) {
        each!(mut self, p => p.modulate(id, v))
    }

    /// Modulation of parameter `id` ends: it plays at the knob's value again.
    pub fn unmodulate(&mut self, id: u32) {
        each!(mut self, p => p.unmodulate(id))
    }

    /// The value modulation gives parameter `id`, if it drives it.
    pub fn modulated(&self, id: u32) -> Option<f64> {
        each!(self, p => p.modulated(id))
    }

    /// Start a note at the next `process` (velocity 1..127).
    pub fn note_on(&mut self, pitch: i64, velocity: i64) {
        each!(mut self, p => p.note_on(pitch, velocity))
    }

    /// End a note at the next `process`.
    pub fn note_off(&mut self, pitch: i64) {
        each!(mut self, p => p.note_off(pitch))
    }

    /// End every sounding note, and let go of the sustain pedal and pitch bend.
    pub fn all_notes_off(&mut self) {
        each!(mut self, p => p.all_notes_off())
    }

    /// Whether the plug-in takes MIDI controller `number` (0..=127; 129 = pitch bend).
    pub fn takes_controller(&self, number: usize) -> bool {
        each!(self, p => p.takes_controller(number))
    }

    /// A MIDI control change (value 0..127), at the next `process`.
    pub fn control_change(&mut self, number: u8, value: u8) {
        each!(mut self, p => p.control_change(number, value))
    }

    /// Pitch bend (0..16383, 8192 = centre), at the next `process`.
    pub fn pitch_bend(&mut self, value: u16) {
        each!(mut self, p => p.pitch_bend(value))
    }

    /// Channel pressure (aftertouch, 0..127), at the next `process`.
    pub fn channel_pressure(&mut self, value: u8) {
        each!(mut self, p => p.channel_pressure(value))
    }

    /// Whether this plug-in has a side-chain audio input bus.
    pub fn has_sidechain(&self) -> bool {
        each!(self, p => p.has_sidechain())
    }

    /// Run the plug-in for `frames` frames (at most [`MAX_BLOCK`]); returns its main
    /// output (left, right).
    pub fn process(&mut self, frames: usize, transport: &Transport) -> (&[f32], &[f32]) {
        self.process_input(frames, transport, None)
    }

    /// [`Plugin::process`] with `input` (left, right) on the plug-in's main input: an
    /// effect.
    pub fn process_input(&mut self, frames: usize, transport: &Transport, input: Option<(&[f32], &[f32])>) -> (&[f32], &[f32]) {
        self.process_input_sc(frames, transport, input, None)
    }

    /// [`Plugin::process_input`] with `sidechain` (left, right) on the plug-in's
    /// side-chain input bus, when it has one.
    pub fn process_input_sc(
        &mut self,
        frames: usize,
        transport: &Transport,
        input: Option<(&[f32], &[f32])>,
        sidechain: Option<(&[f32], &[f32])>,
    ) -> (&[f32], &[f32]) {
        let out = each!(mut self, p => p.process_input_sc(frames, transport, input, sidechain));
        if let Some(tap) = &mut self.spectrum_tap {
            match input {
                Some(input) => tap.push(input, out),
                None => tap.push_output(out),
            }
        }
        if let Some(tap) = &mut self.tap {
            match input {
                Some(input) => tap.push(input, out),
                None => tap.push_output(out),
            }
        }
        out
    }

    /// Attach a tap prepared off the audio thread.
    pub fn set_spectrum_tap(&mut self, tap: spectrum::Tap) {
        self.spectrum_tap = Some(tap);
    }

    /// Copy its main input and output to `tap` as it plays (any kind of plug-in), or stop
    /// with `None`. Make the tap off the audio thread ([`tap::channel`]); its reader
    /// going away stops it as well.
    pub fn set_tap(&mut self, tap: Option<tap::Tap>) {
        self.tap = tap;
    }

    /// A way to read and change a VST3's or an Audio Unit's parameters without holding
    /// the instance (so the audio thread never waits on the UI): VST3 controllers run on
    /// the UI thread alongside processing, and an AU's parameters are made for this. Use
    /// it on the thread that made the plug-in.
    /// None for DECKARD's own plug-ins (reading those under the lock is instant).
    pub fn params(&self) -> Option<Params> {
        match &self.kind {
            Kind::Vst3(p) => {
                Some(Params(ParamsOf::Vst3 { controller: p.controller.clone()?, edits: p.edits.clone(), bases: p.knob_bases.clone() }))
            }
            Kind::Native(_) => None,
            #[cfg(target_os = "macos")]
            Kind::AudioUnit(p) => Some(Params(ParamsOf::AudioUnit(p.shared().clone()))),
        }
    }

    /// The VST3 edit controller (none for DECKARD's own plug-ins).
    pub fn controller(&self) -> Option<&ComPtr<IEditController>> {
        match &self.kind {
            Kind::Vst3(p) => p.controller.as_ref(),
            _ => None,
        }
    }

    /// Output bus `bus` (left, right) of the last `process` call of `frames` frames.
    pub fn output_bus(&self, bus: usize, frames: usize) -> Option<(&[f32], &[f32])> {
        each!(self, p => p.output_bus(bus, frames))
    }

    /// How many stereo-capable output buses (1 or 2 channels) the plug-in has, bus 0
    /// included; 0 for one with no output.
    pub fn output_count(&self) -> usize {
        each!(self, p => p.output_count())
    }

    /// The plug-in's name for output bus `bus`, else "Out N".
    pub fn output_name(&self, bus: usize) -> String {
        each!(self, p => p.output_name(bus)).filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("Out {}", bus + 1))
    }

    /// CV signal `signal` of the last `process`, as (output channel, values).
    pub fn cv(&self, signal: usize, frames: usize) -> Option<(usize, &[f32])> {
        match &self.kind {
            Kind::Native(p) => p.cv(signal, frames),
            _ => None,
        }
    }

    /// Audio coming back from outside, for a plug-in that listens to it.
    pub fn input(&mut self, left: &[f32], right: &[f32]) {
        if let Kind::Native(p) = &mut self.kind {
            p.input(left, right);
        }
    }

    /// The input the plug-in wants to hear.
    pub fn input_source(&self) -> Option<native::InputSource> {
        match &self.kind {
            Kind::Native(p) => p.input_source(),
            _ => None,
        }
    }

    /// The next thing a native plug-in asks the app to do.
    pub fn take_request(&mut self) -> Option<native::Request> {
        match &mut self.kind {
            Kind::Native(p) => p.take_request(),
            _ => None,
        }
    }

    /// What a Looper shows; `None` for anything else.
    pub fn looper(&self) -> Option<native::LooperView> {
        match &self.kind {
            Kind::Native(p) => p.looper(),
            _ => None,
        }
    }

    /// A Looper's loop for drawing: its lowest and highest in each of `columns`.
    pub fn loop_peaks(&self, columns: usize, out: &mut Vec<(f32, f32)>) {
        if let Kind::Native(p) = &self.kind {
            p.loop_peaks(columns, out);
        }
    }

    /// A Looper's loop from frame `at` into `out`; how many frames there were.
    pub fn loop_copy(&self, at: usize, out: &mut [[f32; 2]]) -> usize {
        match &self.kind {
            Kind::Native(p) => p.loop_copy(at, out),
            _ => 0,
        }
    }

    /// Give a Looper its loop back: `frames` at `rate`.
    pub fn loop_load(&mut self, frames: &[[f32; 2]], rate: u32) {
        if let Kind::Native(p) = &mut self.kind {
            p.loop_load(frames, rate);
        }
    }

    /// The file a Looper's loop is kept in (empty: none yet).
    pub fn loop_file(&self) -> String {
        match &self.kind {
            Kind::Native(p) => p.loop_file(),
            _ => String::new(),
        }
    }

    /// Name the file a Looper's loop is kept in.
    pub fn set_loop_file(&mut self, name: &str) {
        if let Kind::Native(p) = &mut self.kind {
            p.set_loop_file(name);
        }
    }

    /// Tell a native plug-in the audio device's input and output latency, in frames.
    pub fn latency(&mut self, frames: usize) {
        if let Kind::Native(p) = &mut self.kind {
            p.latency(frames);
        }
    }

    /// What a tuner screen shows.
    pub fn readout(&self) -> Option<native::Readout> {
        match &self.kind {
            Kind::Native(p) => p.readout(),
            _ => None,
        }
    }

    /// A synth's preview for its scope: the waveform's columns and the note's envelope;
    /// `None` for a plug-in without one, and until the preview of the current knob
    /// values is rendered ([`Self::preview_job`]). It never renders.
    pub fn scope(&self, columns: usize) -> Option<native::Scope> {
        match &self.kind {
            Kind::Native(p) => p.scope(columns),
            _ => None,
        }
    }

    /// What to render for the scope when the knobs moved since the last preview: render
    /// it with this plug-in unlocked (the audio thread waits on its lock), then
    /// [`Self::set_preview`].
    pub fn preview_job(&self) -> Option<native::PreviewJob> {
        match &self.kind {
            Kind::Native(p) => p.preview_job(),
            _ => None,
        }
    }

    /// Keep a rendered preview, if the knobs are still where its job found them.
    pub fn set_preview(&mut self, rendered: native::Preview) -> bool {
        match &mut self.kind {
            Kind::Native(p) => p.set_preview(rendered),
            _ => false,
        }
    }

    /// Whether the plug-in's state changed by itself (a finished Tune) and is to be
    /// stored, without taking the news (as [`Plugin::take_dirty`] does).
    pub fn changed_by_itself(&self) -> bool {
        match &self.kind {
            Kind::Native(p) => p.changed(),
            _ => false,
        }
    }

    /// The VST3 component (to query buses and the like); none for DECKARD's own.
    pub fn component(&self) -> Option<&ComPtr<IComponent>> {
        match &self.kind {
            Kind::Vst3(p) if !p.faulted.load(Ordering::Relaxed) => Some(&p.component),
            _ => None,
        }
    }
}

fn ok(r: tresult, what: &str) -> Result<(), String> {
    if r == kResultOk { Ok(()) } else { Err(format!("{what} failed ({r})")) }
}

impl Vst3 {
    fn new(module: &Arc<Module>, id: &PluginId, name: &str, sample_rate: f64) -> Result<Vst3, String> {
        let host = ComWrapper::new(HostApp);
        let host_ptr = host.as_com_ref::<IHostApplication>().unwrap().as_ptr() as *mut FUnknown;
        let mut obj = std::ptr::null_mut();
        // (As its factory knows it: the id may have come from another system.)
        let cid = module.class_id(&id.cid).unwrap_or(id.cid);
        let created = seh::guard(name, "createInstance", || unsafe {
            module.factory.createInstance(cid.as_ptr() as FIDString, IComponent::IID.as_ptr() as FIDString, &mut obj)
        })?;
        ok(created, "creating the plug-in")?;
        let component = unsafe { ComPtr::from_raw(obj as *mut IComponent) }.ok_or("the plug-in has no component")?;
        let inited = match seh::guard(name, "initialize", || unsafe { component.initialize(host_ptr) }) {
            Ok(r) => r,
            Err(e) => {
                std::mem::forget(component);
                return Err(e);
            }
        };
        ok(inited, "initializing the plug-in")?;
        let processor = component.cast::<IAudioProcessor>().ok_or("the plug-in has no audio processor")?;

        // The edit controller: the component itself, or a separate class.
        let mut controller = component.cast::<IEditController>();
        let mut separate = false;
        if controller.is_none() {
            let mut ccid: TUID = [0; 16];
            if unsafe { component.getControllerClassId(&mut ccid) } == kResultOk {
                let mut obj = std::ptr::null_mut();
                let r = unsafe {
                    module.factory.createInstance(ccid.as_ptr() as FIDString, IEditController::IID.as_ptr() as FIDString, &mut obj)
                };
                if r == kResultOk
                    && let Some(c) = unsafe { ComPtr::from_raw(obj as *mut IEditController) }
                    && unsafe { c.initialize(host_ptr) } == kResultOk
                {
                    controller = Some(c);
                    separate = true;
                }
            }
        }
        let mut connection = None;
        if separate
            && let Some(c) = &controller
            && let (Some(a), Some(b)) = (component.cast::<IConnectionPoint>(), c.cast::<IConnectionPoint>())
        {
            unsafe {
                a.connect(b.as_ptr());
                b.connect(a.as_ptr());
            }
            connection = Some((a, b));
        }
        let edits = Arc::new(Mutex::new(Edits::default()));
        let handler = ComWrapper::new(ComponentHandler { edits: edits.clone() });
        if let Some(c) = &controller {
            unsafe { c.setComponentHandler(handler.as_com_ref::<IComponentHandler>().unwrap().as_ptr()) };
        }

        // Buses: every audio bus on, and the first event input.
        let (audio, event) = (MediaTypes_::kAudio as MediaType, MediaTypes_::kEvent as MediaType);
        let (input, output) = (BusDirections_::kInput as BusDirection, BusDirections_::kOutput as BusDirection);
        let buses = |dir| {
            (0..unsafe { component.getBusCount(audio, dir) })
                .map(|i| {
                    let mut info: BusInfo = unsafe { std::mem::zeroed() };
                    unsafe {
                        component.getBusInfo(audio, dir, i, &mut info);
                        component.activateBus(audio, dir, i, 1);
                    }
                    (string128(&info.name), vec![vec![0f32; MAX_BLOCK]; info.channelCount.max(0) as usize])
                })
                .unzip::<_, _, Vec<_>, Vec<_>>()
        };
        let (_, inputs) = buses(input);
        let (output_names, outputs) = buses(output);
        if unsafe { component.getBusCount(event, input) } > 0 {
            unsafe { component.activateBus(event, input, 0, 1) };
        }
        let mut setup = ProcessSetup {
            processMode: ProcessModes_::kRealtime as i32,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            maxSamplesPerBlock: MAX_BLOCK as i32,
            sampleRate: sample_rate,
        };
        let setup_res = seh::guard(name, "setupProcessing", || unsafe { processor.setupProcessing(&mut setup) })?;
        ok(setup_res, "setting up processing")?;

        let mut midi_map = [None; 130];
        if let Some(m) = controller.as_ref().and_then(|c| c.cast::<IMidiMapping>()) {
            let _ = seh::guard(name, "getMidiControllerAssignment", || {
                for (cc, slot) in midi_map.iter_mut().enumerate() {
                    let mut id: ParamID = 0;
                    if unsafe { m.getMidiControllerAssignment(0, 0, cc as CtrlNumber, &mut id) } == kResultOk {
                        *slot = Some(id);
                    }
                }
            });
        }
        let mut p = Vst3 {
            label: name.to_string(),
            faulted: Arc::new(AtomicBool::new(false)),
            component: std::mem::ManuallyDrop::new(component),
            processor: std::mem::ManuallyDrop::new(processor),
            controller,
            separate,
            connection,
            _host: host,
            _module: module.clone(),
            _handler: handler,
            edits,
            events: ComWrapper::new(EventList::default()),
            params_in: ComWrapper::new(ParameterChanges::default()),
            modded: Vec::with_capacity(MODDED),
            mod_starts: 0,
            knob_bases: Arc::new(KnobBases::default()),
            params_out: ComWrapper::new(ParameterChanges::default()),
            inputs,
            outputs,
            output_names,
            in_ptrs: Vec::new(),
            out_ptrs: Vec::new(),
            in_buses: Vec::new(),
            out_buses: Vec::new(),
            sample_rate,
            clock: 0,
            held: [false; 128],
            midi_map,
            moved: [false; 130],
            active: false,
            chunk: Vec::new(),
        };
        // The buffers never move after this, so the pointers stay valid.
        p.in_ptrs = p.inputs.iter_mut().map(|b| b.iter_mut().map(|c| c.as_mut_ptr()).collect()).collect();
        p.out_ptrs = p.outputs.iter_mut().map(|b| b.iter_mut().map(|c| c.as_mut_ptr()).collect()).collect();
        let bus = |p: &mut Vec<*mut f32>| AudioBusBuffers {
            numChannels: p.len() as i32,
            silenceFlags: 0,
            __field0: AudioBusBuffers__type0 { channelBuffers32: p.as_mut_ptr() },
        };
        p.in_buses = p.in_ptrs.iter_mut().map(bus).collect();
        p.out_buses = p.out_ptrs.iter_mut().map(bus).collect();
        Ok(p)
    }

    fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    fn set_active(&mut self, on: bool) {
        if self.active == on || self.faulted.load(Ordering::Relaxed) {
            return;
        }
        let component = &*self.component;
        let processor = &*self.processor;
        let r = seh::guard(&self.label, if on { "setActive(1)" } else { "setActive(0)" }, || unsafe {
            if on {
                component.setActive(1);
                processor.setProcessing(1);
            } else {
                processor.setProcessing(0);
                component.setActive(0);
            }
        });
        if r.is_err() {
            self.faulted.store(true, Ordering::Relaxed);
            self.active = false;
            return;
        }
        self.active = on;
    }

    fn set_state(&mut self, state: &State) -> Result<(), String> {
        if self.faulted.load(Ordering::Relaxed) {
            return Err("plug-in instance is quarantined after a prior fault".into());
        }
        self.set_active(false);
        if self.faulted.load(Ordering::Relaxed) {
            return Err("plug-in faulted while deactivating before setState".into());
        }
        let mut result = Ok(());
        if !state.component.is_empty() {
            let s = Stream::new(state.component.clone());
            let stream_ptr = s.as_com_ref::<IBStream>().unwrap().as_ptr();
            let comp = &*self.component;
            let r = match seh::guard(&self.label, "IComponent::setState", || unsafe { comp.setState(stream_ptr) }) {
                Ok(r) => r,
                Err(e) => {
                    self.faulted.store(true, Ordering::Relaxed);
                    return Err(e);
                }
            };
            result = ok(r, "restoring the plug-in's state");
            if let Some(c) = &self.controller {
                let s = Stream::new(state.component.clone());
                let stream_ptr = s.as_com_ref::<IBStream>().unwrap().as_ptr();
                if let Err(e) = seh::guard(&self.label, "IEditController::setComponentState", || unsafe {
                    c.setComponentState(stream_ptr);
                }) {
                    self.faulted.store(true, Ordering::Relaxed);
                    return Err(e);
                }
            }
        }
        if !state.controller.is_empty()
            && let Some(c) = &self.controller
        {
            let s = Stream::new(state.controller.clone());
            let stream_ptr = s.as_com_ref::<IBStream>().unwrap().as_ptr();
            if let Err(e) = seh::guard(&self.label, "IEditController::setState", || unsafe {
                c.setState(stream_ptr);
            }) {
                self.faulted.store(true, Ordering::Relaxed);
                return Err(e);
            }
        }
        self.held = [false; 128];
        self.set_active(true);
        // Restoring saved state is not an edit in the plug-in's UI (some VST3 controllers
        // call `restartComponent` or `performEdit` inside `setComponentState`/`setState`).
        if let Ok(mut e) = self.edits.lock() {
            e.dirty = false;
            e.touched = None;
        }
        result
    }

    /// The state, with each parameter modulation drives at its knob's value: the
    /// processor gets those for the moment it's asked (BUGS #16).
    fn state(&mut self) -> State {
        let modded = self.modded.clone();
        if !modded.is_empty() {
            for &(id, _, knob) in &modded {
                self.params_in.add(id, knob);
            }
            self.flush_params();
        }
        let state = self.read_state();
        if !modded.is_empty() {
            for &(id, v, _) in &modded {
                self.params_in.add(id, v);
            }
            self.flush_params();
        }
        state
    }

    /// Hand the processor the parameter changes waiting, at once: a process call of no
    /// frames, as VST3 allows for this (no notes go with it).
    fn flush_params(&mut self) {
        if !self.active || self.faulted.load(Ordering::Relaxed) || self.outputs.first().is_none_or(|b| b.is_empty()) {
            return;
        }
        let mut data = ProcessData {
            processMode: ProcessModes_::kRealtime as i32,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            numSamples: 0,
            numInputs: self.in_buses.len() as i32,
            numOutputs: self.out_buses.len() as i32,
            inputs: if self.in_buses.is_empty() { std::ptr::null_mut() } else { self.in_buses.as_mut_ptr() },
            outputs: self.out_buses.as_mut_ptr(),
            inputParameterChanges: self.params_in.as_com_ref::<IParameterChanges>().unwrap().as_ptr(),
            outputParameterChanges: self.params_out.as_com_ref::<IParameterChanges>().unwrap().as_ptr(),
            inputEvents: std::ptr::null_mut(),
            outputEvents: std::ptr::null_mut(),
            processContext: std::ptr::null_mut(),
        };
        let proc = &*self.processor;
        let data_ptr = &mut data as *mut ProcessData;
        if seh::guard(&self.label, "IAudioProcessor::process(0)", || unsafe { proc.process(data_ptr) }).is_err() {
            self.faulted.store(true, Ordering::Relaxed);
            self.active = false;
        }
        self.params_in.clear();
        self.params_out.clear();
    }

    fn read_state(&self) -> State {
        if self.faulted.load(Ordering::Relaxed) {
            return State { component: Vec::new(), controller: Vec::new() };
        }
        let s = Stream::new(Vec::new());
        let stream_ptr = s.as_com_ref::<IBStream>().unwrap().as_ptr();
        let comp = &*self.component;
        if seh::guard(&self.label, "IComponent::getState", || unsafe { comp.getState(stream_ptr) }).is_err() {
            self.faulted.store(true, Ordering::Relaxed);
            return State { component: Vec::new(), controller: Vec::new() };
        }
        let component = s.take();
        let controller = match &self.controller {
            Some(c) if self.separate => {
                let s = Stream::new(Vec::new());
                let stream_ptr = s.as_com_ref::<IBStream>().unwrap().as_ptr();
                if seh::guard(&self.label, "IEditController::getState", || unsafe { c.getState(stream_ptr) }).is_err() {
                    self.faulted.store(true, Ordering::Relaxed);
                    Vec::new()
                } else {
                    s.take()
                }
            }
            _ => Vec::new(),
        };
        State { component, controller }
    }

    /// Every parameter of the plug-in, or (`automatable`) those [`Plugin::parameters`]
    /// lists.
    pub fn parameter_list(&self, automatable: bool) -> Vec<ParamInfo> {
        self.controller.as_ref().map_or_else(Vec::new, |c| vst3_parameter_list(c, automatable))
    }

    /// Whether the plug-in reports any `kCanAutomate` parameter.
    pub fn has_automatable_params(&self) -> bool {
        self.controller.as_ref().is_some_and(vst3_has_automatable_params)
    }

    /// A parameter's value (normalized 0..1).
    pub fn param_value(&self, id: u32) -> f64 {
        self.controller.as_ref().map_or(0.0, |c| unsafe { c.getParamNormalized(id) })
    }

    /// How the plug-in shows value `v` of parameter `id`.
    pub fn param_text(&self, id: u32, v: f64) -> String {
        let Some(c) = &self.controller else { return String::new() };
        let mut s: String128 = [0; 128];
        if unsafe { c.getParamStringByValue(id, v, &mut s) } == kResultOk { string128(&s) } else { format!("{:.0} %", v * 100.0) }
    }

    /// Change a parameter from the host (a knob): the controller shows it and the
    /// processor gets it at the next `process`. Counts as an edit of the state.
    pub fn set_param(&mut self, id: u32, v: f64) {
        let v = v.clamp(0.0, 1.0);
        if let Some(m) = self.modded.iter_mut().find(|m| m.0 == id) {
            m.2 = v;
            self.knob_bases.set(id, v);
        }
        if let Some(c) = &self.controller {
            unsafe { c.setParamNormalized(id, v) };
        }
        if let Ok(mut e) = self.edits.lock() {
            e.pending.push((id, v));
            e.dirty = true;
        }
    }

    /// Something was edited in the plug-in since `take_dirty` was last called.
    pub fn take_dirty(&self) -> bool {
        self.edits.lock().map(|mut e| std::mem::take(&mut e.dirty)).unwrap_or(false)
    }

    /// The last parameter touched in the plug-in's own editor since last asked.
    pub fn take_touched(&self) -> Option<u32> {
        self.edits.lock().ok().and_then(|mut e| e.touched.take())
    }

    fn event(&self, r#type: Event_::EventTypes, data: Event__type0) {
        let e = Event {
            busIndex: 0,
            sampleOffset: 0,
            ppqPosition: 0.0,
            flags: Event_::EventFlags_::kIsLive as u16,
            r#type: r#type as u16,
            __field0: data,
        };
        self.events.events.borrow_mut().push(e);
    }

    /// Start a note at the next `process` (velocity 1..127).
    pub fn note_on(&mut self, pitch: i64, velocity: i64) {
        let pitch = pitch.clamp(0, 127);
        if self.held[pitch as usize] {
            self.note_off(pitch);
        }
        self.held[pitch as usize] = true;
        let on = NoteOnEvent {
            channel: 0,
            pitch: pitch as i16,
            tuning: 0.0,
            velocity: velocity.clamp(1, 127) as f32 / 127.0,
            length: 0,
            noteId: -1,
        };
        self.event(Event_::EventTypes_::kNoteOnEvent, Event__type0 { noteOn: on });
    }

    /// End a note at the next `process`.
    pub fn note_off(&mut self, pitch: i64) {
        let pitch = pitch.clamp(0, 127);
        if !std::mem::take(&mut self.held[pitch as usize]) {
            return;
        }
        let off = NoteOffEvent { channel: 0, pitch: pitch as i16, velocity: 0.0, noteId: -1, tuning: 0.0 };
        self.event(Event_::EventTypes_::kNoteOffEvent, Event__type0 { noteOff: off });
    }

    /// End every sounding note, and let go of the sustain pedal and pitch bend.
    pub fn all_notes_off(&mut self) {
        for p in 0..128 {
            self.note_off(p);
        }
        if self.moved[64] {
            self.control_change(64, 0);
        }
        if self.moved[128] {
            self.channel_pressure(0);
        }
        if self.moved[129] {
            self.pitch_bend(8192);
        }
    }

    /// Whether the plug-in takes MIDI controller `number` (0..=127; 128 = channel
    /// pressure, 129 = pitch bend).
    pub fn takes_controller(&self, number: usize) -> bool {
        self.midi_map.get(number).is_some_and(Option::is_some)
    }

    fn modulate(&mut self, id: u32, v: f64) {
        let v = v.clamp(0.0, 1.0);
        self.params_in.add(id, v);
        if let Some(m) = self.modded.iter_mut().find(|m| m.0 == id) {
            m.1 = v;
        } else if self.modded.len() < MODDED {
            // The knob's value, kept: a plug-in whose processor and controller are one
            // shows the modulation as its value.
            let knob = self.param_value(id);
            self.modded.push((id, v, knob));
            self.mod_starts += 1;
            self.knob_bases.set(id, knob);
        }
    }

    fn unmodulate(&mut self, id: u32) {
        let Some(i) = self.modded.iter().position(|m| m.0 == id) else { return };
        let (_, _, knob) = self.modded.remove(i);
        self.knob_bases.remove(id);
        self.params_in.add(id, knob);
        if let Some(c) = &self.controller {
            unsafe { c.setParamNormalized(id, knob) };
        }
    }

    fn modulated(&self, id: u32) -> Option<f64> {
        self.modded.iter().find(|m| m.0 == id).map(|m| m.1)
    }

    fn knob_value(&self, id: u32) -> f64 {
        // A UI edit is already the knob base, even before the next audio block
        // consumes it (or while playback is stopped).
        // Also read on the audio thread by additive routes: never wait for the UI.
        if let Ok(edits) = self.edits.try_lock()
            && let Some((_, value)) = edits.pending.iter().rev().find(|(param, _)| *param == id)
        {
            return *value;
        }
        self.modded.iter().find(|m| m.0 == id).map_or_else(|| self.param_value(id), |m| m.2)
    }

    /// A MIDI control change (value 0..127), at the next `process`.
    pub fn control_change(&mut self, number: u8, value: u8) {
        let n = number.min(127) as usize;
        if let Some(id) = self.midi_map[n] {
            self.params_in.add(id, value.min(127) as f64 / 127.0);
            self.moved[n] = value != 0;
        }
    }

    /// Pitch bend (0..16383, 8192 = centre), at the next `process`.
    pub fn pitch_bend(&mut self, value: u16) {
        if let Some(id) = self.midi_map[129] {
            self.params_in.add(id, value.min(16383) as f64 / 16383.0);
            self.moved[129] = value != 8192;
        }
    }

    /// Channel pressure (0..127), at the next `process`: VST3 has it as controller
    /// `kAfterTouch` (128), a parameter the plug-in's MIDI mapping names.
    pub fn channel_pressure(&mut self, value: u8) {
        if let Some(id) = self.midi_map[128] {
            self.params_in.add(id, value.min(127) as f64 / 127.0);
            self.moved[128] = value != 0;
        }
    }

    /// Whether the plug-in has a second audio input bus (its side-chain input).
    pub fn has_sidechain(&self) -> bool {
        self.inputs.get(1).is_some_and(|b| !b.is_empty())
    }

    /// [`Plugin::process`] with `input` (left, right) on the plug-in's main input and
    /// `sidechain` on the second audio input bus.
    pub fn process_input_sc(
        &mut self,
        frames: usize,
        transport: &Transport,
        input: Option<(&[f32], &[f32])>,
        sidechain: Option<(&[f32], &[f32])>,
    ) -> (&[f32], &[f32]) {
        let frames = frames.min(MAX_BLOCK);
        if !self.active || self.faulted.load(Ordering::Relaxed) || frames == 0 || self.outputs.first().is_none_or(|b| b.is_empty()) {
            self.events.events.borrow_mut().clear();
            return (&[], &[]);
        }
        // Edits from the plug-in's editor go to the processor too.
        // (Not those modulation drives: it holds them until it lets go.)
        if let Ok(mut e) = self.edits.try_lock() {
            for (id, v) in e.pending.drain(..) {
                match self.modded.iter_mut().find(|m| m.0 == id) {
                    Some(m) => {
                        m.2 = v;
                        self.knob_bases.set(id, v);
                    }
                    None => self.params_in.add(id, v),
                }
            }
        }
        for ch in self.inputs.iter_mut().flatten() {
            ch[..frames].fill(0.0);
        }
        for b in &mut self.in_buses {
            b.silenceFlags = u64::MAX;
        }
        for (bus, src) in [(0usize, input), (1usize, sidechain)] {
            if let Some((l, r)) = src
                && let Some(target) = self.inputs.get_mut(bus)
            {
                let n = frames.min(l.len()).min(r.len());
                match target.len() {
                    0 => {}
                    1 => {
                        for (o, (a, b)) in target[0][..n].iter_mut().zip(l.iter().zip(r)) {
                            *o = (a + b) * 0.5;
                        }
                    }
                    _ => {
                        target[0][..n].copy_from_slice(&l[..n]);
                        target[1][..n].copy_from_slice(&r[..n]);
                    }
                }
                if let Some(b) = self.in_buses.get_mut(bus) {
                    b.silenceFlags = 0;
                }
            }
        }
        for b in &mut self.out_buses {
            b.silenceFlags = 0;
        }
        let mut ctx: ProcessContext = unsafe { std::mem::zeroed() };
        {
            use ProcessContext_::StatesAndFlags_::*;
            // C enum constants: u32 on macOS, i32 on Windows.
            #[allow(clippy::unnecessary_cast)]
            let flags = (kTempoValid
                | kTimeSigValid
                | kProjectTimeMusicValid
                | kBarPositionValid
                | kContTimeValid
                | if transport.playing { kPlaying } else { 0 }) as u32;
            ctx.state = flags;
        }
        let tempo = if transport.tempo > 0.0 { transport.tempo } else { 120.0 };
        let (numerator, denominator) = (transport.numerator.max(1), transport.denominator.max(1));
        let song = transport.song().max(0.0);
        let bar = f64::from(numerator) * 4.0 / f64::from(denominator);
        ctx.sampleRate = self.sample_rate;
        // The song's place in samples and in quarters agree, and where its bar started.
        ctx.projectTimeSamples = (song * 60.0 / tempo * self.sample_rate).round() as i64;
        ctx.continousTimeSamples = self.clock;
        ctx.projectTimeMusic = song;
        ctx.barPositionMusic = (song / bar + 1e-9).floor() * bar;
        ctx.tempo = tempo;
        ctx.timeSigNumerator = numerator;
        ctx.timeSigDenominator = denominator;
        let mut data = ProcessData {
            processMode: ProcessModes_::kRealtime as i32,
            symbolicSampleSize: SymbolicSampleSizes_::kSample32 as i32,
            numSamples: frames as i32,
            numInputs: self.in_buses.len() as i32,
            numOutputs: self.out_buses.len() as i32,
            inputs: if self.in_buses.is_empty() { std::ptr::null_mut() } else { self.in_buses.as_mut_ptr() },
            outputs: self.out_buses.as_mut_ptr(),
            inputParameterChanges: self.params_in.as_com_ref::<IParameterChanges>().unwrap().as_ptr(),
            outputParameterChanges: self.params_out.as_com_ref::<IParameterChanges>().unwrap().as_ptr(),
            inputEvents: self.events.as_com_ref::<IEventList>().unwrap().as_ptr(),
            outputEvents: std::ptr::null_mut(),
            processContext: &mut ctx,
        };
        let proc = &*self.processor;
        let data_ptr = &mut data as *mut ProcessData;
        if seh::guard(&self.label, "IAudioProcessor::process", || unsafe { proc.process(data_ptr) }).is_err() {
            self.faulted.store(true, Ordering::Relaxed);
            self.active = false;
            self.events.events.borrow_mut().clear();
            self.params_in.clear();
            self.params_out.clear();
            for bus in &mut self.outputs {
                for ch in bus {
                    ch[..frames].fill(0.0);
                }
            }
            return (&[], &[]);
        }
        self.events.events.borrow_mut().clear();
        self.params_in.clear();
        // Parameter changes the processor reports go to the controller (its editor).
        if self.separate
            && let Some(c) = &self.controller
        {
            for (id, v) in self.params_out.last_values() {
                unsafe { c.setParamNormalized(id, v) };
            }
        }
        self.params_out.clear();
        self.clock += frames as i64;
        let main = &self.outputs[0];
        let left = &main[0][..frames];
        let right = &main[main.len().min(2) - 1][..frames];
        (left, right)
    }

    /// Output bus `bus` (left, right) of the last `process` call of `frames` frames.
    pub fn output_bus(&self, bus: usize, frames: usize) -> Option<(&[f32], &[f32])> {
        let b = self.outputs.get(bus).filter(|b| !b.is_empty())?;
        let n = frames.min(MAX_BLOCK);
        Some((&b[0][..n], &b[b.len().min(2) - 1][..n]))
    }

    /// Buses up to the last one of 1 or 2 channels (the ones `output_bus` returns).
    fn output_count(&self) -> usize {
        self.outputs.iter().rposition(|b| (1..=2).contains(&b.len())).map_or(0, |i| i + 1)
    }

    fn output_name(&self, bus: usize) -> Option<String> {
        self.output_names.get(bus).cloned()
    }
}

impl Drop for Vst3 {
    fn drop(&mut self) {
        if self.faulted.load(Ordering::Relaxed) {
            // Never call terminate() or Release() on a C++ instance that faulted.
            std::mem::forget(self.connection.take());
            std::mem::forget(self.controller.take());
            return;
        }
        self.set_active(false);
        if self.faulted.load(Ordering::Relaxed) {
            std::mem::forget(self.connection.take());
            std::mem::forget(self.controller.take());
            return;
        }
        let label = self.label.clone();
        let conn = self.connection.take();
        let ctrl = self.controller.take();
        let separate = self.separate;
        let comp = &*self.component;
        let tore_down = seh::guard(&label, "terminate", || unsafe {
            if let Some((a, b)) = &conn {
                a.disconnect(b.as_ptr());
                b.disconnect(a.as_ptr());
            }
            if let Some(c) = &ctrl {
                c.setComponentHandler(std::ptr::null_mut());
                if separate {
                    c.terminate();
                }
            }
            comp.terminate();
        })
        .is_ok();
        if !tore_down {
            self.faulted.store(true, Ordering::Relaxed);
            std::mem::forget(conn);
            std::mem::forget(ctrl);
            return;
        }
        let _ = seh::guard(&label, "Release", || unsafe {
            drop(conn);
            drop(ctrl);
            std::mem::ManuallyDrop::drop(&mut self.processor);
            std::mem::ManuallyDrop::drop(&mut self.component);
        });
    }
}

/// A VST3's state, read without its instance ([`Plugin::state_reader`]). Main thread
/// only (not `Send`).
pub struct StateReader {
    label: String,
    faulted: Arc<AtomicBool>,
    component: ComPtr<IComponent>,
    controller: Option<ComPtr<IEditController>>,
    _ui: std::marker::PhantomData<std::rc::Rc<()>>,
}

impl StateReader {
    pub fn read(&self) -> State {
        if self.faulted.load(Ordering::Relaxed) {
            return State { component: Vec::new(), controller: Vec::new() };
        }
        let s = Stream::new(Vec::new());
        let stream_ptr = s.as_com_ref::<IBStream>().unwrap().as_ptr();
        let comp = &self.component;
        if seh::guard(&self.label, "IComponent::getState", || unsafe { comp.getState(stream_ptr) }).is_err() {
            self.faulted.store(true, Ordering::Relaxed);
            return State { component: Vec::new(), controller: Vec::new() };
        }
        let component = s.take();
        let controller = match &self.controller {
            Some(c) => {
                let s = Stream::new(Vec::new());
                let stream_ptr = s.as_com_ref::<IBStream>().unwrap().as_ptr();
                if seh::guard(&self.label, "IEditController::getState", || unsafe { c.getState(stream_ptr) }).is_err() {
                    self.faulted.store(true, Ordering::Relaxed);
                    Vec::new()
                } else {
                    s.take()
                }
            }
            None => Vec::new(),
        };
        State { component, controller }
    }
}

/// A plug-in's parameters, reached without holding the instance: a VST3's through its
/// controller (see [`Plugin::params`]).
#[derive(Clone)]
pub struct Params(ParamsOf);

#[derive(Clone)]
enum ParamsOf {
    Vst3 {
        controller: ComPtr<IEditController>,
        edits: Arc<Mutex<Edits>>,
        bases: Arc<KnobBases>,
    },
    #[cfg(target_os = "macos")]
    AudioUnit(Arc<au::Shared>),
}

impl Params {
    /// The VST3 edit controller, when this handle is for a VST3.
    pub fn controller(&self) -> Option<ComPtr<IEditController>> {
        match &self.0 {
            ParamsOf::Vst3 { controller, .. } => Some(controller.clone()),
            #[cfg(target_os = "macos")]
            ParamsOf::AudioUnit(_) => None,
        }
    }

    /// Whether a VST3's state was marked dirty since `take_dirty`, without locking the
    /// audio instance (`None` for Audio Units, whose dirty flag lives on the instance).
    pub fn is_dirty(&self) -> Option<bool> {
        match &self.0 {
            ParamsOf::Vst3 { edits, .. } => Some(edits.lock().is_ok_and(|e| e.dirty)),
            #[cfg(target_os = "macos")]
            ParamsOf::AudioUnit(_) => None,
        }
    }

    /// List parameters through the VST3 controller without locking the audio instance
    /// (`None` for Audio Units, whose list lives on the instance).
    pub fn parameter_list(&self, automatable: bool) -> Option<Vec<ParamInfo>> {
        match &self.0 {
            ParamsOf::Vst3 { controller, .. } => Some(vst3_parameter_list(controller, automatable)),
            #[cfg(target_os = "macos")]
            ParamsOf::AudioUnit(_) => None,
        }
    }

    /// Automatable parameters via the controller (see [`Params::parameter_list`]).
    pub fn parameters(&self) -> Option<Vec<ParamInfo>> {
        self.parameter_list(true)
    }
    /// A parameter's value (normalized 0..1).
    pub fn value(&self, id: u32) -> f64 {
        match &self.0 {
            ParamsOf::Vst3 { controller, bases, .. } => bases.get(id).unwrap_or_else(|| unsafe { controller.getParamNormalized(id) }),
            #[cfg(target_os = "macos")]
            ParamsOf::AudioUnit(a) => a.value(id),
        }
    }

    /// How the plug-in shows value `v` of parameter `id`.
    pub fn text(&self, id: u32, v: f64) -> String {
        match &self.0 {
            ParamsOf::Vst3 { controller, .. } => {
                let mut s: String128 = [0; 128];
                if unsafe { controller.getParamStringByValue(id, v, &mut s) } == kResultOk {
                    string128(&s)
                } else {
                    format!("{:.0} %", v * 100.0)
                }
            }
            #[cfg(target_os = "macos")]
            ParamsOf::AudioUnit(a) => a.text(id, v),
        }
    }

    /// Change a parameter (as [`Plugin::set_param`]): the processor gets it at its
    /// next block.
    pub fn set(&self, id: u32, v: f64) {
        match &self.0 {
            ParamsOf::Vst3 { controller, edits, bases } => {
                let v = v.clamp(0.0, 1.0);
                bases.set(id, v);
                unsafe { controller.setParamNormalized(id, v) };
                if let Ok(mut e) = edits.lock() {
                    e.pending.push((id, v));
                    e.dirty = true;
                }
            }
            #[cfg(target_os = "macos")]
            ParamsOf::AudioUnit(a) => a.set(id, v),
        }
    }

    /// The last parameter touched in the plug-in's own editor since last asked.
    pub fn take_touched(&self) -> Option<u32> {
        match &self.0 {
            ParamsOf::Vst3 { edits, .. } => edits.lock().ok().and_then(|mut e| e.touched.take()),
            #[cfg(target_os = "macos")]
            ParamsOf::AudioUnit(a) => a.take_touched(),
        }
    }
}

/// A plug-in parameter, as [`Plugin::parameters`] lists it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ParamInfo {
    pub id: u32,
    pub title: String,
    pub short: String,
    pub units: String,
    /// 0 = continuous, else the number of steps.
    pub steps: i32,
    pub default: f64,
    /// It rests at the middle and goes both ways, so a knob shows its value from the
    /// centre. Only DECKARD's own plug-ins say so: a hosted one has no way to.
    pub centred: bool,
}

fn string128(s: &[u16]) -> String {
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
    String::from_utf16_lossy(&s[..end])
}

/// Whether a VST3 controller has a parameter a host can automate that it shows (unlike
/// [`vst3_parameter_list`], not counting the ones it falls back to without one).
pub(crate) fn vst3_has_automatable_params(c: &ComPtr<IEditController>) -> bool {
    let n = unsafe { c.getParameterCount() };
    for i in 0..n {
        let mut info: ParameterInfo = unsafe { std::mem::zeroed() };
        if unsafe { c.getParameterInfo(i, &mut info) } == kResultOk {
            use ParameterInfo_::ParameterFlags_::*;
            let f = info.flags;
            if f & kCanAutomate != 0 && f & (kIsHidden | kIsReadOnly | kIsBypass | kIsProgramChange) == 0 {
                return true;
            }
        }
    }
    false
}

fn vst3_parameter_list(c: &ComPtr<IEditController>, automatable: bool) -> Vec<ParamInfo> {
    let n = unsafe { c.getParameterCount() };
    let mut out = Vec::new();
    let mut fallback = Vec::new();
    for i in 0..n {
        let mut info: ParameterInfo = unsafe { std::mem::zeroed() };
        if unsafe { c.getParameterInfo(i, &mut info) } != kResultOk {
            continue;
        }
        use ParameterInfo_::ParameterFlags_::*;
        let f = info.flags;
        let skip = f & (kIsHidden | kIsReadOnly | kIsBypass | kIsProgramChange) != 0;
        if automatable && skip {
            continue;
        }
        let param = ParamInfo {
            id: info.id,
            title: string128(&info.title),
            short: string128(&info.shortTitle),
            units: string128(&info.units),
            steps: info.stepCount,
            default: info.defaultNormalizedValue,
            centred: false,
        };
        if automatable && f & kCanAutomate == 0 {
            fallback.push(param);
        } else {
            out.push(param);
        }
    }
    if out.is_empty() { fallback } else { out }
}

/// Which plug-in slot of the project an instance plays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Slot {
    /// A sound's instrument.
    Sound { group: usize, sound: usize },
    /// Another slot of a sound's chain (an effect), by position.
    Chain { group: usize, sound: usize, slot: usize },
    /// A slot of a group's chain.
    Group { group: usize, slot: usize },
    /// A slot of the master's chain.
    Master { slot: usize },
}

/// The plug-in instances of an open project, and the modules they come from.
#[derive(Default)]
pub struct Host {
    modules: Vec<Arc<Module>>,
    /// Bundles that failed to load (path → why).
    broken: HashMap<std::path::PathBuf, String>,
    instances: HashMap<Slot, Shared>,
}

impl Host {
    /// The instance `slot` has now, if any (none is made).
    pub fn existing(&self, slot: Slot) -> Option<Shared> {
        self.instances.get(&slot).cloned()
    }

    /// Put `plugin` in `slot`.
    pub fn insert(&mut self, slot: Slot, plugin: Plugin) -> Shared {
        let shared = plugin.shared();
        self.instances.insert(slot, shared.clone());
        shared
    }

    /// The instance for `slot`, playing plug-in `plugin_id` (Maschine's id) named
    /// `name` with Maschine's saved `chunk`. Reuses the slot's instance when it is the
    /// same plug-in, and loads the chunk again only if it changed.
    pub fn instance(&mut self, slot: Slot, plugin_id: &str, name: &str, chunk: &[u8], sample_rate: f64) -> Result<Shared, String> {
        let id = PluginId::parse(plugin_id, name).ok_or_else(|| format!("{name}: plug-in format not supported ({plugin_id})"))?;
        // Audio Units are Apple's.
        if cfg!(not(target_os = "macos")) && id.format == state::Format::AudioUnit {
            return Err(format!("{name}: plug-in format not supported ({plugin_id})"));
        }
        if let Some(shared) = self.instances.get(&slot).cloned() {
            // `self.instances` holds the only other Arc when no live Engine/player shares it yet.
            let unshared = Arc::strong_count(&shared) == 2;
            let same = !shared.is_faulted() && shared.cid() == id.cid && shared.sample_rate() == sample_rate;
            // Nothing to load (each edit asks): the instance isn't parked, only renamed if
            // it must be, in a moment.
            if same && shared.chunk_is(chunk) {
                let mut p = shared.peek_wait();
                if p.name != name || p.id != id {
                    (p.name, p.id) = (name.to_string(), id.clone());
                }
                drop(p);
                return Ok(shared);
            }
            if same {
                let mut p = shared.park(Why::LoadState);
                p.name = name.to_string();
                p.id = id.clone();
                if p.chunk() != chunk {
                    if let Err(e) = p.load_chunk(chunk) {
                        let faulted = p.is_faulted();
                        drop(p);
                        if faulted {
                            self.instances.remove(&slot);
                        }
                        return Err(format!("{name}: {e}"));
                    }
                    if unshared {
                        p.warm_up();
                    }
                }
                drop(p);
                return Ok(shared);
            }
            if shared.is_faulted() {
                self.instances.remove(&slot);
            }
        }
        // DECKARD's own plug-ins need no module, and may be made on any thread.
        if let Some(class) = native::find(&id.cid) {
            let mut p = Plugin::native(class, id, name, sample_rate);
            p.load_chunk(chunk).map_err(|e| format!("{name}: {e}"))?;
            p.warm_up();
            let shared = p.shared();
            self.instances.insert(slot, shared.clone());
            return Ok(shared);
        }
        if !on_main_thread() {
            // Plug-ins with their own UI toolkit (NI's use Qt) abort if created elsewhere.
            return Err(format!("{name}: plug-ins can only be loaded on the main thread"));
        }
        #[cfg(target_os = "macos")]
        let made = if id.format == state::Format::AudioUnit {
            Plugin::audio_unit(id, name, sample_rate)
        } else {
            let module = self.module_for(&id.cid, name).ok_or_else(|| self.why_not_loaded(&id.cid, name))?;
            Plugin::new(&module, id, name, sample_rate)
        };
        #[cfg(not(target_os = "macos"))]
        let made = {
            let module = self.module_for(&id.cid, name).ok_or_else(|| self.why_not_loaded(&id.cid, name))?;
            Plugin::new(&module, id, name, sample_rate)
        };
        let mut p = made.map_err(|e| format!("{name}: {e}"))?;
        p.load_chunk(chunk).map_err(|e| format!("{name}: {e}"))?;
        p.warm_up();
        let shared = p.shared();
        self.instances.insert(slot, shared.clone());
        Ok(shared)
    }

    /// Build and warm up a Deckard-native plug-in off the main thread (`None` for VST3/AU).
    pub fn prepare_native(plugin_id: &str, name: &str, chunk: &[u8], sample_rate: f64) -> Option<Result<Shared, String>> {
        let id = PluginId::parse(plugin_id, name)?;
        let class = native::find(&id.cid)?;
        let mut p = Plugin::native(class, id, name, sample_rate);
        if let Err(e) = p.load_chunk(chunk) {
            return Some(Err(format!("{name}: {e}")));
        }
        p.warm_up();
        Some(Ok(p.shared()))
    }

    /// Install a pre-built native instance into `slot`, keeping an unchanged existing one.
    pub fn adopt_prepared(&mut self, slot: Slot, plugin_id: &str, name: &str, chunk: &[u8], sample_rate: f64, prepared: Shared) {
        if let Some(id) = PluginId::parse(plugin_id, name)
            && let Some(shared) = self.instances.get(&slot)
        {
            if module::same_class(&shared.cid(), &id.cid) && shared.sample_rate() == sample_rate && shared.chunk_is(chunk) {
                return;
            }
        }
        self.instances.insert(slot, prepared);
    }

    /// The instance already playing `slot` as plug-in `plugin_id`, if one is loaded
    /// (nothing is loaded here).
    pub fn loaded(&self, slot: Slot, plugin_id: &str, name: &str) -> Option<Shared> {
        let id = PluginId::parse(plugin_id, name)?;
        let shared = self.instances.get(&slot)?;
        let same = shared.cid() == id.cid;
        same.then(|| shared.clone())
    }

    /// Move loaded instances with two Groups without reloading their plug-ins.
    pub fn swap_groups(&mut self, a: usize, b: usize) {
        let remap = |g| {
            if g == a {
                b
            } else if g == b {
                a
            } else {
                g
            }
        };
        self.instances = self
            .instances
            .drain()
            .map(|(slot, instance)| {
                let slot = match slot {
                    Slot::Sound { group, sound } => Slot::Sound { group: remap(group), sound },
                    Slot::Chain { group, sound, slot } => Slot::Chain { group: remap(group), sound, slot },
                    Slot::Group { group, slot } => Slot::Group { group: remap(group), slot },
                    slot => slot,
                };
                (slot, instance)
            })
            .collect();
    }

    /// Drop instances whose slot `keep` rejects (e.g. sounds that no longer exist).
    pub fn retain(&mut self, keep: impl Fn(&Slot) -> bool) {
        self.instances.retain(|s, _| keep(s));
    }

    pub fn instances(&self) -> impl Iterator<Item = (&Slot, &Shared)> {
        self.instances.iter()
    }

    /// Bundles that could not be loaded, and why.
    pub fn broken(&self) -> impl Iterator<Item = (&std::path::Path, &str)> {
        self.broken.iter().map(|(p, e)| (p.as_path(), e.as_str()))
    }

    /// Why no module has class `cid`: a bundle that should have but wouldn't load says
    /// what went wrong, rather than the plug-in not being there.
    fn why_not_loaded(&self, cid: &[u8; 16], name: &str) -> String {
        let lname = name.to_lowercase();
        let its = |b: &std::path::Path| match module::declared_classes(b) {
            Some(d) => d.iter().any(|c| module::same_class(c, cid)),
            None => b.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase() == lname),
        };
        match self.broken.iter().find(|(b, _)| its(b)) {
            Some((b, e)) => format!("{name}: couldn't load {}: {e}", b.display()),
            None => format!("{name}: not installed as VST3"),
        }
    }

    /// The loaded module that has class `cid`, loading it if needed: first bundles that
    /// declare it, then ones named like the plug-in, then any others that don't
    /// declare their classes.
    fn module_for(&mut self, cid: &[u8; 16], name: &str) -> Option<Arc<Module>> {
        if let Some(m) = self.modules.iter().find(|m| m.has(cid)) {
            return Some(m.clone());
        }
        let loaded: Vec<_> = self.modules.iter().map(|m| m.path.clone()).collect();
        let lname = name.to_lowercase();
        let mut candidates: Vec<(u8, std::path::PathBuf)> = module::bundles()
            .into_iter()
            .filter(|b| !loaded.contains(b) && !self.broken.contains_key(b))
            .filter_map(|b| {
                let declared = module::declared_classes(&b);
                let rank = match declared {
                    Some(d) if d.iter().any(|c| module::same_class(c, cid)) => 0,
                    Some(_) => return None,
                    None if b.file_stem().is_some_and(|s| s.to_string_lossy().to_lowercase() == lname) => 1,
                    None => 2,
                };
                Some((rank, b))
            })
            .collect();
        candidates.sort();
        for (_, b) in candidates {
            match Module::load(&b) {
                Ok(m) => {
                    let m = Arc::new(m);
                    self.modules.push(m.clone());
                    if m.has(cid) {
                        return Some(m);
                    }
                }
                Err(e) => {
                    self.broken.insert(b, e);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knob_bases_atomic_cache_stores_and_removes() {
        let b = KnobBases::default();
        assert_eq!(b.get(42), None);
        b.set(42, 0.65);
        assert!((b.get(42).unwrap() - 0.65).abs() < 1e-6);
        b.set(42, 0.85);
        assert!((b.get(42).unwrap() - 0.85).abs() < 1e-6);
        b.remove(42);
        assert_eq!(b.get(42), None);
    }
}
