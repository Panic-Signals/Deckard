use super::*;

#[test]
fn additive_commits_do_not_restart_an_interactive_catalog_read() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lib = Library::new(None, &tmp.path().join("index.db")).unwrap();
    let context = BrowserContext { kind: Kind::Instrument, user: true };
    let query = Query { kind: context.kind, user: context.user, ..Default::default() };
    lib.add_entry(Item {
        kind: context.kind,
        user: context.user,
        path: tmp.path().join("existing.nksf"),
        name: "Existing".into(),
        ..Default::default()
    });
    let generation = lib.browser_generation();
    let active = Arc::new(Mutex::new(WarmCatalogs { generation, ..Default::default() }));
    let visibility = Arc::new(AtomicU64::default());
    let (writer, _requests) = mpsc::channel();
    let catalogs = Catalogs { send: writer, reader: None, active: active.clone(), visibility: visibility.clone() };
    let mut reads = 0;
    let first = catalogs
        .snapshot_with(context, true, |generation, allow_previous| {
            reads += 1;
            assert_eq!(reads, 1, "an additive commit must not restart the query");
            let snapshot = load(&mut lib, context, generation, allow_previous);
            invalidate(&active, generation + 1, false, &visibility);
            snapshot
        })
        .unwrap();
    assert_eq!(first.catalog.project(&Default::default(), &query).results.items.len(), 1);
    let second = catalogs.snapshot_with(context, false, |_, _| panic!("filter edit must use the previously loaded catalog")).unwrap();
    assert_eq!(second.generation, first.generation);
}

#[test]
fn consecutive_revocations_bound_retries_without_caching_an_unsafe_catalog() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lib = Library::new(None, &tmp.path().join("index.db")).unwrap();
    let context = BrowserContext { kind: Kind::Sound, user: true };
    let active = Arc::new(Mutex::new(WarmCatalogs { generation: 1, ..Default::default() }));
    let visibility = Arc::new(AtomicU64::default());
    let (writer, _requests) = mpsc::channel();
    let catalogs = Catalogs { send: writer, reader: None, active: active.clone(), visibility: visibility.clone() };
    let mut reads = 0;
    let error = catalogs
        .snapshot_with(context, true, |generation, allow_previous| {
            reads += 1;
            assert!(reads <= 2, "revocation churn must not block other jobs");
            let snapshot = load(&mut lib, context, generation, allow_previous);
            invalidate(&active, generation + 1, true, &visibility);
            snapshot
        })
        .err()
        .unwrap();
    assert!(error.generation < visibility.load(Ordering::Acquire));
    assert!(active.lock().unwrap().snapshots.is_empty());
}
use deckard_library::{FilterSelection, Item, Kind, Query, user::Root};

#[test]
fn failed_additive_replacement_keeps_complete_rows_until_the_source_recovers() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("library.db");
    let mut lib = Library::new(None, &path).unwrap();
    let context = BrowserContext { kind: Kind::OneShot, user: true };
    let q = Query { kind: context.kind, user: true, ..Default::default() };
    lib.add_entry(Item {
        kind: context.kind,
        user: true,
        path: tmp.path().join("existing.wav"),
        name: "Existing".into(),
        ..Default::default()
    });
    let slot = Arc::new(Mutex::new(WarmCatalogs { generation: lib.browser_generation(), ..Default::default() }));
    let (writer, _requests) = mpsc::channel();
    let floor = Arc::new(AtomicU64::default());
    let catalogs = Catalogs {
        send: writer,
        reader: Some(Mutex::new(lib.browser_catalog_reader().unwrap())),
        active: slot.clone(),
        visibility: floor.clone(),
    };
    let old = catalogs.snapshot(context, false).unwrap();
    let preparer = lib.browser_catalog_reader().unwrap();
    let visibility = lib.browser_visibility_generation();
    let root = tmp.path().join("scanned");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("new.wav"), b"RIFF").unwrap();
    lib.begin_scan(ScanRequest {
        generation: 1,
        discovery: Default::default(),
        manual: vec![Root { path: root, factory: false, product: None }],
    })
    .unwrap();
    while !lib.scan_step(64).unwrap().finished {}
    assert!(lib.browser_generation() > old.generation);
    assert_eq!(lib.browser_visibility_generation(), visibility);

    invalidate(&slot, lib.browser_generation(), false, &floor);
    let db = rusqlite::Connection::open(path).unwrap();
    db.execute_batch("ALTER TABLE items RENAME TO temporarily_missing").unwrap();
    let (events, _jobs) = mpsc::channel();
    let events = Arc::new(events);
    let (progress, reports) = mpsc::channel();
    let prep = start_preparation(Some(preparer), slot.clone(), Arc::downgrade(&events), move |report| {
        let _ = progress.send(report);
    });
    prep.send(Some(ScanProgress { finished: true, ..Default::default() })).unwrap();
    let report = reports.recv_timeout(std::time::Duration::from_secs(5)).unwrap();
    assert!(!report.issues.is_empty());
    let retained = catalogs.snapshot(context, true).unwrap();
    assert_eq!(retained.generation, old.generation);
    assert!(retained.error.is_some());
    assert_eq!(retained.catalog.project(&FilterSelection::default(), &q).results.items.len(), 1);
    db.execute_batch("ALTER TABLE temporarily_missing RENAME TO items").unwrap();
    let restored = catalogs.snapshot(context, true).unwrap();
    assert!(restored.error.is_none());
    assert_eq!(restored.catalog.project(&FilterSelection::default(), &q).results.items.len(), 2);
}

