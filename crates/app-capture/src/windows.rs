//! Windows: WASAPI process loopback (Windows 10 2004, build 19041, or later).
//!
//! One app is one loopback client per process tree of its executable (summed by the
//! `Mixer`); All apps is one client that leaves out DECKARD's own tree. A capture
//! thread waits on the clients' event, drains their packets, and every 10 ms lets the
//! `Pump` fill silence (loopback sends nothing while nothing plays). Every 500 ms it
//! looks at the processes again, so an app that starts or quits mid-take is followed.

mod loopback;
mod sys;

use crate::book::AppBook;
use crate::mixer::Mixer;
use crate::pump::Pump;
use crate::windows_names::{app_id_of, display_name, is_supported, roots};
use crate::{AppId, AppInfo, CaptureStream, DataFn, ErrorFn, Format, Target};
use ::windows::Win32::Media::Audio::{
    PROCESS_LOOPBACK_MODE, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
};
use ::windows::Win32::System::Threading::WaitForSingleObject;
use loopback::Loopback;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub(crate) const NEEDS_NEWER_WINDOWS: &str = "App capture needs Windows 10 version 2004 or later";
/// What every client is asked for (AUTOCONVERTPCM converts to it).
pub(crate) const FORMAT: Format = Format { rate: 48_000, channels: 2 };
const TICK_MS: u32 = 10;
/// How often the capture thread looks for the target's processes coming and going.
const RELIST: Duration = Duration::from_millis(500);
/// How long a process whose client failed is left before it is tried again.
const RETRY: Duration = Duration::from_secs(5);
/// Frames of zeros for a packet marked silent (sent a chunk at a time).
const ZERO_FRAMES: usize = 1024;

pub(crate) fn failed(e: ::windows::core::Error) -> String {
    format!("App capture failed (Windows error 0x{:08X})", e.code().0 as u32)
}

fn check_supported() -> Result<(), String> {
    if is_supported(sys::build()) { Ok(()) } else { Err(NEEDS_NEWER_WINDOWS.into()) }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

struct Listing {
    book: AppBook,
    /// Executable path → name to show (reading the version resource once per path).
    names: HashMap<String, String>,
}

static LISTING: Mutex<Option<Listing>> = Mutex::new(None);

pub fn apps_impl() -> Result<Vec<AppInfo>, String> {
    check_supported()?;
    let _com = sys::Com::init().map_err(failed)?;
    let pids = sys::session_pids().map_err(failed)?;
    let now = Instant::now();
    let mut listing = lock(&LISTING);
    let listing = listing.get_or_insert_with(|| Listing { book: AppBook::new(std::process::id()), names: HashMap::new() });
    let mut live: Vec<(u32, AppId, String)> = Vec::new();
    for pid in pids {
        let Some(path) = sys::image_path(pid) else { continue };
        let name = listing.names.entry(path.clone()).or_insert_with(|| display_name(sys::description(&path).as_deref(), &path)).clone();
        live.push((pid, app_id_of(&path), name));
    }
    listing.book.saw(&live, now);
    Ok(listing.book.list(now))
}

pub fn open_impl(target: &Target, data: DataFn, error: ErrorFn) -> Result<(CaptureStream, Format), String> {
    check_supported()?;
    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), String>>(1);
    // The guard first, so a failure below stops the thread it started.
    let mut running = Running { stop: Arc::new(AtomicBool::new(false)), thread: None };
    let thread = {
        let (target, stop) = (target.clone(), running.stop.clone());
        thread::Builder::new().name("app-capture".into()).spawn(move || run(target, data, error, &stop, ready_tx))
    };
    running.thread = Some(thread.map_err(|e| e.to_string())?);
    match ready_rx.recv() {
        Ok(Ok(())) => Ok((CaptureStream::new(running), FORMAT)),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("App capture failed to start".into()),
    }
}

