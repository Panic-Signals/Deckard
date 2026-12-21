//! EDIT ▸ STEMS (Maschine 3 manual, "Audio Editing Functions"): the focused zone's sample
//! separated into drums, bass, other and vocals, in the background, one at a time. The
//! work is `deckard_stems` (Demucs v4); this is the job the app keeps: where it came
//! from, its progress, cancelling it, and its result.
//!
//! The model is installed with DECKARD (`scripts/install-demucs.sh`, `.ps1` on
//! Windows). If it isn't there yet the job runs that installer first — the copy shipped
//! beside the program (Windows, Linux), in the app's Resources (macOS), or the
//! repository's when run from it.

use deckard_doc::{Document, TakeSpec, Target, ZoneFrom};
use deckard_engine::sample::Sample;
use deckard_model::Note;
use deckard_model::new_sampler::{BpmSource, NewSampler, PlayMode, ZoneMeta};
use mxprj::decode::Value;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, Once, OnceLock, mpsc};
use std::time::Duration;

/// Separating, preparing GPU shaders, or still installing the model first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Installing,
    Warming,
    Separating,
}

pub struct Job {
    /// The zone whose sample it is (group, sound, zone), and the sample's name.
    pub source: (usize, usize, usize),
    pub name: String,
    pub rate: u32,
    /// The source's length in beats, when it's an Audio plug-in's take (the stems keep
    /// it).
    pub beats: Option<f64>,
    /// The stems go onto the zone as its lanes (a New Sampler's); else into a new group.
    pub into_lanes: bool,
    progress: Arc<AtomicU32>,
    installing: Arc<AtomicBool>,
    warming: Arc<AtomicBool>,
    cancel: Arc<AtomicBool>,
    done: mpsc::Receiver<Result<Vec<deckard_stems::Stem>, String>>,
}

static PREWARM_WAKE: OnceLock<(Mutex<bool>, Condvar)> = OnceLock::new();

fn prewarm_gate() -> &'static (Mutex<bool>, Condvar) {
    PREWARM_WAKE.get_or_init(|| (Mutex::new(false), Condvar::new()))
}

fn wake_prewarm() {
    let (lock, cv) = prewarm_gate();
    if let Ok(mut w) = lock.lock() {
        *w = true;
        cv.notify_all();
    }
}

/// Start compiling GPU shaders quietly in the background after app startup when the model
/// is already on disk and a usable GPU backend is available, so clicking `STEMS` starts
/// separating immediately.
pub fn prewarm_after_boot(settings: PathBuf) {
    deckard_stems::set_cache_dir(settings.join("cache"));
    if !installed(&settings) || !deckard_stems::gpu_available() {
        return;
    }
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let _ = std::thread::Builder::new().name("stems-prewarm".into()).spawn(move || {
            let (lock, cv) = prewarm_gate();
            if let Ok(guard) = lock.lock() {
                let _ = cv.wait_timeout_while(guard, Duration::from_secs(2), |w| !*w);
            }
            deckard_stems::prewarm(settings.join("models"));
        });
    });
}

impl Job {
    /// Start separating `sample`, with the model in `settings`' `models`.
    pub fn start(sample: Arc<Sample>, name: String, source: (usize, usize, usize), settings: PathBuf, allow_gpu: bool) -> Job {
        deckard_stems::set_cache_dir(settings.join("cache"));
        let use_gpu = allow_gpu && deckard_stems::gpu_available();
        if use_gpu {
            wake_prewarm();
        }
        let progress = Arc::new(AtomicU32::new(0));
        let installing = Arc::new(AtomicBool::new(false));
        let warming = Arc::new(AtomicBool::new(use_gpu && !deckard_stems::gpu_warmed()));
        let cancel = Arc::new(AtomicBool::new(false));
        let (tx, done) = mpsc::channel();
        let rate = sample.rate;
        let (p, inst, warm, c) = (progress.clone(), installing.clone(), warming.clone(), cancel.clone());
        std::thread::Builder::new()
            .name("stems".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(move || {
                let _ = tx.send(run(&sample, &settings, use_gpu, &p, &inst, &warm, &c));
            })
            .expect("a thread for the stems");
        Job { source, name, rate, beats: None, into_lanes: false, progress, installing, warming, cancel, done }
    }

    /// How far it is, 0..1.
    pub fn progress(&self) -> f32 {
        f32::from_bits(self.progress.load(Ordering::Relaxed))
    }

    pub fn phase(&self) -> Phase {
        if self.installing.load(Ordering::Relaxed) {
            Phase::Installing
        } else if self.warming.load(Ordering::Relaxed) {
            Phase::Warming
        } else {
            Phase::Separating
        }
    }

    /// Stop it (between chunks of the work; the result is then an error).
    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::Relaxed);
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }

    /// The stems, once it's done.
    pub fn poll(&self) -> Option<Result<Vec<deckard_stems::Stem>, String>> {
        match self.done.try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("the stem separation stopped".into())),
        }
    }
}

