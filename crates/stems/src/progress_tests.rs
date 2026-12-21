use super::*;
use demucs_core::listener::Domain;

fn push_chunk_stages(tracker: &mut ProgressTracker<impl FnMut(f32)>) {
    for l in 0..4 {
        tracker.on_event(&ForwardEvent::EncoderDone { domain: Domain::Freq, layer: l, num_layers: 4, stats: None });
    }
    for l in 0..4 {
        tracker.on_event(&ForwardEvent::EncoderDone { domain: Domain::Time, layer: l, num_layers: 4, stats: None });
    }
    tracker.on_event(&ForwardEvent::TransformerDone { freq_stats: None, time_stats: None });
    for l in 0..4 {
        tracker.on_event(&ForwardEvent::DecoderDone { domain: Domain::Freq, layer: l, num_layers: 4, stats: None });
    }
    for l in 0..4 {
        tracker.on_event(&ForwardEvent::DecoderDone { domain: Domain::Time, layer: l, num_layers: 4, stats: None });
    }
    tracker.on_event(&ForwardEvent::Denormalized);
}

#[test]
fn single_segment_reports_intra_chunk_progress() {
    let mut seen = Vec::new();
    let mut tracker = ProgressTracker::new(|p| seen.push(p), 1);
    push_chunk_stages(&mut tracker);
    tracker.emit(1.0);

    assert_eq!(seen.len(), 19);
    assert!(seen[0] > 0.0 && seen[0] < 0.1, "starts ticking immediately: {:?}", seen[0]);
    assert!(seen.windows(2).all(|w| w[0] < w[1]), "strictly increasing: {seen:?}");
    assert_eq!(seen.last().copied(), Some(1.0));
}

#[test]
fn multi_chunk_progress_stays_monotonic_across_chunks() {
    let mut seen = Vec::new();
    let mut tracker = ProgressTracker::new(|p| seen.push(p), 3);
    for c in 0..3 {
        tracker.on_event(&ForwardEvent::ChunkStarted { index: c, total: 3 });
        push_chunk_stages(&mut tracker);
        tracker.on_event(&ForwardEvent::ChunkDone { index: c, total: 3 });
    }

    assert!(seen.windows(2).all(|w| w[0] < w[1]), "strictly increasing: {seen:?}");
    assert!(seen.iter().any(|&p| (p - 1.0 / 3.0).abs() < 1e-5));
    assert!(seen.iter().any(|&p| (p - 2.0 / 3.0).abs() < 1e-5));
    assert_eq!(seen.last().copied(), Some(1.0));
}

#[test]
fn expected_chunks_accounts_for_sample_rate() {
    assert_eq!(expected_chunks(44_100 * 3, 44_100), 1);
    assert_eq!(expected_chunks(48_000 * 16, 48_000), 3);
}

#[test]
fn pre_cancelled_separate_returns_immediately() {
    let cancel = AtomicBool::new(true);
    let mut warmed = Vec::new();
    let err = separate_with_stage(&[], &[[0.0; 2]; 128], 44_100, Device::Gpu, |_| {}, |w| warmed.push(w), &cancel);
    assert!(err.is_err());
    assert!(warmed.is_empty());
}

#[test]
fn cpu_device_reports_not_warming_on_error() {
    let cancel = AtomicBool::new(false);
    let mut warmed = Vec::new();
    let err = separate_with_stage(b"bad", &[[0.0; 2]; 64], 44_100, Device::Cpu, |_| {}, |w| warmed.push(w), &cancel);
    assert!(err.is_err());
    assert_eq!(warmed, vec![false]);
}

