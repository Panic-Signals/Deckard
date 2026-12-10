//! A plug-in instance shared between the audio thread, which owns it while it renders,
//! and everything else, which reads it through its controller, peeks at it for a moment,
//! or parks it ([`crate::held`]). Events for it (notes, controls, a knob of one of
//! DECKARD's own) queue while it's busy and reach it before its next block.

use crate::held::{self, Held, Why};
use crate::queue::Queue;
use crate::{Params, Plugin};
use std::panic::Location;
use std::sync::atomic::{AtomicBool, AtomicPtr, AtomicU8, AtomicU16, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, TryLockError, TryLockResult};
use std::time::{Duration, Instant};
use vst3::ComPtr;
use vst3::Steinberg::Vst::IEditController;

pub type Shared = Arc<SharedPlugin>;

/// How long the audio thread gives a reader to let an instance go
/// ([`SharedPlugin::try_briefly`]): under 2 % of a 512-frame block at 48 kHz.
const BRIEFLY: Duration = Duration::from_micros(200);

/// Events an instance keeps while it's busy (past them, the oldest kinds fall back to
/// what [`SharedPlugin::audio_note_off`] and the others keep without a queue).
const EVENTS: usize = 256;

/// Something for the instance, queued while it was busy.
#[derive(Debug, Clone, Copy)]
enum Event {
    NoteOn { pitch: u8, velocity: u8, at: Instant },
    NoteOff(u8),
    AllNotesOff,
    Control { number: u8, value: u16 },
    Param { id: u32, value: f64 },
}

/// UI-thread parameter/controller handle stored alongside the audio mutex so UI reads
/// and writes never contend with the audio thread's `try_audio`.
struct UiParams(Params);

// SAFETY: `UiParams` is only handed out on the main thread (`crate::on_main_thread()`)
// and its `Drop` runs before `SharedPlugin`'s `Plugin` (or is forgotten if faulted).
unsafe impl Send for UiParams {}
unsafe impl Sync for UiParams {}

/// A plug-in and the MIDI state that must survive a missed render block.
pub struct SharedPlugin {
    ui_params: Option<UiParams>,
    faulted: Option<Arc<AtomicBool>>,
    cid: [u8; 16],
    /// One of DECKARD's own plug-ins: its scope preview's version, if it has a scope.
    native_scope: Option<Option<Arc<AtomicU64>>>,
    plugin: Mutex<Plugin>,
    /// Its name when made, readable while the instance is busy (for diagnostics).
    name: Box<str>,
    native: bool,
    /// A VST3 (not an Audio Unit or one of DECKARD's own).
    vst3: bool,
    offs: [AtomicU64; 2],
    stop: AtomicBool,
    controls: [AtomicU16; 130],
    controls_pending: AtomicBool,
    pending: AtomicBool,
    /// Where [`SharedPlugin::lock`] or [`SharedPlugin::try_lock`] last took the instance
    /// (null: never). The audio thread names it when it skips a held instance.
    holder: AtomicPtr<Location<'static>>,
    /// Its output pairs, and whether it has a side-chain input, as made (they don't
    /// change while it runs).
    output_count: usize,
    has_sidechain: bool,
    /// Its sample rate, as made (a new rate makes a new instance).
    sample_rate: f64,
    /// Threads parking it or holding it parked ([`SharedPlugin::park`]), and why the last
    /// one did ([`Why`] as a number).
    parks: AtomicU32,
    parked_why: AtomicU8,
    /// Events that came while it was busy, in order.
    events: Queue<Event>,
    /// A fingerprint of the state it was last loaded from or saved as.
    chunk_fp: Arc<AtomicU64>,
}

impl Drop for SharedPlugin {
    fn drop(&mut self) {
        if let Some(params) = self.ui_params.take()
            && self.faulted.as_ref().is_some_and(|f| f.load(Ordering::Relaxed))
        {
            std::mem::forget(params);
        }
    }
}

