//! Discovery runs independently of browser opening and indexing.
use deckard_engine::SampleCache;
use deckard_ni_content::{DiscoveryReport, DiscoveryRequest};
use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};
#[derive(Clone)]
pub struct CatalogSnapshot {
    pub revision: u64,
    pub report: DiscoveryReport,
}

struct SampleRetry {
    doc: deckard_doc::Shared,
    revision: u64,
    ready: mpsc::Receiver<deckard_engine::PreloadedSamples>,
}

#[derive(Default)]
pub struct NiLibrary {
    pub snapshot: Option<CatalogSnapshot>,
    pub status: String,
    worker: Option<(mpsc::Sender<(u64, Vec<PathBuf>)>, mpsc::Receiver<CatalogSnapshot>)>,
    requested: u64,
    force_pending: bool,
    last: Option<Instant>,
    sample_retry: Option<SampleRetry>,
}
impl NiLibrary {
    pub fn refresh(&mut self, prefixes: Vec<PathBuf>, force: bool) {
        if !force && self.last.is_some_and(|t| t.elapsed() < Duration::from_secs(5)) {
            return;
        }
        if self.worker.is_none() {
            let (tx, rx) = mpsc::channel::<(u64, Vec<PathBuf>)>();
            let (done, ready) = mpsc::channel();
            std::thread::Builder::new()
                .name("ni-catalog".into())
                .spawn(move || {
                    let mut previous: DiscoveryReport = Default::default();
                    while let Ok(mut job) = rx.recv() {
                        while let Ok(next) = rx.try_recv() {
                            job = next;
                        }
                        let mut report = match DiscoveryRequest::from_environment(job.1.clone()) {
                            Ok(request) => deckard_ni_content::discover(&request),
                            Err(error) => {
                                let mut r = deckard_ni_content::discover(&DiscoveryRequest {
                                    explicit_wine_prefixes: job.1,
                                    env_wine_prefix: std::env::var_os("WINEPREFIX").map(Into::into),
                                    home: std::env::var_os("HOME").map(Into::into).unwrap_or_default(),
                                    ..Default::default()
                                });
                                r.sources = None;
                                r.issue("configuration", error);
                                r
                            }
                        };
                        for old in &previous.installations {
                            if !report.complete_sources.contains(&old.source)
                                && report.sources.as_ref().is_none_or(|sources| sources.contains(&old.source))
                                && !report.installations.iter().any(|i| i.id == old.id)
                            {
                                report.installations.push(old.clone());
                            }
                        }
                        previous = report.clone();
                        // Normalize provider ordering before publishing a revision.
                        report.complete_sources.sort();
                        report.complete_sources.dedup();
                        crate::plugin_pictures::set_content_catalog(job.0, &deckard_ni_content::select_installations(&report));
                        crate::browser::set_content_catalog(job.0, &deckard_ni_content::select_installations(&report));
                        if done.send(CatalogSnapshot { revision: job.0, report }).is_err() {
                            break;
                        }
                    }
                })
                .expect("NI catalog worker");
            self.worker = Some((tx, ready));
        }
        self.requested += 1;
        self.force_pending |= force;
        self.last = Some(Instant::now());
        self.status = "Discovering installed libraries…".into();
        let _ = self.worker.as_ref().unwrap().0.send((self.requested, prefixes));
    }
    pub fn started(&self) -> bool {
        self.worker.is_some()
    }
    pub fn pending(&self) -> bool {
        self.snapshot.as_ref().is_none_or(|s| s.revision != self.requested)
    }
    pub fn poll(&mut self) -> Option<(CatalogSnapshot, bool)> {
        let (_, rx) = self.worker.as_ref()?;
        let mut latest = None;
        while let Ok(s) = rx.try_recv() {
            if s.revision == self.requested {
                latest = Some(s);
            }
        }
        let s = latest?;
        self.status = format!("{} installed libraries", deckard_ni_content::select_installations(&s.report).len());
        self.snapshot = Some(s.clone());
        Some((s, std::mem::take(&mut self.force_pending)))
    }
}
impl crate::App {
    pub(crate) fn refresh_native_libraries(&mut self, force: bool) {
        #[cfg(not(test))]
        self.ni_library.refresh(self.settings.ni_wine_prefixes.clone(), force);
        #[cfg(test)]
        let _ = force; // GUI fixtures must never discover/write the real user's library.
    }
    pub(crate) fn poll_native_libraries(&mut self, ctx: &eframe::egui::Context) {
        if !self.ni_library.started() {
            return;
        }
        if let Some((snapshot, force)) = self.ni_library.poll() {
            let roots = deckard_ni_content::select_installations(&snapshot.report)
                .into_iter()
                .filter(|i| i.availability == deckard_ni_content::Availability::Available)
                .filter_map(|i| i.root)
                .collect::<Vec<_>>();
            self.samples.set_installed_content(snapshot.revision, &roots);
            self.remember_libraries();
            self.connect_library_browser();
            let manual = self.library_roots();
            self.browser.set_content_catalog(snapshot.report, manual, force);
            self.retry_project_samples();
            ctx.request_repaint();
        }
        if let Some(retry) = self.ni_library.sample_retry.take() {
            match retry.ready.try_recv() {
                Ok(samples) => {
                    if self.doc.as_ref().is_some_and(|doc| std::rc::Rc::ptr_eq(doc, &retry.doc)) {
                        if retry.doc.borrow().revision() != retry.revision {
                            self.retry_project_samples();
                        } else if self.samples.apply_sample_refresh(samples) {
                            self.seen_revision = retry.revision.wrapping_sub(1);
                            self.built = None;
                            self.waveform = None;
                        }
                    }
                }
                Err(mpsc::TryRecvError::Empty) => self.ni_library.sample_retry = Some(retry),
                Err(mpsc::TryRecvError::Disconnected) => {}
            }
        }
        if self.ni_library.pending() || self.ni_library.sample_retry.is_some() || self.browser.scanning {
            ctx.request_repaint_after(Duration::from_millis(30));
        }
    }

    pub(crate) fn toggle_library_browser(&mut self) {
        self.browser.open = !self.browser.open;
        if self.browser.open {
            self.refresh_native_libraries(false);
            self.connect_library_browser();
        }
    }

    fn connect_library_browser(&mut self) {
        if !self.browser.started()
            && let Some(own) = crate::menu::settings_dir().map(|dir| dir.join("library.db3"))
        {
            self.browser.connect(deckard_library::ni::default_path(), own, None);
        }
    }

    /// A project may already be playing when discovery finishes. Recheck its sample paths on a worker.
    fn retry_project_samples(&mut self) {
        let Some(doc) = &self.doc else { return };
        let revision = doc.borrow().revision();
        let refs = SampleCache::project_sample_refs(&doc.borrow().project().groups);
        let path = self.path.clone();
        let known = self.samples.known_sample_state();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            let samples = SampleCache::refresh_project_samples(refs, path.as_deref(), &known);
            let _ = tx.send(samples);
        });
        self.ni_library.sample_retry = Some(SampleRetry { doc: doc.clone(), revision, ready: rx });
    }
}

#[cfg(test)]
#[path = "ni_library_sample_tests.rs"]
mod sample_retry_tests;
