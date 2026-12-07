//! macOS: Core Audio process taps (macOS 14.2+), read through a private aggregate device.
//!
//! The tap API is newer than DECKARD's deployment target (12.0), so its functions and
//! `CATapDescription` are looked up at run time. A worker rebuilds the tap when the
//! target's processes come and go; the `Pump` outlives the rebuilds, so the gap is
//! silence and the stream keeps its timing.

mod ffi;
mod list;
mod tap;

use crate::book::AppBook;
use crate::pump::Pump;
use crate::{AppId, AppInfo, CaptureStream, DataFn, ErrorFn, Format, Target};
use ffi::{OsStatus, PropertyAddress, TapFns};
use objc2::rc::autoreleasepool;
use objc2_foundation::{NSClassFromString, NSProcessInfo, ns_string};
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use tap::{Selection, Tap};

pub(crate) const NEEDS_NEWER_MACOS: &str = "App capture needs macOS 14.2 or later";
pub(crate) const PERMISSION_DENIED: &str =
    "DECKARD isn't allowed to record other apps' audio (System Settings > Privacy & Security > Screen & System Audio Recording)";
const TICK: Duration = Duration::from_millis(10);
/// How long a tap may hear only exact zeros while what it hears plays before that is
/// taken for a refused permission (macOS may then give silence rather than an error).
pub(crate) const NO_SIGNAL: Duration = Duration::from_secs(3);
/// How often the worker looks for that, while it hasn't heard anything.
const CHECK_EVERY: Duration = Duration::from_secs(1);

pub(crate) fn failed(status: OsStatus) -> String {
    format!("App capture failed (Core Audio error {})", ffi::status_text(status))
}

/// Process taps arrived in macOS 14.2.
pub(crate) fn is_supported(major: isize, minor: isize) -> bool {
    (major, minor) >= (14, 2)
}

/// The tap functions, if this Mac has them.
fn tap_fns() -> Result<TapFns, String> {
    let v = NSProcessInfo::processInfo().operatingSystemVersion();
    if !is_supported(v.majorVersion, v.minorVersion) || NSClassFromString(ns_string!("CATapDescription")).is_none() {
        return Err(NEEDS_NEWER_MACOS.into());
    }
    TapFns::load().ok_or_else(|| NEEDS_NEWER_MACOS.into())
}

static BOOK: Mutex<Option<AppBook>> = Mutex::new(None);

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn apps_impl() -> Result<Vec<AppInfo>, String> {
    tap_fns()?;
    let processes = list::processes().map_err(failed)?;
    // Playing (any process), or open but quiet (regular apps only: not every daemon that
    // has touched Core Audio), so a paused player can be chosen.
    let (live, idle): (Vec<_>, Vec<_>) = processes.into_iter().filter(|p| p.playing || p.regular).partition(|p| p.playing);
    let entries = |ps: Vec<list::Process>| -> Vec<(u32, AppId, String)> { ps.into_iter().map(|p| (p.pid as u32, p.id, p.name)).collect() };
    let now = Instant::now();
    let mut book = lock(&BOOK);
    let book = book.get_or_insert_with(|| AppBook::new(std::process::id()));
    book.saw(&entries(live), now);
    book.saw_idle(&entries(idle), now);
    Ok(book.list(now))
}

/// Whether a tap that started at `started` and has heard nothing but zeros (`!heard`)
/// while its processes play (`playing`) looks refused.
pub(crate) fn looks_refused(heard: bool, started: Instant, now: Instant, playing: bool) -> bool {
    !heard && playing && now.saturating_duration_since(started) >= NO_SIGNAL
}

/// The processes `target` means right now; `None` when it has none.
fn selection(target: &Target) -> Result<Option<Selection>, OsStatus> {
    Ok(match target {
        Target::All => Some(Selection::AllBut(list::own_object().into_iter().collect())),
        Target::App(id) => {
            let mut objects: Vec<u32> = list::processes()?.into_iter().filter(|p| &p.id == id).map(|p| p.object).collect();
            objects.sort_unstable();
            (!objects.is_empty()).then_some(Selection::Only(objects))
        }
    })
}