impl Plugin {
    pub fn shared(self) -> Shared {
        let ui_params = self.params().map(UiParams);
        let faulted = self.faulted_flag();
        let native = self.is_native();
        let vst3 = matches!(self.kind, crate::Kind::Vst3(_));
        let cid = self.id.cid;
        let native_scope = match &self.kind {
            crate::Kind::Native(p) => Some(p.scope_rev()),
            _ => None,
        };
        let output_count = self.output_count();
        let has_sidechain = self.has_sidechain();
        let chunk_fp = Arc::clone(&self.chunk_fp);
        let sample_rate = self.sample_rate();
        let shared = Arc::new(SharedPlugin {
            ui_params,
            faulted,
            native,
            vst3,
            name: self.name.as_str().into(),
            cid,
            native_scope,
            plugin: Mutex::new(self),
            offs: Default::default(),
            stop: AtomicBool::new(false),
            controls: std::array::from_fn(|_| AtomicU16::new(0)),
            controls_pending: AtomicBool::new(false),
            pending: AtomicBool::new(false),
            holder: AtomicPtr::new(std::ptr::null_mut()),
            output_count,
            has_sidechain,
            sample_rate,
            parks: AtomicU32::new(0),
            parked_why: AtomicU8::new(0),
            events: Queue::new(EVENTS),
            chunk_fp,
        });
        // Locked once here, so the audio thread's first lock doesn't allocate: on macOS a
        // std `Mutex` makes its pthread mutex (on the heap) the first time it's locked.
        drop(shared.plugin.try_lock());
        shared
    }
}

impl SharedPlugin {
    #[track_caller]
    fn held<'a>(&'a self, guard: MutexGuard<'a, Plugin>, why: Option<Why>) -> Held<'a> {
        let at = Location::caller();
        self.holder.store(std::ptr::from_ref(at).cast_mut(), Ordering::Relaxed);
        Held::new(guard, self, at, why)
    }

