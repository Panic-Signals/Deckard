//! Linux: PipeWire (0.3.48 or later), opened at run time, so DECKARD starts (and says
//! "PipeWire isn't running") where there is none.
//!
//! An app is every playback stream node (`Stream/Output/Audio`) with its
//! `application.name`; DECKARD's own (by `application.process.id`) are left out. A
//! capture links one capture stream to each of the target's nodes as they come and go,
//! and sums them (`Mixer`, keyed by node id); a timer thread feeds the `Pump`, which
//! fills silence while nothing plays.

mod capture;
mod ffi;
mod session;

use crate::book::AppBook;
use crate::pipewire_props::NodeApp;
use crate::{AppInfo, CaptureStream, DataFn, ErrorFn, Format, Target};
use capture::Capture;
use session::{Handler, Pw, Session};
use std::ffi::c_int;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// What every capture stream asks for (PipeWire converts to it).
pub(crate) const FORMAT: Format = Format { rate: 48_000, channels: 2 };
/// How long listing waits for PipeWire to answer.
const LIST_WAIT: Duration = Duration::from_secs(3);

static BOOK: Mutex<Option<AppBook>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn apps_impl() -> Result<Vec<AppInfo>, String> {
    let fns = ffi::load()?;
    let (tx, rx) = mpsc::sync_channel(1);
    let session =
        Session::connect(fns, c"deckard-app-list", Box::new(List { first: None, second: None, apps: Vec::new(), done: Some(tx) }))?;
    let answer = rx.recv_timeout(LIST_WAIT);
    drop(session);
    let live = answer.map_err(|_| "App capture failed (PipeWire didn't answer)".to_string())??;
    let now = Instant::now();
    let mut book = lock(&BOOK);
    let book = book.get_or_insert_with(|| AppBook::new(std::process::id()));
    book.saw(&live, now);
    Ok(book.list(now))
}

/// The listing's handler: the app nodes there are, once two round trips have come back
/// (the first after every global, the second after the info of every node bound).
struct List {
    first: Option<c_int>,
    second: Option<c_int>,
    apps: Vec<NodeApp>,
    done: Option<SyncSender<Result<Vec<NodeApp>, String>>>,
}

impl Handler for List {
    fn started(&mut self, pw: &Pw) {
        self.first = Some(pw.sync());
    }

    fn app_node(&mut self, _pw: &Pw, _node: u32, _serial: Option<&str>, app: &NodeApp) {
        self.apps.push(app.clone());
    }

    fn done(&mut self, pw: &Pw, seq: c_int) {
        if Some(seq) == self.first {
            self.second = Some(pw.sync());
        } else if Some(seq) == self.second
            && let Some(done) = self.done.take()
        {
            let _ = done.try_send(Ok(std::mem::take(&mut self.apps)));
        }
    }

    fn core_error(&mut self, _pw: &Pw, _res: c_int, message: &str) {
        if let Some(done) = self.done.take() {
            let _ = done.try_send(Err(format!("App capture failed (PipeWire: {message})")));
        }
    }
}

pub fn open_impl(target: &Target, data: DataFn, error: ErrorFn) -> Result<(CaptureStream, Format), String> {
    let fns = ffi::load()?;
    let (tx, rx) = mpsc::channel();
    // The guard first, so a failure below stops the thread it started.
    let mut running = Running { session: None, stop: Arc::new(AtomicBool::new(false)), timer: None };
    let timer = {
        let stop = running.stop.clone();
        thread::Builder::new().name("app-capture".into()).spawn(move || capture::pump(rx, data, error, &stop))
    };
    running.timer = Some(timer.map_err(|e| e.to_string())?);
    running.session = Some(Session::connect(fns, c"deckard-app-capture", Box::new(Capture::new(target.clone(), tx)))?);
    Ok((CaptureStream::new(running), FORMAT))
}

/// The capture's guard: dropping it stops PipeWire's loop and takes the streams down
/// (no callback runs after), then stops the timer.
struct Running {
    session: Option<Session>,
    stop: Arc<AtomicBool>,
    timer: Option<JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.session = None;
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.timer.take() {
            let _ = t.join();
        }
    }
}