pub fn open_impl(target: &Target, data: DataFn, mut error: ErrorFn) -> Result<(CaptureStream, Format), String> {
    let fns = tap_fns()?;
    // Listen first, so a change while the first tap is made still reaches the worker.
    let (tx, rx) = mpsc::sync_channel::<Msg>(4);
    let listener = Listener::add(tx.clone())?;
    let current = selection(target).map_err(failed)?;
    // With nothing to tap yet, an empty tap still gives the format (and asks permission).
    let mut tap = Tap::create(fns, current.as_ref().unwrap_or(&Selection::Only(Vec::new())))?;
    let format = tap.format;
    let pump = Arc::new(Mutex::new(Pump::new(format, data, Instant::now())));
    let heard = Arc::new(AtomicBool::new(false));
    let tap = match current {
        Some(_) => {
            tap.start(pump.clone(), heard.clone())?;
            Some(tap)
        }
        None => None,
    };
    let started = tap.is_some().then(Instant::now);

    // From here the guard owns each part, so a failure below stops what has started.
    let mut running = Running { listener: Some(listener), tx, stop: Arc::new(AtomicBool::new(false)), timer: None, worker: None };
    let timer = {
        let (pump, stop) = (pump.clone(), running.stop.clone());
        thread::Builder::new().name("app-capture timer".into()).spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                thread::sleep(TICK);
                lock(&pump).tick(Instant::now());
            }
        })
    };
    running.timer = Some(timer.map_err(|e| e.to_string())?);
    let worker = {
        let target = target.clone();
        let mut w = Worker { fns, target, format, pump, tap, built: current, last_error: None, heard, started, told_silent: false };
        thread::Builder::new().name("app-capture worker".into()).spawn(move || w.run(rx, &mut error))
    };
    running.worker = Some(worker.map_err(|e| e.to_string())?);
    Ok((CaptureStream::new(running), format))
}

enum Msg {
    Changed,
    Stop,
}

/// Rebuilds the tap when the target's processes change.
struct Worker {
    fns: TapFns,
    target: Target,
    format: Format,
    pump: Arc<Mutex<Pump>>,
    tap: Option<Tap>,
    /// What the running tap hears (`None` when there is no tap).
    built: Option<Selection>,
    /// The last error told, so a retry that fails the same way isn't told again.
    last_error: Option<String>,
    /// Whether any tap of this capture has heard anything but exact zeros.
    heard: Arc<AtomicBool>,
    /// When the running tap started.
    started: Option<Instant>,
    /// Whether the silence was told (once per capture).
    told_silent: bool,
}