    /// The instance for a moment, if it's free: to read or set a knob of one of DECKARD's
    /// own plug-ins (a hosted one's go through [`SharedPlugin::params`]). The audio thread
    /// waits up to 200 µs for it meanwhile, then skips its block: hold it for
    /// microseconds, never for anything slow ([`SharedPlugin::park`] that).
    #[track_caller]
    pub fn peek(&self) -> Option<Held<'_>> {
        let guard = match self.plugin.try_lock() {
            Ok(g) => g,
            Err(TryLockError::WouldBlock) => return None,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
        };
        Some(self.held(guard, None))
    }

    /// [`SharedPlugin::peek`], waiting for the audio thread to finish its block with the
    /// instance (or a park to end) if it has it now.
    #[track_caller]
    pub fn peek_wait(&self) -> Held<'_> {
        let guard = self.plugin.lock().unwrap_or_else(PoisonError::into_inner);
        self.held(guard, None)
    }

    /// The instance to itself, for `why`: waits for the audio thread to finish its block
    /// with it, which then skips it until it's given back (no wait: a block of silence for
    /// an instrument, the dry signal through an effect), its notes queued meanwhile. For
    /// what can't run while it processes, or takes longer than a moment.
    #[track_caller]
    pub fn park(&self, why: Why) -> Held<'_> {
        self.parked_why.store(why as u8, Ordering::Relaxed);
        self.parks.fetch_add(1, Ordering::AcqRel);
        let guard = self.plugin.lock().unwrap_or_else(PoisonError::into_inner);
        self.held(guard, Some(why))
    }

    /// [`SharedPlugin::park`] if it's free now; `None` if anyone has it.
    #[track_caller]
    pub fn try_park(&self, why: Why) -> Option<Held<'_>> {
        let guard = match self.plugin.try_lock() {
            Ok(g) => g,
            Err(TryLockError::WouldBlock) => return None,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
        };
        self.parked_why.store(why as u8, Ordering::Relaxed);
        self.parks.fetch_add(1, Ordering::AcqRel);
        Some(self.held(guard, Some(why)))
    }

    pub(crate) fn unpark(&self) {
        self.parks.fetch_sub(1, Ordering::AcqRel);
    }

    /// Why it's parked now, if it is.
    pub fn parked(&self) -> Option<Why> {
        if self.parks.load(Ordering::Acquire) == 0 {
            return None;
        }
        Why::from_u8(self.parked_why.load(Ordering::Relaxed))
    }

    /// The code that last peeked at or parked the instance (not the audio thread): who
    /// held it, when the audio thread finds it held.
    pub fn holder(&self) -> Option<&'static Location<'static>> {
        // SAFETY: only ever null or a `&'static Location` stored above.
        unsafe { self.holder.load(Ordering::Relaxed).as_ref() }
    }

    /// Whether it was last loaded from or saved as `chunk`, without taking the instance.
    pub fn chunk_is(&self, chunk: &[u8]) -> bool {
        self.chunk_fp.load(Ordering::Relaxed) == held::fingerprint(chunk)
    }

    /// [`Plugin::output_count`], without taking the instance.
    pub fn output_count(&self) -> usize {
        self.output_count
    }

    /// [`Plugin::sample_rate`], without taking the instance.
    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    /// [`Plugin::is_faulted`], without taking the instance.
    pub fn is_faulted(&self) -> bool {
        self.faulted.as_ref().is_some_and(|f| f.load(Ordering::Relaxed))
    }

    /// [`Plugin::has_automatable_params`], without taking the instance (a VST3's through
    /// its controller: `false` without one, as there; `true` off the main thread, where
    /// the controller can't be asked, and for an Audio Unit or one of DECKARD's own).
    pub fn has_automatable_params(&self) -> bool {
        if !self.vst3 || !crate::on_main_thread() {
            return true;
        }
        self.controller().is_some_and(|c| crate::vst3_has_automatable_params(&c))
    }

    /// [`Plugin::has_sidechain`], without taking the instance.
    pub fn has_sidechain(&self) -> bool {
        self.has_sidechain
    }

    /// Its state as Maschine saves it ([`Plugin::save_chunk`]) if it was edited since it
    /// was last saved, now marked saved; `None` if it wasn't. A VST3's state is read
    /// without holding the instance (VST3 lets the UI thread read it while it processes):
    /// held, the audio thread would skip it for as long as the plug-in takes to write it
    /// (tens of ms for VCV Rack or Kontakt). Only to set its knobs' bases back first (a
    /// knob modulated), or for DECKARD's own plug-ins, is it read under the lock.
    pub fn save_if_dirty(&self) -> Option<Vec<u8>> {
        if self.is_dirty() == Some(false) {
            return None;
        }
        let mut p = self.peek_wait();
        if !p.take_dirty() {
            return None;
        }
        // (DECKARD's own save in microseconds: a moment's hold.)
        if self.native {
            let chunk = p.save_chunk();
            p.mark_saved(chunk.clone());
            return Some(chunk);
        }
        let mark = p.unmodulated_mark();
        let reader = mark.and_then(|_| p.state_reader());
        let (format, cid) = (p.id.format, p.id.cid);
        drop(p);
        if let Some(r) = reader {
            let state = r.read();
            let mut p = self.peek_wait();
            // (A modulation that started during the read may be in it as a knob's value.)
            if p.unmodulated_mark() == mark {
                let chunk = crate::state::wrap_chunk(&state, format, &cid);
                p.mark_saved(chunk.clone());
                return Some(chunk);
            }
        }
        let mut p = self.park(Why::SaveState);
        let chunk = p.save_chunk();
        p.mark_saved(chunk.clone());
        Some(chunk)
    }

    /// Set parameter `id` of one of DECKARD's own plug-ins from the UI: now if the
    /// instance is free, else before its next block. A hosted plug-in's go through its
    /// controller ([`SharedPlugin::params`]), which this uses when it has one.
    #[track_caller]
    pub fn set_param_soon(&self, id: u32, value: f64) {
        if let Some(h) = self.params().filter(|h| h.controller().is_some()) {
            h.set(id, value);
            return;
        }
        // (Queued ones first, so an older value doesn't land after this one.)
        if !self.pending.load(Ordering::Acquire)
            && let Some(mut p) = self.peek()
        {
            p.set_param(id, value);
            return;
        }
        let _ = self.push(Event::Param { id, value });
    }

    /// Whether this is one of DECKARD's own plug-ins, without taking the instance.
    pub fn is_native(&self) -> bool {
        self.native
    }

    /// The plug-in's name as it was made, without taking the instance.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The plug-in's class id, without taking the instance.
    pub fn cid(&self) -> [u8; 16] {
        self.cid
    }

    /// For one of DECKARD's own plug-ins, without taking the instance: the version of
    /// its scope's preview, which a knob change moves on (`Some(None)`: it has no
    /// scope). `None` for a VST3 or an Audio Unit.
    pub fn scope_rev(&self) -> Option<Option<u64>> {
        self.native_scope.as_ref().map(|rev| rev.as_ref().map(|r| r.load(Ordering::Relaxed)))
    }

    /// A handle to read and change a VST3's or Audio Unit's parameters without locking
    /// the audio instance. Main thread only; `None` for DECKARD's own plug-ins.
    pub fn params(&self) -> Option<Params> {
        if !crate::on_main_thread() || self.faulted.as_ref().is_some_and(|f| f.load(Ordering::Relaxed)) {
            return None;
        }
        self.ui_params.as_ref().map(|p| p.0.clone())
    }

    /// The VST3 edit controller, without locking the audio instance. Main thread only.
    pub fn controller(&self) -> Option<ComPtr<IEditController>> {
        self.params().and_then(|p| p.controller())
    }

    /// Whether a VST3's state was marked dirty since `take_dirty`, without locking the
    /// audio instance (`None` for native/AU plug-ins).
    pub fn is_dirty(&self) -> Option<bool> {
        if self.faulted.as_ref().is_some_and(|f| f.load(Ordering::Relaxed)) {
            return Some(false);
        }
        self.ui_params.as_ref().and_then(|p| p.0.is_dirty())
    }

    /// The instance for the audio thread, which doesn't wait for it but does give a
    /// reader a moment to finish. The screens take one of DECKARD's own plug-ins for a
    /// few microseconds to read its knobs, and a block of silence (or a modulation that
    /// misses its step) costs far more than that wait. Whoever holds it longer (an
    /// editor being made) is not waited for.
    /// A parked instance isn't waited for at all.
    fn try_briefly(&self) -> TryLockResult<MutexGuard<'_, Plugin>> {
        if self.parks.load(Ordering::Acquire) > 0 {
            return Err(TryLockError::WouldBlock);
        }
        match self.plugin.try_lock() {
            Err(TryLockError::WouldBlock) => {}
            r => return r,
        }
        let started = Instant::now();
        loop {
            std::hint::spin_loop();
            if self.parks.load(Ordering::Acquire) > 0 {
                return Err(TryLockError::WouldBlock);
            }
            match self.plugin.try_lock() {
                Err(TryLockError::WouldBlock) if started.elapsed() < BRIEFLY => {}
                r => return r,
            }
        }
    }

    /// The instance for the audio thread (see [`SharedPlugin::try_briefly`]), with what
    /// came for it while it was busy applied first, in order.
    pub fn try_audio(&self) -> TryLockResult<MutexGuard<'_, Plugin>> {
        let mut p = self.try_briefly()?;
        self.catch_up(&mut p);
        Ok(p)
    }

    /// [`SharedPlugin::try_audio`] without waiting even a moment (modulation, which has
    /// another go next block).
    pub fn try_audio_now(&self) -> TryLockResult<MutexGuard<'_, Plugin>> {
        if self.parks.load(Ordering::Acquire) > 0 {
            return Err(TryLockError::WouldBlock);
        }
        let mut p = self.plugin.try_lock()?;
        self.catch_up(&mut p);
        Ok(p)
    }

    /// Queue `event` for the instance's next block; `false` if its queue is full.
    fn push(&self, event: Event) -> bool {
        let queued = self.events.push(event).is_ok();
        if queued {
            self.pending.store(true, Ordering::Release);
        }
        queued
    }

    /// What came while the instance was busy: the queue in order, then what was kept
    /// when the queue was full.
    fn catch_up(&self, p: &mut Plugin) {
        if !self.pending.load(Ordering::Acquire) || !self.pending.swap(false, Ordering::AcqRel) {
            return;
        }
        while let Some(event) = self.events.pop() {
            match event {
                Event::NoteOn { pitch, velocity, at } if at.elapsed() <= held::NOTE_LATE => {
                    p.note_on(pitch.into(), velocity.into());
                    held::note_late();
                }
                Event::NoteOn { .. } => held::note_dropped(),
                Event::NoteOff(pitch) => p.note_off(pitch.into()),
                Event::AllNotesOff => p.all_notes_off(),
                Event::Control { number, value } => apply_control(p, number.into(), value),
                Event::Param { id, value } => p.set_param(id, value),
            }
        }
        if self.stop.swap(false, Ordering::AcqRel) {
            p.all_notes_off();
        }
        for (i, word) in self.offs.iter().enumerate() {
            let mut bits = word.swap(0, Ordering::AcqRel);
            while bits != 0 {
                let pitch = bits.trailing_zeros() as usize + 64 * i;
                p.note_off(pitch as i64);
                bits &= bits - 1;
            }
        }
        if self.controls_pending.swap(false, Ordering::AcqRel) {
            for (number, control) in self.controls.iter().enumerate() {
                if let Some(value) = control.swap(0, Ordering::AcqRel).checked_sub(1) {
                    apply_control(p, number, value);
                }
            }
        }
    }

    /// Start a note (the audio thread): now if the instance is free, else queued for when
    /// it is, if that's soon enough ([`held::NOTE_LATE`]). `false` if it couldn't be
    /// queued (dropped, and counted).
    pub fn audio_note_on(&self, pitch: i64, velocity: i64) -> bool {
        if let Ok(mut p) = self.try_audio() {
            p.note_on(pitch, velocity);
            return true;
        }
        let (pitch, velocity) = (pitch.clamp(0, 127) as u8, velocity.clamp(1, 127) as u8);
        let queued = self.push(Event::NoteOn { pitch, velocity, at: Instant::now() });
        if !queued {
            held::note_dropped();
        }
        queued
    }

    pub fn audio_note_off(&self, pitch: i64) {
        if let Ok(mut p) = self.try_audio() {
            p.note_off(pitch);
        } else if !self.push(Event::NoteOff(pitch.clamp(0, 127) as u8)) {
            let pitch = pitch.clamp(0, 127) as usize;
            self.offs[pitch / 64].fetch_or(1 << (pitch % 64), Ordering::Release);
            self.pending.store(true, Ordering::Release);
        }
    }

    pub fn audio_all_notes_off(&self) {
        if let Ok(mut p) = self.try_audio() {
            p.all_notes_off();
            return;
        }
        // Stop resets sustain, pressure and bend. Discard earlier values of these
        // controls kept past a full queue, so they cannot undo the reset when rendering
        // resumes.
        for number in [64, 128, 129] {
            self.controls[number].store(0, Ordering::Relaxed);
        }
        if !self.push(Event::AllNotesOff) {
            self.stop.store(true, Ordering::Release);
            self.pending.store(true, Ordering::Release);
        }
    }

    /// Keep the most recent value of each MIDI control while the instance is busy.
    /// 128 is channel pressure and 129 is pitch bend.
    pub fn audio_control(&self, number: usize, value: u16) {
        if let Ok(mut p) = self.try_audio() {
            apply_control(&mut p, number, value);
        } else if let Some(control) = self.controls.get(number)
            && !self.push(Event::Control { number: number as u8, value: value.min(16383) })
        {
            control.store(value.min(16383) + 1, Ordering::Relaxed);
            self.controls_pending.store(true, Ordering::Release);
            self.pending.store(true, Ordering::Release);
        }
    }
}