#[test]
fn removing_a_root_rejects_a_pre_removal_background_publication() {
    let tmp = tempfile::tempdir().unwrap();
    let mut lib = Library::new(None, &tmp.path().join("library.db")).unwrap();
    let context = BrowserContext { kind: Kind::Sound, user: true };
    lib.add_entry(Item {
        kind: context.kind,
        user: true,
        path: tmp.path().join("old.mxsnd"),
        name: "Retired".into(),
        ..Default::default()
    });
    let generation = lib.browser_generation();
    let old = lib.prepare_browser_catalogs().unwrap();
    let slot = Arc::new(Mutex::new(WarmCatalogs { generation, ..Default::default() }));
    assert!(publish_generation(&slot, generation, old.clone()));
    let floor = AtomicU64::default();
    lib.forget(tmp.path());
    invalidate(&slot, lib.browser_generation(), true, &floor);
    assert!(!publish_generation(&slot, generation, old));
    assert!(slot.lock().unwrap().snapshots.is_empty());
    assert_eq!(floor.load(Ordering::Acquire), lib.browser_visibility_generation());
}

#[test]
fn startup_serves_safe_reopened_rows_until_the_current_generation_publishes() {
    use std::time::Duration;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db");
    let root = dir.path().join("FM8");
    std::fs::create_dir(&root).unwrap();
    std::fs::write(root.join("First.nfm8"), b"fixture").unwrap();
    let mut lib = Library::new(None, &path).unwrap();
    let installation = deckard_ni_content::Installation::registered("fixture", "FM8", Some(root.clone()), None);
    let discovery = deckard_ni_content::DiscoveryReport {
        installations: vec![installation],
        complete_sources: vec!["fixture".into()],
        ..Default::default()
    };
    let scan = |lib: &mut Library| {
        lib.begin_scan(ScanRequest { generation: 1, discovery: discovery.clone(), manual: vec![] }).unwrap();
        while !lib.scan_step(64).unwrap().finished {}
    };
    scan(&mut lib);
    lib.prepare_browser_catalogs().unwrap();
    std::fs::write(root.join("Second.nfm8"), b"fixture").unwrap();
    scan(&mut lib);
    drop(lib);

    let lib = Library::new(None, &path).unwrap();
    let gate = rusqlite::Connection::open(path).unwrap();
    // Delay the builder's publication transaction, as if a scan owned the writer.
    gate.execute_batch("BEGIN IMMEDIATE").unwrap();
    let (events, jobs) = mpsc::channel();
    let events = Arc::new(events);
    let (progress, _) = mpsc::channel();
    let catalogs = Catalogs::start(
        lib,
        Arc::downgrade(&events),
        move |report| {
            let _ = progress.send(report);
        },
        Arc::default(),
    );
    let context = BrowserContext { kind: Kind::Instrument, user: false };
    let q = Query { kind: context.kind, ..Default::default() };
    let mut filters = super::super::BrowserFilters::default();
    let previous = catalogs.snapshot(context, true).unwrap();
    assert_eq!(filters.project(&previous, &q).results.items.len(), 1);
    gate.execute_batch("ROLLBACK").unwrap();
    assert!(matches!(jobs.recv_timeout(Duration::from_secs(5)).unwrap(), Job::CatalogChanged));
    let current = catalogs.snapshot(context, true).unwrap();
    assert!(current.generation > previous.generation);
    assert_eq!(filters.project(&current, &q).results.items.len(), 2);
}