#[test]
fn gpu_worker_warms_once_and_reuses_cached_model() {
    use std::sync::atomic::AtomicUsize;

    static INITS: AtomicUsize = AtomicUsize::new(0);
    static WARMS: AtomicUsize = AtomicUsize::new(0);
    INITS.store(0, Ordering::SeqCst);
    WARMS.store(0, Ordering::SeqCst);

    let worker = GpuWorker::spawn(
        |b| {
            INITS.fetch_add(1, Ordering::SeqCst);
            Ok(b.to_vec())
        },
        |_| {
            WARMS.fetch_add(1, Ordering::SeqCst);
        },
        |_m, frames, _rate, progress, _cancel| {
            progress(0.5);
            progress(1.0);
            Ok(vec![Stem { kind: Kind::Drums, frames: frames.to_vec() }])
        },
    );

    let cancel = AtomicBool::new(false);
    let mut warm_events = Vec::new();
    let mut progress_events = Vec::new();
    let stems = worker.separate(b"m1", &[[0.25; 2]; 4], 44_100, |p| progress_events.push(p), |w| warm_events.push(w), &cancel).unwrap();
    assert_eq!(stems.len(), 1);
    assert_eq!(warm_events, vec![true, true, false, false]);
    assert_eq!(progress_events, vec![0.5, 1.0]);

    warm_events.clear();
    let stems2 = worker.separate(b"m1", &[[0.5; 2]; 4], 44_100, |_| {}, |w| warm_events.push(w), &cancel).unwrap();
    assert_eq!(stems2.len(), 1);
    assert_eq!(warm_events, vec![false, false]);
    assert_eq!((INITS.load(Ordering::SeqCst), WARMS.load(Ordering::SeqCst)), (1, 1));
}

#[test]
fn gpu_worker_cancels_promptly_and_records_panic_failure() {
    let worker = GpuWorker::spawn(|_| Ok(()), |_| std::thread::sleep(Duration::from_millis(250)), |_, _, _, _, _| Ok(Vec::new()));
    let cancel = AtomicBool::new(false);
    let c2 = Arc::new(AtomicBool::new(false));
    let c2_bg = c2.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(40));
        c2_bg.store(true, Ordering::Release);
    });
    let Err(err) = worker.separate(b"m", &[[0.0; 2]], 44_100, |_| {}, |_| {}, &c2) else {
        panic!("expected cancelled error");
    };
    assert!(err.contains("cancelled"));

    let failing = GpuWorker::spawn::<()>(|_| panic!("boom"), |_| {}, |_, _, _, _, _| Ok(Vec::new()));
    assert!(failing.separate(b"m", &[[0.0; 2]], 44_100, |_| {}, |_| {}, &cancel).is_err());
    assert!(failing.failed.load(Ordering::Acquire));
    assert!(failing.separate(b"m", &[[0.0; 2]], 44_100, |_| {}, |_| {}, &cancel).is_err());
}

#[test]
fn listener_and_worker_edge_cases() {
    let cancel = AtomicBool::new(false);
    let mut seen = Vec::new();
    let mut listener = Listener { tracker: ProgressTracker::new(|p| seen.push(p), 1), cancel: &cancel };
    listener.on_event(ForwardEvent::Denormalized);
    assert!(!listener.is_cancelled());
    cancel.store(true, Ordering::Relaxed);
    assert!(listener.is_cancelled());
    assert_eq!(seen.len(), 1);

    assert!(separate(&[], &[[0.0; 2]; 16], 44_100, Device::Gpu, |_| {}, &cancel).is_err());

    let worker = GpuWorker::spawn::<()>(|_| Err("bad init".into()), |_| {}, |_, _, _, _, _| Ok(Vec::new()));
    let tmp = tempfile::tempdir().unwrap();
    worker.prewarm(tmp.path().to_path_buf());
    std::fs::write(tmp.path().join(MODEL_FILE), b"not the model").unwrap();
    worker.prewarm(tmp.path().to_path_buf());

    assert!(worker.separate(b"m", &[[0.0; 2]], 44_100, |_| {}, |_| {}, &AtomicBool::new(true)).is_err());
    assert!(worker.separate(b"m", &[[0.0; 2]], 44_100, |_| {}, |_| {}, &AtomicBool::new(false)).is_err());
    assert!(worker.failed.load(Ordering::Acquire));
}