impl Worker {
    fn run(&mut self, rx: Receiver<Msg>, error: &mut ErrorFn) {
        loop {
            match rx.recv_timeout(CHECK_EVERY) {
                Ok(Msg::Changed) => {
                    // A burst of changes is one rebuild.
                    while let Ok(msg) = rx.try_recv() {
                        if let Msg::Stop = msg {
                            return;
                        }
                    }
                    autoreleasepool(|_| self.update(error));
                }
                Err(RecvTimeoutError::Timeout) => self.check_signal(error),
                Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Rebuild if the target's processes changed. A failed listing keeps the running
    /// tap; a failed build leaves no tap, so the next change tries again. The old tap
    /// feeds the pump until the new one is made, then makes way before it starts (the
    /// two never feed it at once).
    fn update(&mut self, error: &mut ErrorFn) {
        let Ok(want) = selection(&self.target) else {
            return;
        };
        if want == self.built {
            return;
        }
        let built = want.as_ref().map(|s| self.build(s));
        self.tap = None;
        self.built = None;
        let (Some(selection), Some(built)) = (want, built) else {
            return;
        };
        match built.and_then(|mut tap| tap.run().map(|()| tap)) {
            Ok(tap) => {
                self.tap = Some(tap);
                self.built = Some(selection);
                self.started = Some(Instant::now());
                self.last_error = None;
            }
            Err(e) => self.tell(e, error),
        }
    }

    fn tell(&mut self, e: String, error: &mut ErrorFn) {
        if self.last_error.as_ref() != Some(&e) {
            self.last_error = Some(e.clone());
            error(e);
        }
    }

    /// A tap that hears only exact zeros while what it hears plays: most likely the
    /// permission was refused (macOS gives silence then, not an error). Told once.
    fn check_signal(&mut self, error: &mut ErrorFn) {
        if self.told_silent || self.heard.load(Ordering::Relaxed) || self.tap.is_none() {
            return;
        }
        let (Some(started), Some(built)) = (self.started, &self.built) else {
            return;
        };
        let now = Instant::now();
        if now.saturating_duration_since(started) < NO_SIGNAL {
            return;
        }
        let playing = autoreleasepool(|_| match built {
            Selection::Only(objects) => list::any_playing(Some(objects), &[]),
            Selection::AllBut(except) => list::any_playing(None, except),
        });
        if looks_refused(self.heard.load(Ordering::Relaxed), started, now, playing) {
            self.told_silent = true;
            error(PERMISSION_DENIED.into());
        }
    }

    /// A tap for `selection`, ready to `run`.
    fn build(&self, selection: &Selection) -> Result<Tap, String> {
        let mut tap = Tap::create(self.fns, selection)?;
        if tap.format != self.format {
            return Err(format!("App capture stopped: the audio changed from {} Hz to {} Hz", self.format.rate, tap.format.rate));
        }
        tap.attach(self.pump.clone(), self.heard.clone())?;
        Ok(tap)
    }
}

const PROCESS_LIST: PropertyAddress = PropertyAddress::global(ffi::HARDWARE_PROCESS_OBJECT_LIST);

/// Hears the process list change and tells the worker; nothing more.
struct Listener {
    sender: *mut SyncSender<Msg>,
}

impl Listener {
    fn add(tx: SyncSender<Msg>) -> Result<Listener, String> {
        let sender = Box::into_raw(Box::new(tx));
        // SAFETY: the sender stays alive until `drop` removes the listener.
        let status = unsafe { ffi::AudioObjectAddPropertyListener(ffi::SYSTEM_OBJECT, &PROCESS_LIST, on_change, sender.cast()) };
        if status != 0 {
            // SAFETY: not registered, so ours alone.
            drop(unsafe { Box::from_raw(sender) });
            return Err(failed(status));
        }
        Ok(Listener { sender })
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        // SAFETY: the listener and sender registered in `add`.
        unsafe { ffi::AudioObjectRemovePropertyListener(ffi::SYSTEM_OBJECT, &PROCESS_LIST, on_change, self.sender.cast()) };
        // The sender is left allocated: a callback already in flight on the HAL's thread
        // may still use it after removal. Its send then fails harmlessly (the worker has
        // gone); a few bytes per capture opened.
    }
}

unsafe extern "C" fn on_change(_object: u32, _count: u32, _addresses: *const PropertyAddress, client: *mut c_void) -> OsStatus {
    // SAFETY: `client` is the Listener's sender.
    let tx = unsafe { &*client.cast::<SyncSender<Msg>>() };
    let _ = tx.try_send(Msg::Changed);
    0
}

/// The capture's guard: dropping it stops everything.
struct Running {
    listener: Option<Listener>,
    tx: SyncSender<Msg>,
    stop: Arc<AtomicBool>,
    timer: Option<JoinHandle<()>>,
    worker: Option<JoinHandle<()>>,
}

// SAFETY: the listener's pointer is a boxed sender, which is Send.
unsafe impl Send for Running {}

impl Drop for Running {
    fn drop(&mut self) {
        self.listener = None;
        let _ = self.tx.send(Msg::Stop);
        // The worker drops the tap: IO proc stopped, aggregate and tap destroyed.
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.timer.take() {
            let _ = t.join();
        }
    }
}