fn run(
    sample: &Sample,
    settings: &Path,
    use_gpu: bool,
    progress: &AtomicU32,
    installing: &AtomicBool,
    warming: &AtomicBool,
    cancel: &AtomicBool,
) -> Result<Vec<deckard_stems::Stem>, String> {
    let models = settings.join("models");
    let model = match deckard_stems::load(&models) {
        Ok(m) => m,
        Err(_) => {
            installing.store(true, Ordering::Relaxed);
            install(settings)?;
            installing.store(false, Ordering::Relaxed);
            deckard_stems::load(&models)?
        }
    };
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".into());
    }
    let mut report = |p: f32| progress.store(p.to_bits(), Ordering::Relaxed);
    let mut on_warm = |w: bool| warming.store(w, Ordering::Relaxed);
    separate_with_fallback(
        &model,
        &sample.frames,
        sample.rate,
        use_gpu,
        &mut report,
        &mut on_warm,
        warming,
        cancel,
        |m, f, r, d, p, w, c| deckard_stems::separate_with_stage(m, f, r, d, p, w, c),
    )
}

fn separate_with_fallback(
    model: &[u8],
    frames: &[[f32; 2]],
    rate: u32,
    use_gpu: bool,
    report: &mut dyn FnMut(f32),
    on_warm: &mut dyn FnMut(bool),
    warming: &AtomicBool,
    cancel: &AtomicBool,
    run_dev: impl Fn(
        &[u8],
        &[[f32; 2]],
        u32,
        deckard_stems::Device,
        &mut dyn FnMut(f32),
        &mut dyn FnMut(bool),
        &AtomicBool,
    ) -> Result<Vec<deckard_stems::Stem>, String>,
) -> Result<Vec<deckard_stems::Stem>, String> {
    if use_gpu {
        // The GPU, else (it isn't there, outputs invalid/silent stems, or fails) the CPU.
        let gpu = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            run_dev(model, frames, rate, deckard_stems::Device::Gpu, report, on_warm, cancel)
        }));
        match gpu {
            Ok(Ok(stems)) => return Ok(stems),
            Ok(Err(e)) if cancel.load(Ordering::Relaxed) => return Err(e),
            _ => {}
        }
    }
    warming.store(false, Ordering::Relaxed);
    run_dev(model, frames, rate, deckard_stems::Device::Cpu, report, &mut |_| {}, cancel)
}

/// Run the model's installer (into `settings`, as the app reads it).
/// The model is installed (in `settings`' `models`).
pub fn installed(settings: &Path) -> bool {
    settings.join("models").join(deckard_stems::MODEL_FILE).is_file()
}

/// The model's size, as the offer to install it says.
pub const MODEL_MB: u32 = 84;

/// Install the model into `settings`' `models` (a download; takes a while).
pub fn install(settings: &Path) -> Result<(), String> {
    let script = installer().ok_or("the stem separation model isn't installed, and its installer isn't with DECKARD")?;
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("powershell");
        c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(&script);
        c
    } else {
        let mut c = std::process::Command::new("bash");
        c.arg(&script);
        c
    };
    let out = cmd
        .env("DECKARD_SETTINGS", settings)
        .env("DECKARD_INSTALL_DEMUCS", "1")
        .output()
        .map_err(|e| format!("{}: {e}", script.display()))?;
    if out.status.success() {
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr);
        Err(format!("installing the stem separation model failed: {}", err.lines().last().unwrap_or("")))
    }
}

fn installer() -> Option<PathBuf> {
    script(if cfg!(windows) { "install-demucs.ps1" } else { "install-demucs.sh" })
}

/// One of DECKARD's scripts: beside the program, in the app bundle's Resources, in
/// the package's share folder (/usr/share/deckard, from /usr/bin), or the repository's
/// (a build run from it).
pub(crate) fn script(name: &str) -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?;
    [
        dir.join(name),
        dir.join("../Resources").join(name),
        dir.join("../share/deckard").join(name),
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../scripts").join(name),
    ]
    .into_iter()
    .find(|p| p.is_file())
}

