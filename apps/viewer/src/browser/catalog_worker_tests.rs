use super::*;
use deckard_library::{BrowserContext, FilterSelection, Kind, ScanRequest};

#[test]
fn a_preferences_folder_sample_can_be_previewed_after_a_multi_library_scan() {
    use deckard_engine::{edit::write_wav, sample::Sample};
    use deckard_ni_content::{DiscoveryReport, Installation};
    use std::time::Duration;

    let tmp = tempfile::tempdir().unwrap();
    let folder = tmp.path().join("Added Library");
    std::fs::create_dir(&folder).unwrap();
    let hit = folder.join("Added hit.wav");
    write_wav(&hit, &Sample { rate: 44_100, frames: vec![[0.5; 2]; 441] }).unwrap();
    let lib = Library::new(None, &tmp.path().join("index.db")).unwrap();
    let manual = vec![Root { path: folder, factory: true, product: Some("Added".into()) }];
    let (jobs, _events) = mpsc::channel();
    let jobs = Arc::new(jobs);
    let (progress, reports) = mpsc::channel();
    let catalogs = catalog_worker::Catalogs::start(
        lib,
        Arc::downgrade(&jobs),
        move |report| {
            let _ = progress.send(report);
        },
        Arc::default(),
    );
    let installations = ["First", "Second"].map(|product| {
        let path = tmp.path().join(product);
        std::fs::create_dir(&path).unwrap();
        Installation::registered("fixture", product, Some(path), None)
    });
    let discovery = DiscoveryReport { installations: installations.into(), ..Default::default() };
    catalogs.scan(ScanRequest { generation: 1, discovery, manual }, true);
    loop {
        let report = reports.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(report.issues.is_empty(), "{:?}", report.issues);
        if report.finished {
            assert_eq!(report.product_status.len(), 2);
            break;
        }
    }

    let snapshot = catalogs.snapshot(BrowserContext { kind: Kind::OneShot, user: false }, false).unwrap();
    let results = snapshot.catalog.project(&FilterSelection::default(), &Query::default()).results;
    let item = results.items.iter().find(|item| item.name == "Added hit").unwrap();
    assert_eq!(item.product.as_deref(), Some("Added"));
    let preview = prehear_file(item).expect("the sample is available for preview");
    assert_eq!(preview, hit);
    let audio = Sample::load(&preview).unwrap();
    assert_eq!(audio.rate, 44_100);
    assert_eq!(audio.frames.len(), 441);
    assert!(audio.frames[0][0] > 0.4, "preview audio is silent");
}

#[test]
fn first_category_and_warm_edits_run_while_scan_reader_is_blocked_then_swap_to_complete_snapshot() {
    use crate::browser_filters::FilterChange;
    use std::sync::Barrier;
    use std::time::Duration;
    // The test reader parks the SQLite owner between discovering and committing its new row.
    static READER: OnceLock<(mpsc::Sender<()>, Arc<Barrier>)> = OnceLock::new();
    let tmp = tempfile::tempdir().unwrap();
    let mut lib = Library::new(None, &tmp.path().join("index.db")).unwrap();
    let context = BrowserContext { kind: Kind::Instrument, user: true };
    let q = Query { kind: context.kind, user: true, ..Default::default() };
    for i in 0..64 {
        lib.add_entry(Item {
            kind: context.kind,
            user: true,
            product: Some(if i % 2 == 0 { "Synth" } else { "Piano" }.into()),
            name: format!("Existing {i}"),
            path: tmp.path().join(format!("existing-{i}.mxinst")),
            ..Default::default()
        });
    }
    let other = BrowserContext { kind: Kind::Loop, user: false };
    lib.add_entry(Item { kind: other.kind, path: tmp.path().join("factory.wav"), name: "Factory loop".into(), ..Default::default() });
    lib.prepare_browser_catalogs().unwrap();
    let (started, entered) = mpsc::channel();
    let release = Arc::new(Barrier::new(2));
    READER.set((started, release.clone())).unwrap();
    lib.set_reader(|path| {
        let (entered, release) = READER.get().unwrap();
        entered.send(()).unwrap();
        release.wait();
        Ok(Some(Item {
            kind: Kind::Instrument,
            product: Some("Synth".into()),
            path: path.into(),
            name: "Scanned".into(),
            user: true,
            ..Default::default()
        }))
    });
    let root = tmp.path().join("User");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("new.nksf"), b"fixture").unwrap();
    let (jobs, _events) = mpsc::channel();
    let jobs = Arc::new(jobs);
    let (progress, reports) = mpsc::channel();
    let catalogs = catalog_worker::Catalogs::start(
        lib,
        Arc::downgrade(&jobs),
        move |report| {
            let _ = progress.send(report);
        },
        Arc::default(),
    );
    let old = catalogs.snapshot(context, false).unwrap();
    let mut filters = BrowserFilters::default();
    assert_eq!(filters.project(&old, &q).results.items.len(), 64);
    catalogs.scan(
        ScanRequest { generation: 1, discovery: Default::default(), manual: vec![Root { path: root, factory: false, product: None }] },
        true,
    );
    entered.recv_timeout(Duration::from_secs(5)).unwrap();
    let (edit, answer) = mpsc::channel();
    std::thread::scope(|scope| {
        let catalogs = &catalogs;
        let q = &q;
        scope.spawn(move || {
            let loop_item = catalogs.snapshot(other, false).unwrap();
            let factory = Query { kind: other.kind, ..Default::default() };
            assert_eq!(loop_item.catalog.project(&Default::default(), &factory).results.items[0].name, "Factory loop");
            let active = catalogs.snapshot(context, false).unwrap();
            let p = filters.apply(&active, q, FilterChange::Product(Some("Synth".into())));
            edit.send((p.effective.product, p.results.items.len())).unwrap();
        });
        let result = answer.recv_timeout(Duration::from_secs(5));
        release.wait();
        let (product, count) = result.expect("warm edit waited for SQLite");
        assert!(product.is_some());
        assert_eq!(count, 32);
    });
    while !reports.recv_timeout(Duration::from_secs(5)).unwrap().finished {}
    let new = catalogs.snapshot(context, false).unwrap();
    assert!(new.generation > old.generation);
    assert_eq!(new.catalog.project(&FilterSelection::default(), &q).results.items.len(), 65);
    assert_eq!(old.catalog.project(&FilterSelection::default(), &q).results.items.len(), 64);
}

