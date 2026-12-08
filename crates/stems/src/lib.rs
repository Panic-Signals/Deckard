//! Stem separation, as Maschine's EDIT ▸ STEMS: a stereo sample into four stems — drums
//! (and percussion), bass, other and vocals — with Meta's Demucs v4 model (`htdemucs`)
//! run by demucs-rs (`demucs-core`), on the GPU when there is one.
//!
//! The model's weights (`htdemucs.safetensors`, 84 MB) are installed with DECKARD
//! (`scripts/install-demucs.sh`) into its settings folder's `models`; [`load`] checks
//! them against [`MODEL_SHA256`].

use burn::prelude::Backend;
use demucs_core::listener::{ForwardEvent, ForwardListener};
use demucs_core::{Demucs, ModelOptions};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Once, OnceLock, mpsc};
use std::time::Duration;

/// The model's file, as Hugging Face's `set-soft/audio_separation` serves it, and its
/// SHA-256 (as published there).
pub const MODEL_FILE: &str = "htdemucs.safetensors";
pub const MODEL_URL: &str = "https://huggingface.co/set-soft/audio_separation/resolve/main/Demucs/htdemucs.safetensors";
pub const MODEL_SHA256: &str = "8193504cdfb3943adaf039b8acb524a46e87ebf232c383ac7a32c80a6578423e";

/// The stems, in Maschine's order (its new group's first four sounds).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Drums,
    Bass,
    Other,
    Vocals,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Drums, Kind::Bass, Kind::Other, Kind::Vocals];

    /// As Maschine names its stems: the sample's name followed by this.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Drums => "Drums",
            Kind::Bass => "Bass",
            Kind::Other => "Other",
            Kind::Vocals => "Vocal",
        }
    }
}

/// One stem: stereo frames at the sample's rate.
pub struct Stem {
    pub kind: Kind,
    pub frames: Vec<[f32; 2]>,
}

/// The installed model's bytes, if they're there and intact.
pub fn load(dir: &Path) -> Result<Vec<u8>, String> {
    let path = dir.join(MODEL_FILE);
    let bytes = std::fs::read(&path)
        .map_err(|e| format!("the stem separation model isn't installed ({}: {e}); run scripts/install-demucs.sh", path.display()))?;
    let sum: String = Sha256::digest(&bytes).iter().map(|b| format!("{b:02x}")).collect();
    if sum != MODEL_SHA256 {
        return Err(format!("{} isn't the expected model; run scripts/install-demucs.sh again", path.display()));
    }
    Ok(bytes)
}

/// Where it runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Device {
    Gpu,
    Cpu,
}

const STAGES_PER_CHUNK: usize = 18;
const STEPS_PER_CHUNK: usize = STAGES_PER_CHUNK + 1;

/// Tracks `demucs_core::ForwardEvent` milestones into monotonic `0.0..=1.0` progress
/// across both single-segment (short audio) and multi-chunk inference.
struct ProgressTracker<F: FnMut(f32)> {
    progress: F,
    total_chunks: usize,
    chunk: usize,
    stage: usize,
    last: f32,
}

impl<F: FnMut(f32)> ProgressTracker<F> {
    fn new(progress: F, total_chunks: usize) -> Self {
        Self { progress, total_chunks: total_chunks.max(1), chunk: 0, stage: 0, last: 0.0 }
    }

    fn emit(&mut self, value: f32) {
        let clamped = value.clamp(0.0, 1.0);
        if clamped > self.last {
            self.last = clamped;
            (self.progress)(clamped);
        }
    }

    fn on_event(&mut self, event: &ForwardEvent) {
        match *event {
            ForwardEvent::ChunkStarted { index, total } => {
                self.total_chunks = total.max(1);
                self.chunk = index;
                self.stage = 0;
            }
            ForwardEvent::EncoderDone { .. }
            | ForwardEvent::TransformerDone { .. }
            | ForwardEvent::DecoderDone { .. }
            | ForwardEvent::Denormalized => {
                self.stage = (self.stage + 1).min(STAGES_PER_CHUNK);
                let frac = self.stage as f32 / STEPS_PER_CHUNK as f32;
                let p = ((self.chunk as f32 + frac) / self.total_chunks as f32).min(0.98);
                self.emit(p);
            }
            ForwardEvent::ChunkDone { index, total } => {
                self.total_chunks = total.max(1);
                self.chunk = index + 1;
                self.stage = 0;
                self.emit((index + 1) as f32 / self.total_chunks as f32);
            }
            _ => {}
        }
    }
}

