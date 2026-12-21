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
use crate::pipewire_props::{NodeApp, is_audio_sink};
use crate::{AppInfo, CaptureStream, DataFn, ErrorFn, Format, Target};
use capture::Capture;
use session::{Handler, Pw, Session};
use std::ffi::{CStr, c_int};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// What every capture stream asks for (PipeWire converts to it).
pub(crate) const FORMAT: Format = Format { rate: 48_000, channels: 2 };
/// PipeWire runs, but another sound server (or none) plays the apps' audio.
const NOT_HANDLING_AUDIO: &str = "PipeWire isn't handling audio here";
/// How long listing waits for PipeWire to answer (it runs on the UI thread; a slower
/// answer gives the last list).
const LIST_WAIT: Duration = Duration::from_millis(500);

static BOOK: Mutex<Option<AppBook>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn apps_impl() -> Result<Vec<AppInfo>, String> {
    let fns = ffi::load()?;
    let (tx, rx) = mpsc::sync_channel(1);
    let session = Session::connect(
        fns,
        c"deckard-app-list",
        Box::new(List { sink: false, first: None, second: None, apps: Vec::new(), done: Some(tx) }),
    )?;
    let answer = rx.recv_timeout(LIST_WAIT);
    drop(session);
    let now = Instant::now();
    let mut book = lock(&BOOK);
    let live = match (answer, book.as_ref()) {
        (Ok(answer), _) => answer?,
        // Slow this time, but it has answered before: the last list.
        (Err(_), Some(book)) => return Ok(book.list(now)),
        (Err(_), None) => return Err("App capture failed (PipeWire didn't answer)".into()),
    };
    let book = book.get_or_insert_with(|| AppBook::new(std::process::id()));
    book.saw(&live, now);
    Ok(book.list(now))
}

/// The listing's handler: the app nodes there are, once two round trips have come back
/// (the first after every global, the second after the info of every node bound).
struct List {
    /// Whether an `Audio/Sink` node was seen: without one PipeWire isn't the sound server.
    sink: bool,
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

    fn global(&mut self, _pw: &Pw, _id: u32, _type: &CStr, props: &[(String, String)]) {
        self.sink |= is_audio_sink(props);
    }

    fn done(&mut self, pw: &Pw, seq: c_int) {
        if Some(seq) == self.first {
            self.second = Some(pw.sync());
        } else if Some(seq) == self.second
            && let Some(done) = self.done.take()
        {
            let answer = if self.sink { Ok(std::mem::take(&mut self.apps)) } else { Err(NOT_HANDLING_AUDIO.into()) };
            let _ = done.try_send(answer);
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
    let session = Arc::new(Session::connect(fns, c"deckard-app-capture", Box::new(Capture::new(target.clone(), tx)))?);
    // The guard before the thread, so a failure below takes the session down.
    let mut running = Running { session: Some(session.clone()), stop: Arc::new(AtomicBool::new(false)), timer: None };
    let timer = {
        let stop = running.stop.clone();
        thread::Builder::new().name("app-capture".into()).spawn(move || capture::pump(rx, data, error, &stop, &|| session.tick()))
    };
    running.timer = Some(timer.map_err(|e| e.to_string())?);
    Ok((CaptureStream::new(running), FORMAT))
}

/// The capture's guard: dropping it stops the timer (which holds the data callback and
/// a share of the session), then takes the session down: PipeWire's loop stops and the
/// streams go (no callback runs after).
struct Running {
    session: Option<Arc<Session>>,
    stop: Arc<AtomicBool>,
    timer: Option<JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.timer.take() {
            let _ = t.join();
        }
        self.session = None;
    }
}