fn apply_control(p: &mut Plugin, number: usize, value: u16) {
    match number {
        128 => p.channel_pressure(value.min(127) as u8),
        129 => p.pitch_bend(value),
        cc @ 0..=127 => p.control_change(cc as u8, value.min(127) as u8),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shared_plugin_exposes_lock_free_accessors_without_locking_instance() {
        let class = &crate::tuner::CLASS;
        let id = crate::PluginId::parse(&class.plugin_id(), class.name).unwrap();
        let native = Plugin::native(class, id, class.name, 48_000.0).shared();
        let _audio = native.peek_wait();
        assert!(native.params().is_none());
        assert!(native.controller().is_none());
        assert!(native.is_dirty().is_none());
    }

    fn tuner() -> Shared {
        let class = &crate::tuner::CLASS;
        let id = crate::PluginId::parse(&class.plugin_id(), class.name).unwrap();
        Plugin::native(class, id, class.name, 48_000.0).shared()
    }

    /// The screens hold one of DECKARD's own plug-ins for a few microseconds to read it:
    /// the audio thread, arriving meanwhile, still gets it (and so plays its block).
    #[test]
    fn the_audio_thread_gets_an_instance_a_reader_lets_go_in_a_moment() {
        let plugin = tuner();
        let (rounds, mut got) = (200, 0);
        for _ in 0..rounds {
            let held = std::sync::Barrier::new(2);
            std::thread::scope(|s| {
                s.spawn(|| {
                    let reading = plugin.peek_wait();
                    held.wait();
                    let started = Instant::now();
                    while started.elapsed() < Duration::from_micros(20) {
                        std::hint::spin_loop();
                    }
                    drop(reading);
                });
                held.wait();
                got += usize::from(plugin.try_audio().is_ok());
            });
        }
        // (A reader the system put to sleep mid-read is the rare round lost.)
        let minimum = if cfg!(windows) { rounds * 4 / 5 } else { rounds * 9 / 10 };
        assert!(got >= minimum, "the audio thread got it {got} times of {rounds}");
    }

    /// Whoever keeps an instance (an editor being made) isn't waited for.
    #[test]
    fn the_audio_thread_gives_up_on_an_instance_that_is_kept() {
        let plugin = tuner();
        let _kept = plugin.peek_wait();
        let started = Instant::now();
        assert!(plugin.try_audio().is_err());
        assert!(started.elapsed() < Duration::from_millis(5), "waited {:?}", started.elapsed());
    }

    #[test]
    fn shared_plugin_exposes_lock_free_metadata_for_native_and_vst3() {
        let class = &crate::tuner::CLASS;
        let id = crate::PluginId::parse(&class.plugin_id(), class.name).unwrap();
        let native = Plugin::native(class, id, class.name, 48_000.0).shared();
        let _audio = native.peek_wait();
        assert!(native.is_native());
        assert_eq!(native.name(), class.name);
        assert_eq!(native.cid(), class.cid);
        assert!(native.params().is_none());
        assert!(native.controller().is_none());
        assert!(native.is_dirty().is_none());
    }

    #[test]
    fn vst3_ui_accessors_work_while_audio_mutex_is_held() {
        let candidates = [r"C:\Program Files\Common Files\VST3\ValhallaSupermassive.vst3", r"C:\Program Files\Common Files\VST3\Raum.vst3"];
        let Some(path) = candidates.iter().map(std::path::Path::new).find(|p| p.exists()) else {
            return;
        };
        let Ok(module) = crate::module::Module::load(path).map(Arc::new) else { return };
        let Some(info) = module.classes.iter().find(|c| c.category == "Audio Module Class") else { return };
        let id = crate::PluginId { vendor: String::new(), format: crate::state::Format::Vst3, kind: "FX".into(), cid: info.cid };
        let Ok(plugin) = Plugin::new(&module, id, &info.name, 48_000.0) else { return };
        let shared = plugin.shared();
        // Hold the audio mutex (as the audio thread does during `process`): every UI
        // parameter/controller/dirty/list check must still succeed without contending.
        let _audio = shared.peek_wait();
        assert!(!shared.is_native());
        assert_eq!(shared.cid(), info.cid);
        assert!(shared.controller().is_some());
        assert_eq!(shared.is_dirty(), Some(false));
        let params = shared.params().expect("VST3 exposes lock-free UI params");
        let list = params.parameter_list(false).expect("VST3 exposes lock-free parameter_list");
        assert!(!list.is_empty());
        let id0 = list[0].id;
        let v = params.value(id0);
        assert!(v.is_finite());
        let _ = params.text(id0, v);
        params.set(id0, v);
        assert_eq!(shared.is_dirty(), Some(true));
        drop(_audio);
    }

    /// Saving a VST3's state (closing its window, saving the project) reads it without
    /// holding the instance, and gives what `save_chunk` under the lock gives; once saved
    /// it isn't saved again until edited. A modulated knob is saved at its knob's value.
    #[test]
    fn a_vst3_saves_its_state_as_save_chunk_does() {
        let candidates = [r"C:\Program Files\Common Files\VST3\ValhallaSupermassive.vst3", r"C:\Program Files\Common Files\VST3\Raum.vst3"];
        let Some(path) = candidates.iter().map(std::path::Path::new).find(|p| p.exists()) else {
            return;
        };
        let Ok(module) = crate::module::Module::load(path).map(Arc::new) else { return };
        let Some(info) = module.classes.iter().find(|c| c.category == "Audio Module Class") else { return };
        let id = crate::PluginId { vendor: String::new(), format: crate::state::Format::Vst3, kind: "FX".into(), cid: info.cid };
        let Ok(plugin) = Plugin::new(&module, id, &info.name, 48_000.0) else { return };
        let shared = plugin.shared();
        assert_eq!(shared.save_if_dirty(), None, "nothing edited");
        let params = shared.params().unwrap();
        let list = params.parameter_list(false).unwrap();
        let (a, b) = (list[0].id, list[1].id);
        params.set(a, if params.value(a) > 0.5 { 0.2 } else { 0.8 });
        let saved = shared.save_if_dirty().expect("edited: saved");
        let mut p = shared.park(crate::Why::Test);
        assert_eq!(saved, p.save_chunk(), "the state save_chunk gives");
        assert_eq!(p.chunk(), saved.as_slice(), "marked saved");
        drop(p);
        assert_eq!(shared.save_if_dirty(), None, "not again until edited");
        // Modulated: read under the lock, its knobs' bases set back first.
        shared.park(crate::Why::Test).modulate(a, 0.5);
        params.set(b, if params.value(b) > 0.5 { 0.2 } else { 0.8 });
        let saved = shared.save_if_dirty().expect("edited: saved");
        assert_eq!(shared.park(crate::Why::Test).chunk(), saved.as_slice());
    }

    /// A VST3's automatable parameters are told without the instance as with it (only
    /// ones a host can automate count: a plug-in showing only others takes a default
    /// preset on focus); and a modulation starting moves the mark a state read without
    /// the instance is checked against, so one that began during the read isn't saved.
    #[test]
    fn a_vst3s_automatable_params_and_modulation_mark_without_the_instance() {
        let candidates = [r"C:\Program Files\Common Files\VST3\ValhallaSupermassive.vst3", r"C:\Program Files\Common Files\VST3\Raum.vst3"];
        let Some(path) = candidates.iter().map(std::path::Path::new).find(|p| p.exists()) else {
            return;
        };
        let Ok(module) = crate::module::Module::load(path).map(Arc::new) else { return };
        let Some(info) = module.classes.iter().find(|c| c.category == "Audio Module Class") else { return };
        let id = crate::PluginId { vendor: String::new(), format: crate::state::Format::Vst3, kind: "FX".into(), cid: info.cid };
        let Ok(plugin) = Plugin::new(&module, id, &info.name, 48_000.0) else { return };
        let shared = plugin.shared();
        let with = shared.park(crate::Why::Test).has_automatable_params();
        assert!(with);
        assert_eq!(shared.has_automatable_params(), with);
        let a = shared.params().unwrap().parameter_list(true).unwrap()[0].id;
        let before = shared.peek_wait().unmodulated_mark().expect("not modulated");
        shared.park(crate::Why::Test).modulate(a, 0.5);
        assert_eq!(shared.peek_wait().unmodulated_mark(), None, "modulated");
        shared.park(crate::Why::Test).unmodulate(a);
        let after = shared.peek_wait().unmodulated_mark().expect("not modulated again");
        assert_ne!(after, before, "a modulation came and went");
    }
}