/// Progress (`0..1` across chunks and intra-chunk model stages) and cancelling
/// (checked between chunks).
struct Listener<'a, F: FnMut(f32)> {
    tracker: ProgressTracker<F>,
    cancel: &'a AtomicBool,
}

impl<F: FnMut(f32)> ForwardListener for Listener<'_, F> {
    fn on_event(&mut self, event: ForwardEvent) {
        self.tracker.on_event(&event);
    }

    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

fn expected_chunks(n_samples: usize, rate: u32) -> usize {
    let n_44k = if rate == 44_100 || rate == 0 { n_samples } else { (n_samples as f64 * 44_100.0 / f64::from(rate)).ceil() as usize };
    demucs_core::num_chunks(n_44k).max(1)
}

enum GpuUpdate {
    Warming(bool),
    Progress(f32),
}

enum GpuReq {
    Warmup(PathBuf),
    Separate {
        model: Vec<u8>,
        frames: Vec<[f32; 2]>,
        rate: u32,
        updates: mpsc::Sender<GpuUpdate>,
        cancel: Arc<AtomicBool>,
        reply: mpsc::Sender<Result<Vec<Stem>, String>>,
    },
}

type InitFn<M> = fn(&[u8]) -> Result<M, String>;
type WarmupFn<M> = fn(&M);
type InferFn<M> = fn(&M, &[[f32; 2]], u32, &mut dyn FnMut(f32), &AtomicBool) -> Result<Vec<Stem>, String>;

struct GpuWorker {
    tx: mpsc::Sender<GpuReq>,
    warmed: Arc<AtomicBool>,
    failed: Arc<AtomicBool>,
}

impl GpuWorker {
    fn spawn<M: 'static>(init: InitFn<M>, warmup: WarmupFn<M>, infer: InferFn<M>) -> Self {
        let (tx, rx) = mpsc::channel::<GpuReq>();
        let warmed = Arc::new(AtomicBool::new(false));
        let failed = Arc::new(AtomicBool::new(false));
        let (w, f) = (warmed.clone(), failed.clone());
        std::thread::Builder::new()
            .name("stems-gpu".into())
            .spawn(move || gpu_loop(rx, &w, &f, init, warmup, infer))
            .expect("a thread for the GPU stem worker");
        Self { tx, warmed, failed }
    }

    fn prewarm(&self, models_dir: PathBuf) {
        if self.warmed.load(Ordering::Acquire) || self.failed.load(Ordering::Acquire) || !models_dir.join(MODEL_FILE).is_file() {
            return;
        }
        let _ = self.tx.send(GpuReq::Warmup(models_dir));
    }

    fn separate(
        &self,
        model: &[u8],
        frames: &[[f32; 2]],
        rate: u32,
        mut progress: impl FnMut(f32),
        mut on_warming: impl FnMut(bool),
        cancel: &AtomicBool,
    ) -> Result<Vec<Stem>, String> {
        if self.failed.load(Ordering::Acquire) {
            return Err("GPU stem separation failed earlier".into());
        }
        if !self.warmed.load(Ordering::Acquire) {
            on_warming(true);
        }
        let (u_tx, u_rx) = mpsc::channel();
        let (r_tx, r_rx) = mpsc::channel();
        let worker_cancel = Arc::new(AtomicBool::new(cancel.load(Ordering::Relaxed)));
        self.tx
            .send(GpuReq::Separate {
                model: model.to_vec(),
                frames: frames.to_vec(),
                rate,
                updates: u_tx,
                cancel: worker_cancel.clone(),
                reply: r_tx,
            })
            .map_err(|_| "GPU stem worker stopped".to_string())?;
        loop {
            drain_updates(&u_rx, &mut progress, &mut on_warming);
            if cancel.load(Ordering::Relaxed) {
                worker_cancel.store(true, Ordering::Release);
            }
            match r_rx.recv_timeout(Duration::from_millis(50)) {
                Ok(res) => {
                    drain_updates(&u_rx, &mut progress, &mut on_warming);
                    on_warming(false);
                    return res;
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if cancel.load(Ordering::Relaxed) && !self.warmed.load(Ordering::Acquire) {
                        on_warming(false);
                        return Err("cancelled".into());
                    }
                }
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    on_warming(false);
                    return Err("GPU stem worker stopped".into());
                }
            }
        }
    }
}