#[test]
fn a_delayed_pre_removal_answer_cannot_restore_an_unavailable_snapshot() {
    let (jobs, _) = mpsc::channel();
    let (answers, received) = mpsc::channel();
    let mut browser = Browser { worker: Some((Arc::new(jobs), received)), asked: 1, ..Default::default() };
    let row = |uuid: &str| Item { path: "same.ens".into(), uuid: Some(uuid.into()), name: uuid.into(), ..Default::default() };
    let send = |items: Vec<Item>, generation| {
        answers
            .send((
                1,
                BrowserProjection { results: BrowserResults { items: items.into(), ..Default::default() }.into(), ..Default::default() },
                None,
                None,
                None,
                generation,
            ))
            .unwrap()
    };
    send(vec![row("A"), row("B")], 1);
    assert!(browser.poll());
    browser.selected = Some(1);
    browser.visibility.store(2, Ordering::Release);
    send(vec![row("A"), row("B")], 1);
    assert!(browser.waiting());
    assert!(browser.poll());
    assert!(browser.results.items.is_empty());
    send(vec![row("B")], 2);
    send(vec![row("A"), row("B")], 1);
    assert!(browser.poll());
    assert!(!browser.waiting());
    assert_eq!(browser.results.items.len(), 1);
    assert_eq!(browser.selected_item().unwrap().uuid.as_deref(), Some("B"));
}

#[test]
fn a_failed_category_switch_releases_the_previous_mk3_frame() {
    let (jobs, _requests) = mpsc::channel();
    let (answers, received) = mpsc::channel();
    let mut browser = Browser { worker: Some((Arc::new(jobs), received)), asked: 1, ..Default::default() };
    answers.send((1, BrowserProjection::default(), None, Some(Query::default()), None, 1)).unwrap();
    assert!(browser.poll());
    browser.filter_action(&BrowseAct::Kind(Kind::Instrument));
    assert!(browser.hold_mk3_category_frame(true));
    answers.send((browser.asked, BrowserProjection::default(), Some("read failed".into()), None, None, 1)).unwrap();
    assert!(browser.poll());
    assert!(!browser.hold_mk3_category_frame(true));
}

