//! Sampling ▸ RECORD's App source: another application's audio (or all of them), from
//! `deckard_app_capture`. It goes through the recorder's `incoming` and `peaks` as an
//! interface's input does, so `Recorder::poll` treats it the same; it is never
//! monitored (the application is heard already).

use crate::layout::sampling::RecStatus;
use crate::layout::sampling::RecorderView;
use crate::recorder::{INCOMING_ROOM, Input, Recorder, SOURCE_APP, StartWith};
use deckard_app_capture::{ALL_APPS, AppId, AppInfo, Target};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

impl Recorder {
    /// Look up the applications that can be recorded (at most once a second).
    pub fn refresh_apps(&mut self) {
        if self.apps_at.is_some_and(|t| t.elapsed() < Duration::from_secs(1)) {
            return;
        }
        self.apps_at = Some(Instant::now());
        #[cfg(test)]
        let listed = match self.app_lister {
            Some(list) => list(),
            None => return,
        };
        #[cfg(not(test))]
        let listed = deckard_app_capture::apps();
        match listed {
            Ok(apps) => {
                merge_apps(&mut self.view.apps, apps);
                // Its own error goes; another cause's (shown since) stays.
                if let Some(e) = self.apps_error.take()
                    && self.view.error.as_ref() == Some(&e)
                {
                    self.view.error = None;
                }
            }
            Err(e) => {
                self.view.apps.clear();
                // Another cause's error stays.
                if self.view.error.is_none() {
                    self.view.error = Some(e.clone());
                    self.apps_error = Some(e);
                }
            }
        }
    }

    /// Each frame's part for the App source: show an error the capture told since, and
    /// look the applications up again while armed for a chosen one that isn't playing
    /// (otherwise the meter does, while the RECORD tab shows).
    pub(crate) fn poll_app(&mut self) {
        if let Some(e) = self.app_errors.lock().unwrap().take() {
            self.view.error = Some(e);
        }
        if self.view.status == RecStatus::Waiting && self.waiting_for().is_some() {
            self.refresh_apps();
        }
    }

    /// Start capturing the chosen application (or all of them); returns its rate.
    pub(crate) fn open_app(&mut self, _with: &StartWith) -> Result<u32, String> {
        let target = self.view.app.clone().map_or(Target::All, Target::App);
        // A new one per capture, so a closed capture's late error can't reach this one.
        self.app_errors = Arc::new(Mutex::new(None));
        let errors = self.app_errors.clone();
        let tell = move |e: String| *errors.lock().unwrap_or_else(|e| e.into_inner()) = Some(e);
        *self.incoming.lock().unwrap() = Vec::with_capacity(INCOMING_ROOM);
        self.peaks[0].store(0, Relaxed);
        self.peaks[1].store(0, Relaxed);
        #[cfg(test)]
        if let Some(open) = self.app_opener {
            let format = open(&target, Box::new(tell))?;
            self.stream = Some(Input::Fake);
            return Ok(format.rate);
        }
        // The channel count is known once it opens; until then nothing is kept.
        let channels = Arc::new(AtomicUsize::new(0));
        let sink = self.sink(channels.clone());
        let (stream, format) = deckard_app_capture::open(&target, sink, tell)?;
        channels.store(format.channels, Relaxed);
        self.stream = Some(Input::App(stream));
        Ok(format.rate)
    }

    /// The capture's callback for `channels`-channel frames: the meter's peaks, and the
    /// frames while recording (mono to both sides; past two channels, the first two).
    #[cfg_attr(not(test), allow(dead_code))]
    pub(crate) fn app_sink(&self, channels: usize) -> impl FnMut(&[f32]) + Send + 'static {
        self.sink(Arc::new(AtomicUsize::new(channels)))
    }

    fn sink(&self, channels: Arc<AtomicUsize>) -> impl FnMut(&[f32]) + Send + 'static {
        let (incoming, peaks, recording) = (self.incoming.clone(), self.peaks.clone(), self.recording.clone());
        move |data: &[f32]| {
            let n = channels.load(Relaxed);
            if n == 0 {
                return;
            }
            let mut pk = [f32::from_bits(peaks[0].load(Relaxed)), f32::from_bits(peaks[1].load(Relaxed))];
            let mut inc = if recording.load(Relaxed) { incoming.try_lock().ok() } else { None };
            for f in data.chunks_exact(n) {
                let (l, r) = (f[0], if n > 1 { f[1] } else { f[0] });
                pk[0] = pk[0].max(l.abs());
                pk[1] = pk[1].max(r.abs());
                if let Some(inc) = inc.as_mut() {
                    inc.push([l, r]);
                }
            }
            peaks[0].store(pk[0].to_bits(), Relaxed);
            peaks[1].store(pk[1].to_bits(), Relaxed);
        }
    }

    /// The info bar while waiting for a chosen application that isn't playing (named as
    /// the list names it, else by its id).
    pub(crate) fn waiting_for(&self) -> Option<String> {
        let v = &self.view;
        let id: &AppId = v.app.as_ref().filter(|_| v.source == SOURCE_APP)?;
        match v.apps.iter().find(|a| &a.id == id) {
            Some(a) if a.live => None,
            Some(a) => Some(format!("Waiting for {}...", a.name)),
            None => Some(format!("Waiting for {}...", id.0)),
        }
    }

    /// (Tests: list applications with `f` in place of `deckard_app_capture::apps`.)
    #[cfg(test)]
    pub(crate) fn with_app_lister(&mut self, f: fn() -> Result<Vec<deckard_app_capture::AppInfo>, String>) {
        self.app_lister = Some(f);
    }

    /// (Tests: open app captures with `f` in place of `deckard_app_capture::open`.)
    #[cfg(test)]
    pub(crate) fn with_app_opener(&mut self, f: fn(&Target, crate::recorder::AppErrorFn) -> Result<deckard_app_capture::Format, String>) {
        self.app_opener = Some(f);
    }
}

/// Take up a new listing, keeping the order the apps were first seen in: the APP
/// field's values are positions in `apps`, so one drawn before an app joined the list
/// still means the same app. Names and `live` are the listing's; an app it leaves out
/// goes (the ones after move up).
fn merge_apps(apps: &mut Vec<AppInfo>, listed: Vec<AppInfo>) {
    apps.retain(|a| listed.iter().any(|l| l.id == a.id));
    for l in listed {
        match apps.iter_mut().find(|a| a.id == l.id) {
            Some(a) => *a = l,
            None => apps.push(l),
        }
    }
}

/// The APP field's choices: their labels (All apps, then the applications, then the
/// chosen one if it has left the list), the one chosen, and each one's `RecParam::App`
/// value.
pub fn app_choices(v: &RecorderView) -> (Vec<String>, usize, Vec<i64>) {
    let mut labels = vec![ALL_APPS.to_string()];
    let mut values = vec![-1];
    labels.extend(v.apps.iter().map(|a| a.name.clone()));
    values.extend(0..v.apps.len() as i64);
    let at = match &v.app {
        None => 0,
        Some(id) => match v.apps.iter().position(|a| &a.id == id) {
            Some(i) => i + 1,
            None => {
                labels.push(id.0.clone());
                // Past the list: setting it keeps the choice.
                values.push(v.apps.len() as i64);
                labels.len() - 1
            }
        },
    };
    (labels, at, values)
}