fn drain_updates(rx: &mpsc::Receiver<GpuUpdate>, progress: &mut impl FnMut(f32), on_warming: &mut impl FnMut(bool)) {
    for u in rx.try_iter() {
        match u {
            GpuUpdate::Warming(w) => on_warming(w),
            GpuUpdate::Progress(p) => progress(p),
        }
    }
}

fn has_audible_signal(frames: &[[f32; 2]]) -> bool {
    frames.iter().flatten().any(|v| v.is_finite() && v.abs() > 1e-6)
}

fn valid_gpu_output(input: &[[f32; 2]], stems: &[Stem]) -> bool {
    let finite = stems.iter().all(|s| s.frames.iter().flatten().all(|v| v.is_finite()));
    !stems.is_empty() && finite && (!has_audible_signal(input) || stems.iter().any(|s| has_audible_signal(&s.frames)))
}

#[derive(Debug, Clone, Copy)]
struct AdapterCaps {
    device_type: wgpu::DeviceType,
    subgroups: bool,
}

fn env_flag_on(v: Option<&std::ffi::OsStr>) -> bool {
    v.is_some_and(|v| !v.is_empty() && v != "0")
}

fn env_flag(name: &str) -> bool {
    env_flag_on(std::env::var_os(name).as_deref())
}

fn pick_gpu_device_from(
    adapters: impl IntoIterator<Item = AdapterCaps>,
    is_macos: bool,
    is_linux: bool,
    allow_linux_igpu: bool,
) -> Option<burn::backend::wgpu::WgpuDevice> {
    use burn::backend::wgpu::WgpuDevice;
    let (mut d_idx, mut i_idx) = (0usize, 0usize);
    let mut discrete = None;
    let mut integrated = None;
    for a in adapters {
        let ok = is_macos || a.subgroups;
        match a.device_type {
            wgpu::DeviceType::DiscreteGpu => {
                if ok && discrete.is_none() {
                    discrete = Some(WgpuDevice::DiscreteGpu(d_idx));
                }
                d_idx += 1;
            }
            wgpu::DeviceType::IntegratedGpu => {
                // Linux iGPUs (e.g. Intel i915 / Mesa ANV) can trigger kernel fence timeouts
                // during cubecl-wgpu autotuning or produce silent output; skip automatically
                // unless explicitly opted in via `DECKARD_STEMS_GPU=1`.
                if ok && (is_macos || !is_linux || allow_linux_igpu) && integrated.is_none() {
                    integrated = Some(WgpuDevice::IntegratedGpu(i_idx));
                }
                i_idx += 1;
            }
            wgpu::DeviceType::Cpu | wgpu::DeviceType::VirtualGpu | wgpu::DeviceType::Other => {}
        }
    }
    discrete.or(integrated)
}

fn probe_gpu_device(allow_linux_igpu: bool) -> Option<burn::backend::wgpu::WgpuDevice> {
    let backends = if cfg!(target_os = "macos") { wgpu::Backends::METAL } else { wgpu::Backends::VULKAN };
    let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor { backends, ..Default::default() });
    let adapters = instance
        .enumerate_adapters(backends)
        .into_iter()
        .map(|a| AdapterCaps { device_type: a.get_info().device_type, subgroups: a.features().contains(wgpu::Features::SUBGROUP) });
    pick_gpu_device_from(adapters, cfg!(target_os = "macos"), cfg!(target_os = "linux"), allow_linux_igpu)
}

