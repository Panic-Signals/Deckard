//! Windows: WASAPI process loopback (Windows 10 2004, build 19041, or later).
//!
//! One app is one loopback client per process tree of its executable (summed by the
//! `Mixer`); All apps is one client that leaves out DECKARD's own tree. A capture
//! thread waits on the clients' event, drains their packets, and every 10 ms lets the
//! `Pump` fill silence (loopback sends nothing while nothing plays). Every 500 ms it
//! looks at the processes again, so an app that starts or quits mid-take is followed.
//! Clients are activated on a thread of their own, so a slow activation never holds up
//! the clients already running.

mod capture;
mod loopback;
mod sys;

use crate::book::AppBook;
use crate::windows_names::{app_id_of, display_name, is_supported};
use crate::{AppId, AppInfo, CaptureStream, DataFn, ErrorFn, Format, Target};
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Instant;

pub(crate) const NEEDS_NEWER_WINDOWS: &str = "App capture needs Windows 10 version 2004 or later";
/// What every client is asked for (AUTOCONVERTPCM converts to it).
pub(crate) const FORMAT: Format = Format { rate: 48_000, channels: 2 };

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
        thread::Builder::new().name("app-capture".into()).spawn(move || capture::run(target, data, error, &stop, ready_tx))
    };
    running.thread = Some(thread.map_err(|e| e.to_string())?);
    match ready_rx.recv() {
        Ok(Ok(())) => Ok((CaptureStream::new(running), FORMAT)),
        Ok(Err(e)) => Err(e),
        Err(_) => Err("App capture failed to start".into()),
    }
}

/// The capture's guard: dropping it stops the capture thread, which stops its clients
/// (within one 10 ms wait; an activation under way is left to finish on its own, its
/// wait for Windows capped at 5 s).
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
