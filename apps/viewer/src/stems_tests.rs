use super::*;

#[test]
fn job_phase_transitions_through_installing_warming_and_separating() {
    let (_tx, done) = mpsc::channel();
    let job = Job {
        source: (0, 0, 0),
        name: "test".into(),
        rate: 44_100,
        beats: None,
        into_lanes: false,
        progress: Arc::new(AtomicU32::new(0)),
        installing: Arc::new(AtomicBool::new(true)),
        warming: Arc::new(AtomicBool::new(true)),
        cancel: Arc::new(AtomicBool::new(false)),
        done,
    };
    assert_eq!(job.phase(), Phase::Installing);
    job.installing.store(false, Ordering::Relaxed);
    assert_eq!(job.phase(), Phase::Warming);
    job.warming.store(false, Ordering::Relaxed);
    assert_eq!(job.phase(), Phase::Separating);
}

#[test]
fn prewarm_without_installed_model_is_a_noop() {
    let tmp = tempfile::tempdir().unwrap();
    prewarm_after_boot(tmp.path().to_path_buf());
    assert!(!deckard_stems::gpu_warmed());
}