fn selected_gpu_device() -> Option<burn::backend::wgpu::WgpuDevice> {
    if env_flag("DECKARD_STEMS_CPU") {
        return None;
    }
    if env_flag("DECKARD_STEMS_GPU") {
        return probe_gpu_device(true);
    }
    static PROBED: OnceLock<Option<burn::backend::wgpu::WgpuDevice>> = OnceLock::new();
    PROBED.get_or_init(|| probe_gpu_device(false)).clone()
}

fn gpu_loop<M>(
    rx: mpsc::Receiver<GpuReq>,
    warmed: &AtomicBool,
    failed: &AtomicBool,
    init: InitFn<M>,
    warmup: WarmupFn<M>,
    infer: InferFn<M>,
) {
    let mut cached: Option<(Vec<u8>, M)> = None;
    for req in rx {
        match req {
            GpuReq::Warmup(models_dir) => {
                if cached.is_some() || failed.load(Ordering::Acquire) {
                    continue;
                }
                let Ok(bytes) = load(&models_dir) else { continue };
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    let model = init(&bytes)?;
                    warmup(&model);
                    Ok::<_, String>(model)
                }));
                match res {
                    Ok(Ok(model)) => {
                        cached = Some((bytes, model));
                        warmed.store(true, Ordering::Release);
                    }
                    _ => {
                        warmed.store(false, Ordering::Release);
                        failed.store(true, Ordering::Release);
                    }
                }
            }
            GpuReq::Separate { model: bytes, frames, rate, updates, cancel, reply } => {
                if cancel.load(Ordering::Acquire) {
                    let _ = reply.send(Err("cancelled".into()));
                    continue;
                }
                if failed.load(Ordering::Acquire) {
                    let _ = reply.send(Err("GPU stem separation failed earlier".into()));
                    continue;
                }
                let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if !matches!(&cached, Some((b, _)) if *b == bytes) {
                        let _ = updates.send(GpuUpdate::Warming(true));
                        let model = init(&bytes)?;
                        warmup(&model);
                        warmed.store(true, Ordering::Release);
                        cached = Some((bytes, model));
                    }
                    if cancel.load(Ordering::Acquire) {
                        return Err("cancelled".into());
                    }
                    let _ = updates.send(GpuUpdate::Warming(false));
                    let (_, model) = cached.as_ref().expect("cached GPU model");
                    let mut report = |p: f32| {
                        let _ = updates.send(GpuUpdate::Progress(p));
                    };
                    infer(model, &frames, rate, &mut report, &cancel)
                }));
                let out = match res {
                    Ok(Ok(stems)) if valid_gpu_output(&frames, &stems) => Ok(stems),
                    Ok(Ok(_)) => {
                        cached = None;
                        warmed.store(false, Ordering::Release);
                        failed.store(true, Ordering::Release);
                        Err("GPU stem separation produced silent or invalid output".into())
                    }
                    Ok(Err(e)) => {
                        if !cancel.load(Ordering::Acquire) {
                            cached = None;
                            warmed.store(false, Ordering::Release);
                            failed.store(true, Ordering::Release);
                        }
                        Err(e)
                    }
                    Err(_) => {
                        cached = None;
                        warmed.store(false, Ordering::Release);
                        failed.store(true, Ordering::Release);
                        Err("GPU stem separation panicked".into())
                    }
                };
                let _ = reply.send(out);
            }
        }
    }
}

static CACHE_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Set the writable root directory for CubeCL's GPU autotune cache (e.g. DECKARD's
/// `<settings>/cache` folder), so packaged builds launched from read-only locations like
/// `/` on macOS do not panic trying to write `/target/autotune`.
pub fn set_cache_dir(dir: PathBuf) {
    let _ = CACHE_DIR.set(dir);
}

fn writable_cache_dir(preferred: Option<&Path>) -> PathBuf {
    let temp = std::env::temp_dir().join("deckard-cache");
    for dir in [preferred, Some(temp.as_path())].into_iter().flatten() {
        if std::fs::create_dir_all(dir).is_ok() {
            return dir.to_path_buf();
        }
    }
    std::env::temp_dir()
}