#[test]
fn adapter_selection_skips_cpu_and_linux_igpu() {
    use burn::backend::wgpu::WgpuDevice;
    use wgpu::DeviceType;

    let igpu = AdapterCaps { device_type: DeviceType::IntegratedGpu, subgroups: true };
    let igpu_no_sub = AdapterCaps { device_type: DeviceType::IntegratedGpu, subgroups: false };
    let dgpu = AdapterCaps { device_type: DeviceType::DiscreteGpu, subgroups: true };
    let dgpu_no_sub = AdapterCaps { device_type: DeviceType::DiscreteGpu, subgroups: false };
    let cpu = AdapterCaps { device_type: DeviceType::Cpu, subgroups: true };
    let vgpu = AdapterCaps { device_type: DeviceType::VirtualGpu, subgroups: true };

    assert!(pick_gpu_device_from([], false, true, false).is_none());
    assert!(pick_gpu_device_from([cpu, vgpu], false, true, false).is_none());
    assert!(pick_gpu_device_from([igpu], false, true, false).is_none(), "Linux iGPU skipped by default");
    assert_eq!(pick_gpu_device_from([igpu], false, true, true), Some(WgpuDevice::IntegratedGpu(0)));
    assert_eq!(pick_gpu_device_from([igpu_no_sub], true, false, false), Some(WgpuDevice::IntegratedGpu(0)), "Apple Silicon Metal");
    assert_eq!(pick_gpu_device_from([igpu], false, false, false), Some(WgpuDevice::IntegratedGpu(0)), "non-Linux iGPU with subgroups");
    assert!(pick_gpu_device_from([dgpu_no_sub], false, true, false).is_none(), "Vulkan needs subgroups");
    assert_eq!(pick_gpu_device_from([cpu, igpu, dgpu_no_sub, dgpu], false, true, false), Some(WgpuDevice::DiscreteGpu(1)));
}

#[test]
fn gpu_worker_rejects_silent_and_nan_output_on_audible_input() {
    let silent = GpuWorker::spawn(
        |_| Ok(()),
        |_| {},
        |_m, frames, _, _, _| Ok(vec![Stem { kind: Kind::Drums, frames: vec![[0.0; 2]; frames.len()] }]),
    );
    let cancel = AtomicBool::new(false);
    // Silent input may validly return silent stems.
    assert!(silent.separate(b"m", &[[0.0; 2]; 8], 44_100, |_| {}, |_| {}, &cancel).is_ok());
    // Audible input returning silent stems is rejected as a broken GPU run and marks failed.
    let err = silent.separate(b"m", &[[0.25; 2]; 8], 44_100, |_| {}, |_| {}, &cancel).err().unwrap();
    assert!(err.contains("silent"));
    assert!(silent.failed.load(Ordering::Acquire));

    let nan_worker = GpuWorker::spawn(
        |_| Ok(()),
        |_| {},
        |_m, frames, _, _, _| Ok(vec![Stem { kind: Kind::Drums, frames: vec![[f32::NAN; 2]; frames.len()] }]),
    );
    assert!(nan_worker.separate(b"m", &[[0.25; 2]; 8], 44_100, |_| {}, |_| {}, &cancel).is_err());
    assert!(nan_worker.failed.load(Ordering::Acquire));

    assert!(!env_flag_on(None));
    assert!(!env_flag_on(Some(std::ffi::OsStr::new(""))));
    assert!(!env_flag_on(Some(std::ffi::OsStr::new("0"))));
    assert!(env_flag_on(Some(std::ffi::OsStr::new("1"))));

    let avail = gpu_available();
    if !avail {
        assert!(!gpu_warmed());
        let tmp = tempfile::tempdir().unwrap();
        prewarm(tmp.path().to_path_buf());
        assert!(separate_with_stage(&[], &[[0.0; 2]; 4], 44_100, Device::Gpu, |_| {}, |_| {}, &cancel).is_err());
    }
}

#[test]
fn autotune_cache_points_to_writable_directory() {
    let tmp = tempfile::tempdir().unwrap();
    let cache = tmp.path().join("cache");
    assert_eq!(writable_cache_dir(Some(&cache)), cache);
    assert!(cache.is_dir());

    let blocking_file = tmp.path().join("not-a-dir");
    std::fs::write(&blocking_file, b"x").unwrap();
    let fallback = writable_cache_dir(Some(&blocking_file.join("nested")));
    assert_ne!(fallback, blocking_file.join("nested"));
    assert!(fallback.is_dir());

    let models = tmp.path().join("models");
    set_cache_dir(cache.clone());
    configure_autotune_cache(Some(&models));
    let cfg = cubecl_runtime::config::GlobalConfig::get();
    let cubecl_runtime::config::cache::CacheConfig::File(configured) = &cfg.autotune.cache else {
        panic!("expected File cache config, got {:?}", cfg.autotune.cache);
    };
    assert!(configured.is_dir());
}