impl crate::App {
    /// Save separated stems into a new group whose first four sounds hold them (as
    /// pad-playable Sync Samplers by default, or Audio plug-ins when `stems_as_samplers`
    /// is disabled), cued in Pattern 1 of the focused scene. One undo step.
    pub(crate) fn finish_stems(&mut self, name: &str, rate: u32, stems: Vec<deckard_stems::Stem>, beats: Option<f64>) {
        let Some(doc) = self.doc.clone() else { return };
        let dir = self.sample_dir("Stems");
        let mut files = Vec::new();
        for s in stems {
            let title = format!("{name} {}", s.kind.name());
            let path = dir.join(format!("{}.wav", title.replace(['/', ':'], "-")));
            let frames = s.frames.len();
            if let Err(e) = deckard_engine::edit::write_wav_channels(&path, &Sample { rate, frames: s.frames }, 2) {
                self.status = format!("can't save the stems: {e}");
                return;
            }
            files.push((title, path, frames));
        }
        let (tempo, bar) = {
            let d = doc.borrow();
            (d.project().tempo, d.project().bar_length().max(1))
        };
        let frames = files.first().map_or(0, |f| f.2);
        let beats = beats.unwrap_or_else(|| crate::loops::beats(name, frames, rate, tempo));
        let as_samplers = self.settings.stems_as_samplers;
        let scene = self.scene;
        let mut group = 0;
        let done = doc.borrow_mut().transaction("Stems", |d| {
            group = d.add_group()?;
            d.rename(Target::Group(group), name)?;
            let pi = match d.project().groups[group].patterns.len() {
                0 => d.add_pattern(group, usize::MAX, "Pattern 1")?,
                _ => 0,
            };
            let need = ((beats * crate::PPQ as f64 / bar as f64).ceil() as i64).max(1) * bar;
            d.set_pattern_length(group, pi, need)?;
            for (k, (title, path, frames)) in files.iter().enumerate() {
                if as_samplers {
                    populate_stem_sampler(d, group, k, pi, need, title, path, *frames, rate, beats)?;
                } else {
                    d.audio_only(group, k)?;
                    d.set_takes(group, k, &[TakeSpec { file: path.clone(), frames: *frames, rate, beats }], "Stems")?;
                    d.set_audio_in(group, k, &[pi], Some(0), "Stems")?;
                    d.rename(Target::Sound(group, k), title)?;
                }
            }
            if scene < d.project().scenes.len() {
                d.assign_pattern(scene, group, Some(pi))?;
            }
            Ok(())
        });
        match done {
            Ok(()) => {
                self.focus_group(group);
                self.sound = 0;
                self.status = format!("{name}: stems in a new group");
            }
            Err(e) => self.status = format!("can't make the stems' group: {e}"),
        }
    }
}

/// Configure sound `(group, k)` as a pad-playable, tempo-synced One-shot Sampler holding
/// a separated stem, with matching notes in `pi` so pattern playback works too.
#[allow(clippy::too_many_arguments)]
fn populate_stem_sampler(
    d: &mut Document,
    group: usize,
    k: usize,
    pi: usize,
    need: i64,
    title: &str,
    path: &Path,
    frames: usize,
    rate: u32,
    beats: f64,
) -> Result<(), String> {
    d.sampler_only(group, k)?;
    d.set_zones(group, k, &[crate::new_zone(path, frames, ZoneFrom::Template)], "Stems")?;
    d.set_new_sampler(group, k, Some(&NewSampler::default()))?;
    let file = d.project().groups[group].sounds[k]
        .sampler
        .as_ref()
        .and_then(|x| x.zones.first())
        .map(|z| z.sample.path.clone())
        .unwrap_or_else(|| path.display().to_string());
    let bpm = (frames > 0 && rate > 0 && beats > 0.0).then(|| beats * 60.0 * f64::from(rate) / frames as f64);
    let meta = ZoneMeta {
        file,
        mode: if bpm.is_some() { PlayMode::Sync } else { PlayMode::Repitch },
        bpm,
        bpm_source: BpmSource::Manual,
        beats: (beats > 0.0).then_some(beats),
        ..ZoneMeta::default()
    };
    d.set_zone_meta(group, k, 0, &meta, "Stems")?;
    // Monophonic One-shot so hitting a pad plays the stem immediately without double-triggering.
    d.set("Stems", Target::Sampler(group, k), "polyphony", Value::Float(1.0))?;
    let len = (beats * crate::PPQ as f64).round() as i64;
    if len > 0 {
        let mut notes = Vec::new();
        let mut at = 0;
        while at < need {
            notes.push(Note {
                sound: k,
                position: at,
                length: len.min(need - at),
                pitch: 60,
                velocity: 127,
                probability: 100,
                expr: None,
                ratchet: Default::default(),
            });
            at += len;
        }
        d.edit_notes("Stems", group, pi, &[], &notes)?;
    }
    d.rename(Target::Sound(group, k), title)?;
    Ok(())
}

#[cfg(test)]
#[path = "stems_tests.rs"]
mod stems_tests;