fn configure_autotune_cache(models_dir: Option<&Path>) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        let fallback = models_dir.and_then(Path::parent).map(|p| p.join("cache"));
        let root = writable_cache_dir(CACHE_DIR.get().map(PathBuf::as_path).or(fallback.as_deref()));
        let mut config = cubecl_runtime::config::GlobalConfig::default();
        config.autotune.cache = cubecl_runtime::config::cache::CacheConfig::File(root);
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            cubecl_runtime::config::GlobalConfig::set(config);
        }));
    });
}

fn worker_slot() -> &'static OnceLock<GpuWorker> {
    static WORKER: OnceLock<GpuWorker> = OnceLock::new();
    &WORKER
}

fn gpu_worker() -> &'static GpuWorker {
    configure_autotune_cache(None);
    worker_slot().get_or_init(|| {
        GpuWorker::spawn(
            |bytes| {
                let device = selected_gpu_device().ok_or_else(|| "no suitable GPU adapter for stem separation".to_string())?;
                Demucs::<burn::backend::Wgpu>::from_bytes(ModelOptions::FourStem, bytes, device).map_err(|e| e.to_string())
            },
            |m| pollster::block_on(m.warmup()),
            |m, f, r, p, c| run_with_model(m, f, r, p, c),
        )
    })
}

/// Whether a usable GPU backend is available (respects `DECKARD_STEMS_CPU=1`, skips
/// software/Linux integrated GPUs without explicit opt-in, and reflects prior GPU faults).
pub fn gpu_available() -> bool {
    selected_gpu_device().is_some() && !worker_slot().get().is_some_and(|w| w.failed.load(Ordering::Acquire))
}

/// Pre-load and compile GPU shaders in the background when the model is already on disk,
/// so the first `STEMS` click runs without a cold shader-compilation pause.
pub fn prewarm(models_dir: PathBuf) {
    if !gpu_available() {
        return;
    }
    configure_autotune_cache(Some(&models_dir));
    gpu_worker().prewarm(models_dir);
}

/// Whether the GPU stem separation backend has already finished its one-time warmup.
pub fn gpu_warmed() -> bool {
    worker_slot().get().is_some_and(|w| w.warmed.load(Ordering::Acquire))
}

/// Separate stereo `frames` at `rate` into the four stems (at the same rate and length).
/// `progress` hears how far it is; setting `cancel` stops it between chunks (an error).
pub fn separate(
    model: &[u8],
    frames: &[[f32; 2]],
    rate: u32,
    device: Device,
    progress: impl FnMut(f32),
    cancel: &AtomicBool,
) -> Result<Vec<Stem>, String> {
    separate_with_stage(model, frames, rate, device, progress, |_| {}, cancel)
}

/// Like [`separate`], also notifying `on_warming` while GPU shaders are being compiled.
pub fn separate_with_stage(
    model: &[u8],
    frames: &[[f32; 2]],
    rate: u32,
    device: Device,
    progress: impl FnMut(f32),
    mut on_warming: impl FnMut(bool),
    cancel: &AtomicBool,
) -> Result<Vec<Stem>, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".into());
    }
    match device {
        Device::Gpu => {
            if !gpu_available() {
                on_warming(false);
                return Err("no suitable GPU adapter for stem separation".into());
            }
            gpu_worker().separate(model, frames, rate, progress, on_warming, cancel)
        }
        Device::Cpu => {
            on_warming(false);
            run::<burn::backend::NdArray<f32>>(model, frames, rate, Default::default(), progress, cancel)
        }
    }
}

fn run<B: Backend>(
    model: &[u8],
    frames: &[[f32; 2]],
    rate: u32,
    device: B::Device,
    progress: impl FnMut(f32),
    cancel: &AtomicBool,
) -> Result<Vec<Stem>, String> {
    let demucs = Demucs::<B>::from_bytes(ModelOptions::FourStem, model, device).map_err(|e| e.to_string())?;
    run_with_model(&demucs, frames, rate, progress, cancel)
}