#[test]
fn a_reader_error_keeps_visible_results_until_their_source_is_revoked() {
    let (jobs, _) = mpsc::channel();
    let (answers, received) = mpsc::channel();
    let mut browser = Browser { worker: Some((Arc::new(jobs), received)), asked: 1, ..Default::default() };
    let item = Item { name: "Existing".into(), path: "existing.wav".into(), ..Default::default() };
    let projection =
        BrowserProjection { results: BrowserResults { items: vec![item].into(), ..Default::default() }.into(), ..Default::default() };
    answers.send((1, projection, None, Some(Query::default()), None, 1)).unwrap();
    assert!(browser.poll());
    browser.asked = 2;
    let failed = |request, generation| {
        answers.send((request, BrowserProjection::default(), Some("database is locked".into()), None, None, generation)).unwrap()
    };
    failed(2, 1);
    assert!(browser.poll());
    assert_eq!(browser.results.items[0].name, "Existing");
    assert_eq!(browser.error.as_deref(), Some("database is locked"));
    browser.visibility.store(2, Ordering::Release);
    browser.asked = 3;
    failed(3, 2);
    assert!(browser.poll());
    assert!(browser.results.items.is_empty());
    assert!(browser.projection.is_none());
}

#[test]
fn a_filter_edit_displaces_queued_catalog_notifications() {
    let (writer, pending) = mpsc::channel();
    writer.send(Job::CatalogChanged).unwrap();
    writer.send(Job::CatalogChanged).unwrap();
    writer.send(Job::Edit(7, Query::default(), super::FilterChange::Product(None))).unwrap();
    let (job, first, later) = split_query(Job::CatalogChanged, &pending);
    assert!(matches!(job, Job::Edit(7, ..)));
    assert!(first.is_empty());
    assert!(later.is_empty());
}

#[test]
fn queued_forget_cancels_the_scan_that_preceded_it() {
    let (jobs, queued) = mpsc::channel();
    jobs.send(Job::NativeScan(ScanRequest { generation: 1, discovery: Default::default(), manual: vec![] }, true)).unwrap();
    jobs.send(Job::Forget("removed".into())).unwrap();
    jobs.send(Job::Query(2, Query::default())).unwrap();
    let (_, first, later) = split_query(Job::Query(1, Query::default()), &queued);
    assert!(first.is_empty());
    assert!(matches!(later.as_slice(), [Job::NativeScan(..), Job::Forget(_)]));
}

#[test]
fn queued_reply_wakes_the_window_without_waiting_for_its_poll_timer() {
    let tmp = tempfile::tempdir().unwrap();
    let ctx = eframe::egui::Context::default();
    for _ in 0..3 {
        ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
    }
    let (wake, ready) = mpsc::channel();
    ctx.set_request_repaint_callback(move |request| {
        let _ = wake.send(request.delay);
    });
    let mut browser = Browser::default();
    browser.set_repaint_context(&ctx);
    browser.start(None, tmp.path().join("catalog.db"), Vec::new());
    assert_eq!(ready.recv_timeout(std::time::Duration::from_secs(5)).unwrap(), std::time::Duration::ZERO);
    assert!(browser.poll());
}

#[test]
fn failed_snapshot_read_retries_without_another_generation_change() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("library.db");
    let mut lib = Library::new(None, &path).unwrap();
    let context = BrowserContext { kind: Kind::Sound, user: true };
    lib.add_entry(Item { kind: Kind::Sound, user: true, name: "Restored".into(), path: "restored.mxsnd".into(), ..Default::default() });
    let generation = lib.browser_generation();
    let db = rusqlite::Connection::open(&path).unwrap();
    db.execute_batch("ALTER TABLE items RENAME TO temporarily_missing").unwrap();
    let (jobs, _events) = mpsc::channel();
    let jobs = Arc::new(jobs);
    let (progress, _reports) = mpsc::channel();
    let catalogs = catalog_worker::Catalogs::start(
        lib,
        Arc::downgrade(&jobs),
        move |report| {
            let _ = progress.send(report);
        },
        Arc::default(),
    );
    assert!(catalogs.snapshot(context, false).is_err(), "an incomplete snapshot was cached as an empty catalog");
    db.execute_batch("ALTER TABLE temporarily_missing RENAME TO items").unwrap();
    let restored = catalogs.snapshot(context, false).unwrap();
    assert_eq!(restored.generation, generation);
    let p = restored.catalog.project(&FilterSelection::default(), &Query { kind: context.kind, user: true, ..Default::default() });
    assert_eq!(p.results.items[0].name, "Restored");
}