#[test]
fn a_later_scan_error_reports_progress_committed_inside_the_throttle_interval() {
    let scan = PausedScan::start(true);
    scan.resume.send(()).unwrap();
    let report = scan.reports.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(report.finished, "the error must bypass the progress throttle");
    assert_eq!(report.generation, 1);
    assert!(report.issues.iter().any(|issue| issue.contains("second root failed")));
    assert_eq!(report.product_status.get(&scan.alpha).map(String::as_str), Some("No supported content"));
    assert_ne!(report.product_status.get(&scan.beta).map(String::as_str), Some("No supported content"));
}

#[test]
fn forgetting_a_root_finishes_the_scan_with_the_last_committed_progress() {
    let scan = PausedScan::start(false);
    let (done, completion) = mpsc::channel();
    scan.catalogs.send.send(Request::Write(Job::Forget(scan.dir.path().join("Removed")), done)).unwrap();
    scan.resume.send(()).unwrap();
    completion.recv_timeout(Duration::from_secs(5)).unwrap();
    let report = scan.reports.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(report.finished);
    assert_eq!(report.generation, 1);
    assert_eq!(report.product_status.get(&scan.alpha).map(String::as_str), Some("No supported content"));
    let snapshot = scan.catalogs.snapshot(BrowserContext { kind: Kind::OneShot, user: true }, false).unwrap();
    assert!(snapshot.catalog.project(&Default::default(), &Query { user: true, ..Default::default() }).results.items.is_empty());
}

#[test]
fn replacing_a_parked_scan_reports_only_the_new_generations_progress() {
    let scan = PausedScan::start(false);
    scan.catalogs.scan(ScanRequest { generation: 2, discovery: Default::default(), manual: vec![] }, true);
    scan.resume.send(()).unwrap();
    let report = scan.reports.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(report.finished);
    assert_eq!(report.generation, 2);
    assert!(report.product_status.is_empty());
    assert!(report.issues.is_empty());
}

struct PausedScan {
    catalogs: Catalogs,
    _jobs: Arc<mpsc::Sender<Job>>,
    reports: mpsc::Receiver<ScanProgress>,
    resume: mpsc::Sender<()>,
    alpha: String,
    beta: String,
    dir: tempfile::TempDir,
}

impl PausedScan {
    fn start(fail_second_root: bool) -> Self {
        use deckard_ni_content::{DiscoveryReport, Installation};
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("index.db");
        let mut lib = Library::new(None, &db_path).unwrap();
        lib.add_entry(Item {
            kind: Kind::OneShot,
            user: true,
            path: dir.path().join("Removed/old.wav"),
            name: "Removed".into(),
            ..Default::default()
        });
        let db = rusqlite::Connection::open(db_path).unwrap();
        if fail_second_root {
            db.execute_batch("CREATE TRIGGER fail_second BEFORE INSERT ON native_scan_status WHEN (SELECT count(*) FROM native_scan_status)>0 BEGIN SELECT raise(ABORT,'second root failed'); END;").unwrap();
        }
        let [alpha, beta] = ["Alpha", "Beta"].map(|name| {
            let path = dir.path().join(name);
            std::fs::create_dir(&path).unwrap();
            // Neither root can finish in its first scan step, irrespective of the machine's speed.
            for i in 0..90 {
                std::fs::write(path.join(format!("{i}.txt")), []).unwrap();
            }
            Installation::registered("fixture", name, Some(path), None)
        });
        let (alpha_id, beta_id) = (alpha.id.clone(), beta.id.clone());
        let discovery =
            DiscoveryReport { installations: vec![alpha, beta], complete_sources: vec!["fixture".into()], ..Default::default() };
        let (jobs, _) = mpsc::channel();
        let jobs = Arc::new(jobs);
        let (publish, reports) = mpsc::channel();
        let (committed, parked) = mpsc::channel();
        let (resume, release) = mpsc::channel();
        let now = Instant::now();
        let paused = std::cell::Cell::new(false);
        let catalogs = Catalogs::start_with_scan_clock(
            lib,
            Arc::downgrade(&jobs),
            move |report| {
                let _ = publish.send(report);
            },
            Arc::default(),
            move || {
                if !paused.get() && db.query_row("SELECT count(*) FROM native_scan_status", [], |row| row.get::<_, i64>(0)).unwrap() == 1 {
                    paused.set(true);
                    committed.send(()).unwrap();
                    release.recv_timeout(Duration::from_secs(5)).unwrap();
                }
                now
            },
        );
        catalogs.scan(ScanRequest { generation: 1, discovery, manual: vec![] }, true);
        let initial = reports.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(!initial.finished);
        assert_eq!(initial.product_status.get(&alpha_id).map(String::as_str), Some("Indexing…"));
        parked.recv_timeout(Duration::from_secs(5)).unwrap();
        Self { catalogs, _jobs: jobs, reports, resume, alpha: alpha_id, beta: beta_id, dir }
    }
}