/// The capture thread: set up, tell `open` how that went, then capture until stopped.
fn run(target: Target, data: DataFn, mut error: ErrorFn, stop: &AtomicBool, ready: SyncSender<Result<(), String>>) {
    let com = match sys::Com::init() {
        Ok(com) => com,
        Err(e) => {
            let _ = ready.send(Err(failed(e)));
            return;
        }
    };
    let _priority = sys::Priority::raise();
    let event = match sys::event() {
        Ok(event) => event,
        Err(e) => {
            let _ = ready.send(Err(failed(e)));
            return;
        }
    };
    let mut capture = Capture {
        target,
        event: event.0,
        clients: Vec::new(),
        mixer: Mixer::new(FORMAT.channels),
        pump: Pump::new(FORMAT, data, Instant::now()),
        zeros: vec![0.0; ZERO_FRAMES * FORMAT.channels],
        retry_at: HashMap::new(),
        last_error: None,
    };
    let first = capture.update(Instant::now());
    let started = first.is_ok();
    if ready.send(first).is_err() || !started {
        return;
    }
    let mut listed = Instant::now();
    while !stop.load(Ordering::Relaxed) {
        // SAFETY: the event lives until this loop is over.
        unsafe { WaitForSingleObject(capture.event, TICK_MS) };
        let now = Instant::now();
        capture.drain(now);
        capture.pump.tick(now);
        if now.saturating_duration_since(listed) >= RELIST {
            listed = now;
            if let Err(e) = capture.update(now)
                && capture.last_error.as_ref() != Some(&e)
            {
                capture.last_error = Some(e.clone());
                error(e);
            }
        }
    }
    // The clients go before the event they signal, and before COM.
    drop(capture);
    drop(event);
    drop(com);
}

/// What the capture thread owns.
struct Capture {
    target: Target,
    /// Set by every client when it has a packet (`run` owns it).
    event: ::windows::Win32::Foundation::HANDLE,
    /// One client per process (tree), keyed by PID.
    clients: Vec<(u32, Loopback)>,
    mixer: Mixer,
    pump: Pump,
    zeros: Vec<f32>,
    /// Processes whose client failed, and when to try them again.
    retry_at: HashMap<u32, Instant>,
    /// The last error told, so a retry that fails the same way isn't told again.
    last_error: Option<String>,
}

impl Capture {
    /// The processes the target means right now, each with its loopback mode; `None`
    /// when they can't be listed.
    fn want(&self) -> Option<Vec<(u32, PROCESS_LOOPBACK_MODE)>> {
        Some(match &self.target {
            Target::All => vec![(std::process::id(), PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE)],
            Target::App(id) => {
                let procs = sys::processes().ok()?;
                roots(&procs, id).into_iter().map(|pid| (pid, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE)).collect()
            }
        })
    }

    /// Drop the clients of processes that have gone and start clients for new ones. A
    /// failed listing keeps what runs; a client that fails to start is tried again later.
    /// Returns the first failure.
    fn update(&mut self, now: Instant) -> Result<(), String> {
        let Some(want) = self.want() else {
            return Ok(());
        };
        self.retry_at.retain(|pid, at| *at > now && want.iter().any(|(p, _)| p == pid));
        let mut gone = Vec::new();
        self.clients.retain(|(pid, _)| {
            let keep = want.iter().any(|(p, _)| p == pid);
            if !keep {
                gone.push(*pid);
            }
            keep
        });
        for pid in gone {
            self.mixer.remove(pid);
        }
        let mut result = Ok(());
        for (pid, mode) in want {
            if self.clients.iter().any(|(p, _)| *p == pid) || self.retry_at.contains_key(&pid) {
                continue;
            }
            match Loopback::open(pid, mode, self.event) {
                Ok(client) => {
                    self.mixer.add(pid);
                    self.clients.push((pid, client));
                }
                Err(e) => {
                    self.retry_at.insert(pid, now + RETRY);
                    if result.is_ok() {
                        result = Err(e);
                    }
                }
            }
        }
        if result.is_ok() && !self.clients.is_empty() {
            self.last_error = None;
        }
        result
    }

    /// Pass every client's waiting packets through the mixer to the pump. A client that
    /// fails (its process quit, say) is dropped quietly; the next update starts it again
    /// if its process is still there.
    fn drain(&mut self, now: Instant) {
        let Capture { clients, mixer, pump, zeros, .. } = self;
        let mut i = 0;
        while i < clients.len() {
            let pid = clients[i].0;
            if clients[i].1.drain(zeros, &mut |d| mixer.push(pid, d, now)).is_err() {
                clients.swap_remove(i);
                mixer.remove(pid);
            } else {
                i += 1;
            }
        }
        mixer.flush(now, &mut |d| pump.push(d, now));
    }
}

/// The capture's guard: dropping it stops the thread, which stops its clients.
struct Running {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}