#[test]
fn returning_to_a_safe_warm_context_after_a_newer_context_failed_clears_waiting() {
    let (jobs, _) = mpsc::channel();
    let (answers, received) = mpsc::channel();
    let mut browser = Browser { worker: Some((Arc::new(jobs), received)), asked: 1, ..Default::default() };
    answers.send((1, BrowserProjection::default(), Some("read failed".into()), None, None, 2)).unwrap();
    assert!(browser.poll());
    browser.refresh();
    assert!(browser.waiting());
    let rows = BrowserResults { items: vec![Item { name: "Retained".into(), ..Default::default() }].into(), ..Default::default() };
    let p = BrowserProjection { results: rows.into(), ..Default::default() };
    answers.send((2, p, None, None, None, 1)).unwrap();
    assert!(browser.poll());
    assert!(!browser.waiting());
    assert_eq!(browser.results.items[0].name, "Retained");
}

/// A scan finishing replays Quick Browse's search: the list is brought up to date, but
/// what was chosen since stays chosen.
#[test]
fn a_replayed_locate_keeps_a_selection_made_since() {
    let (jobs, _requests) = mpsc::channel();
    let (answers, received) = mpsc::channel();
    let mut browser = Browser { worker: Some((Arc::new(jobs), received)), asked: 1, ..Default::default() };
    let send = |names: &[&str], generation| {
        let items: Vec<_> =
            names.iter().map(|name| Item { name: (*name).into(), path: format!("{name}.wav").into(), ..Default::default() }).collect();
        let projection =
            BrowserProjection { results: BrowserResults { items: items.into(), ..Default::default() }.into(), ..Default::default() };
        answers.send((1, projection, None, None, Some("Located".into()), generation)).unwrap();
    };
    let selected = |browser: &Browser| browser.selected_item().map(|item| item.name.clone());
    send(&["Chosen", "Located"], 1);
    assert!(browser.poll());
    assert_eq!(selected(&browser).as_deref(), Some("Located"));
    browser.selected = Some(0);
    send(&["Added", "Chosen", "Located"], 2);
    assert!(browser.poll());
    assert_eq!(selected(&browser).as_deref(), Some("Chosen"));
}

#[test]
fn an_unchanged_scan_wakes_the_window_when_it_finishes() {
    assert_terminal_scan_wake(true, "Library refreshed (0 files)");
}

#[test]
fn a_reused_index_wakes_the_window_and_reports_discovery_issues() {
    assert_terminal_scan_wake(false, "Library index reused (1 issues): Fixture: discovery warning");
}

fn assert_terminal_scan_wake(force: bool, expected_status: &str) {
    use deckard_ni_content::DiscoveryReport;
    use std::time::{Duration, Instant};

    let tmp = tempfile::tempdir().unwrap();
    let ctx = eframe::egui::Context::default();
    let mut browser = Browser::default();
    browser.set_repaint_context(&ctx);
    browser.start(None, tmp.path().join("catalog.db"), vec![]);
    let deadline = Instant::now() + Duration::from_secs(5);
    while browser.scanning {
        browser.poll();
        assert!(Instant::now() < deadline, "initial scan did not finish");
        std::thread::sleep(Duration::from_millis(5));
    }
    // Fence the startup catalog reply before installing the wake listener.
    browser.refresh();
    browser.wait();
    assert!(!browser.waiting());
    for _ in 0..3 {
        ctx.run_ui(Default::default(), |_| {}).textures_delta.clear();
    }
    let (wake, ready) = mpsc::channel();
    ctx.set_request_repaint_callback(move |request| {
        if request.delay.is_zero() {
            let _ = wake.send(());
        }
    });

    let mut discovery = DiscoveryReport::default();
    if !force {
        discovery.issue("Fixture", "discovery warning");
    }
    browser.set_content_catalog(discovery, vec![], force);
    ready.recv_timeout(Duration::from_secs(5)).expect("scan completion should wake egui without a catalog reply");
    browser.poll();
    assert!(!browser.scanning);
    assert_eq!(browser.scan_status, expected_status);
}

#[test]
fn a_late_terminal_report_cannot_finish_a_replacement_scan() {
    use deckard_library::ScanProgress;

    let (progress, reports) = mpsc::channel();
    let mut browser = Browser { scan_progress: Some(reports), ..Default::default() };
    browser.rescan(vec![]);
    let previous = browser.scan_generation;
    browser.rescan(vec![]);
    progress
        .send(ScanProgress {
            generation: previous,
            finished: true,
            product_status: [("Previous".into(), "No supported content".into())].into(),
            ..Default::default()
        })
        .unwrap();
    browser.poll();
    assert!(browser.scanning);
    assert!(!browser.product_status.contains_key("Previous"));

    progress.send(ScanProgress { generation: browser.scan_generation, finished: true, ..Default::default() }).unwrap();
    browser.poll();
    assert!(!browser.scanning);
}