fn run_with_model<B: Backend>(
    demucs: &Demucs<B>,
    frames: &[[f32; 2]],
    rate: u32,
    progress: impl FnMut(f32),
    cancel: &AtomicBool,
) -> Result<Vec<Stem>, String> {
    let left: Vec<f32> = frames.iter().map(|f| f[0]).collect();
    let right: Vec<f32> = frames.iter().map(|f| f[1]).collect();
    let total_chunks = expected_chunks(frames.len(), rate);
    let mut listener = Listener { tracker: ProgressTracker::new(progress, total_chunks), cancel };
    let stems = pollster::block_on(demucs.separate_with_listener(&left, &right, rate, &mut listener)).map_err(|e| e.to_string())?;
    if cancel.load(Ordering::Relaxed) {
        return Err("cancelled".into());
    }
    listener.tracker.emit(1.0);
    let mut out: Vec<Stem> = stems
        .into_iter()
        .filter_map(|s| {
            let kind = match s.id {
                demucs_core::model::metadata::StemId::Drums => Kind::Drums,
                demucs_core::model::metadata::StemId::Bass => Kind::Bass,
                demucs_core::model::metadata::StemId::Other => Kind::Other,
                demucs_core::model::metadata::StemId::Vocals => Kind::Vocals,
                _ => return None,
            };
            // Back at the sample's rate, frame for frame.
            let n = frames.len();
            let at = |v: &[f32], i: usize| v.get(i).copied().unwrap_or(0.0);
            let frames = (0..n).map(|i| [at(&s.left, i), at(&s.right, i)]).collect();
            Some(Stem { kind, frames })
        })
        .collect();
    out.sort_by_key(|s| Kind::ALL.iter().position(|k| *k == s.kind));
    Ok(out)
}

#[cfg(test)]
mod progress_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// A missing or damaged model is refused, pointing at its installer.
    #[test]
    fn only_the_published_model_loads() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        assert!(load(&dir).unwrap_err().contains("install-demucs"));
        std::fs::write(dir.join(MODEL_FILE), b"not the model").unwrap();
        assert!(load(&dir).unwrap_err().contains("expected model"));
    }

    /// With the model installed (`DECKARD_STEMS_MODEL`: its folder): a short mix of
    /// kick-like hits and a bass tone comes back as the four stems in Maschine's order,
    /// adding up to the mix; cancelled, it stops.
    #[test]
    fn a_mix_separates_into_four_stems() {
        let Some(dir) = std::env::var_os("DECKARD_STEMS_MODEL") else { return };
        let model = load(Path::new(&dir)).unwrap();
        let rate = 44_100;
        let frames: Vec<[f32; 2]> = (0..rate * 3)
            .map(|i| {
                let t = i as f32 / rate as f32;
                let beat = t % 0.5;
                let kick = (-beat * 30.0).exp() * (std::f32::consts::TAU * (50.0 + 100.0 * (-beat * 40.0).exp()) * beat).sin();
                let bass = 0.3 * (std::f32::consts::TAU * 55.0 * t).sin();
                [0.6 * kick + bass, 0.6 * kick + bass]
            })
            .collect();
        let mut last = 0.0;
        let stems = separate(&model, &frames, rate as u32, Device::Gpu, |p| last = p, &AtomicBool::new(false)).unwrap();
        assert_eq!(stems.iter().map(|s| s.kind).collect::<Vec<_>>(), Kind::ALL);
        assert!(stems.iter().all(|s| s.frames.len() == frames.len()));
        assert_eq!(last, 1.0, "progress to the end");
        let (mut mix, mut rest) = (0.0f64, 0.0f64);
        for (i, f) in frames.iter().enumerate() {
            let sum: f32 = stems.iter().map(|s| s.frames[i][0]).sum();
            mix += f64::from(f[0] * f[0]);
            rest += f64::from((f[0] - sum).powi(2));
        }
        assert!(10.0 * (mix / rest).log10() > 20.0, "the stems add up to the mix");
        assert!(separate(&model, &frames, rate as u32, Device::Gpu, |_| {}, &AtomicBool::new(true)).is_err(), "cancelled");
    }
}
