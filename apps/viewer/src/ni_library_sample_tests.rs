use super::*;

#[test]
fn unchanged_project_survives_discovery_without_engine_invalidation() {
    let doc = std::rc::Rc::new(std::cell::RefCell::new(deckard_doc::Document::new_project().unwrap()));
    let mut app = crate::App { doc: Some(doc), seen_revision: 71, ..Default::default() };
    // Represent the running discovery worker without enumerating the host's installations.
    let (send_jobs, _jobs) = mpsc::channel();
    let (_send_reports, reports) = mpsc::channel();
    app.ni_library.worker = Some((send_jobs, reports));
    app.retry_project_samples();
    let deadline = Instant::now() + Duration::from_secs(3);
    let ctx = eframe::egui::Context::default();
    while app.ni_library.sample_retry.is_some() {
        app.poll_native_libraries(&ctx);
        assert!(Instant::now() < deadline);
        std::thread::yield_now();
    }
    assert_eq!(app.seen_revision, 71);
}
