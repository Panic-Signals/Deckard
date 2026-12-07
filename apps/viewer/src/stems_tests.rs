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

#[test]
fn prewarm_with_installed_model_and_job_controls_work_offline() {
    let tmp = tempfile::tempdir().unwrap();
    let models = tmp.path().join("models");
    std::fs::create_dir_all(&models).unwrap();
    std::fs::write(models.join(deckard_stems::MODEL_FILE), b"invalid").unwrap();

    prewarm_after_boot(tmp.path().to_path_buf());
    wake_prewarm();

    let (tx, done) = mpsc::channel();
    let job = Job {
        source: (0, 0, 0),
        name: "test".into(),
        rate: 44_100,
        beats: None,
        into_lanes: false,
        progress: Arc::new(AtomicU32::new(0.5f32.to_bits())),
        installing: Arc::new(AtomicBool::new(false)),
        warming: Arc::new(AtomicBool::new(false)),
        cancel: Arc::new(AtomicBool::new(false)),
        done,
    };
    assert_eq!(job.progress(), 0.5);
    assert!(job.poll().is_none());
    job.cancel();
    assert!(job.cancelled());
    drop(tx);
    assert!(job.poll().is_some_and(|r| r.is_err()));
}

#[test]
fn sampling_edit_tab_shows_gpu_label_while_warming() {
    use eframe::egui;
    use egui_kittest::Harness;

    let tmp = tempfile::tempdir().unwrap();
    let wav = tmp.path().join("tone.wav");
    deckard_engine::edit::write_wav(&wav, &Sample { rate: 44_100, frames: vec![[0.25; 2]; 4410] }).unwrap();

    let mut app = crate::App::default();
    app.new_project();
    app.path = Some(tmp.path().join("x.mxprj"));
    {
        let doc = app.doc.clone().unwrap();
        let mut d = doc.borrow_mut();
        d.sampler_only(0, 0).unwrap();
        d.set_zones(0, 0, &[crate::new_zone(&wav, 4410, deckard_doc::ZoneFrom::Template)], "Load").unwrap();
    }
    app.update_sampling();
    app.sampling_act(crate::layout::sampling::SamplingAct::Open(true));
    app.sampling_act(crate::layout::sampling::SamplingAct::Tab(1));
    let (_tx, done) = mpsc::channel();
    app.stems = Some(Job {
        source: (0, 0, 0),
        name: "tone".into(),
        rate: 44_100,
        beats: None,
        into_lanes: false,
        progress: Arc::new(AtomicU32::new(0)),
        installing: Arc::new(AtomicBool::new(false)),
        warming: Arc::new(AtomicBool::new(true)),
        cancel: Arc::new(AtomicBool::new(false)),
        done,
    });

    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, app: &mut crate::App| app.frame(ui), app);
    crate::layout::style(&h.ctx);
    h.run_steps(3);
    let tool = h.ctx.data(|d| d.get_temp::<egui::Rect>(egui::Id::new(("deckard-tool", "STEMS".to_string()))));
    assert!(tool.is_some(), "STEMS/GPU button rendered during Warming");
}
