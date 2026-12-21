//! The capture thread, and the activator thread that starts its clients.

use super::loopback::Loopback;
use super::sys::{self, Owned};
use super::{FORMAT, failed};
use crate::mixer::Mixer;
use crate::pump::Pump;
use crate::windows_names::roots;
use crate::{DataFn, ErrorFn, Target};
use ::windows::Win32::Media::Audio::{
    PROCESS_LOOPBACK_MODE, PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
};
use ::windows::Win32::System::Threading::WaitForSingleObject;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

const TICK_MS: u32 = 10;
/// How often the capture thread looks for the target's processes coming and going.
const RELIST: Duration = Duration::from_millis(500);
/// How long a process whose client failed is left before it is tried again.
const RETRY: Duration = Duration::from_secs(5);
/// Frames of zeros for a packet marked silent (sent a chunk at a time).
const ZERO_FRAMES: usize = 1024;

struct Request {
    pid: u32,
    mode: PROCESS_LOOPBACK_MODE,
}

type Answer = (u32, Result<Loopback, String>);

/// The capture thread: start the clients, tell `open` how that went, then capture until
/// stopped. `open` fails only when no client started and one failed for a process that
/// is still there; the rest is told through `error`, once, and tried again later.
pub fn run(target: Target, data: DataFn, mut error: ErrorFn, stop: &AtomicBool, ready: SyncSender<Result<(), String>>) {
    let com = match sys::Com::init() {
        Ok(com) => com,
        Err(e) => {
            let _ = ready.send(Err(failed(e)));
            return;
        }
    };
    let _priority = sys::Priority::raise();
    let event = match sys::event() {
        Ok(event) => Arc::new(event),
        Err(e) => {
            let _ = ready.send(Err(failed(e)));
            return;
        }
    };
    let (requests, asked) = mpsc::channel::<Request>();
    let (answer, answers) = mpsc::channel::<Answer>();
    let activator = {
        let event = event.clone();
        thread::Builder::new().name("app-capture activator".into()).spawn(move || activate(&event, asked, answer))
    };
    // Not joined: on stop it finishes the activation under way (its wait for Windows is
    // capped at 5 s; setting up the client comes on top), finds no one to answer and
    // ends, dropping what it made. Requests still queued are never started.
    if let Err(e) = activator {
        let _ = ready.send(Err(e.to_string()));
        return;
    }
    let mut capture = Capture {
        target,
        event: event.clone(),
        requests,
        answers,
        want: Vec::new(),
        pending: Vec::new(),
        clients: Vec::new(),
        mixer: Mixer::new(FORMAT.channels),
        pump: Pump::new(FORMAT, data, Instant::now()),
        zeros: vec![0.0; ZERO_FRAMES * FORMAT.channels],
        retry_at: HashMap::new(),
        errors: Vec::new(),
        last_error: None,
    };
    let mut starting = Some(ready);
    let mut listed = Instant::now();
    capture.update(listed);
    loop {
        if capture.pending.is_empty()
            && let Some(ready) = starting.take()
        {
            let result = if capture.clients.is_empty() && !capture.errors.is_empty() { Err(capture.errors.remove(0)) } else { Ok(()) };
            let started = result.is_ok();
            if ready.send(result).is_err() || !started {
                return;
            }
        }
        if starting.is_none() {
            for e in capture.errors.drain(..) {
                if capture.last_error.as_ref() != Some(&e) {
                    capture.last_error = Some(e.clone());
                    error(e);
                }
            }
        }
        if stop.load(Ordering::Relaxed) {
            break;
        }
        // SAFETY: the event lives as long as `capture`, which holds it.
        unsafe { WaitForSingleObject(capture.event.0, TICK_MS) };
        let now = Instant::now();
        capture.drain(now);
        capture.pump.tick(now);
        capture.receive(now);
        if now.saturating_duration_since(listed) >= RELIST {
            listed = now;
            capture.update(now);
        }
    }
    // The clients go before COM (the activator keeps its own share of the event).
    drop(capture);
    drop(event);
    drop(com);
}

/// The activator thread: start each client asked for and hand it back.
fn activate(event: &Owned, asked: Receiver<Request>, answer: Sender<Answer>) {
    // Without COM every activation fails, and says so.
    let _com = sys::Com::init().ok();
    while let Ok(Request { pid, mode }) = asked.recv() {
        if answer.send((pid, Loopback::open(pid, mode, event.0))).is_err() {
            return;
        }
    }
}

/// What the capture thread owns.
struct Capture {
    target: Target,
    /// Set by every client when it has a packet.
    event: Arc<Owned>,
    requests: Sender<Request>,
    answers: Receiver<Answer>,
    /// The processes the target meant at the last look, each with its loopback mode.
    want: Vec<(u32, PROCESS_LOOPBACK_MODE)>,
    /// Processes whose client the activator is starting.
    pending: Vec<u32>,
    /// One client per process (tree), keyed by PID.
    clients: Vec<(u32, Loopback)>,
    mixer: Mixer,
    pump: Pump,
    zeros: Vec<f32>,
    /// Processes whose client failed, and when to try them again.
    retry_at: HashMap<u32, Instant>,
    /// Failures not yet told.
    errors: Vec<String>,
    /// The last error told, so a retry that fails the same way isn't told again.
    last_error: Option<String>,
}

impl Capture {
    /// The processes the target means right now; `None` when they can't be listed.
    fn look(&self) -> Option<Vec<(u32, PROCESS_LOOPBACK_MODE)>> {
        Some(match &self.target {
            Target::All => vec![(std::process::id(), PROCESS_LOOPBACK_MODE_EXCLUDE_TARGET_PROCESS_TREE)],
            Target::App(id) => {
                let procs = sys::processes().ok()?;
                roots(&procs, id).into_iter().map(|pid| (pid, PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE)).collect()
            }
        })
    }

    /// Is the process still there? (A failure for one that has gone is no error: the
    /// app quit.) DECKARD's own, for All apps, always is.
    fn alive(&self, pid: u32) -> bool {
        match &self.target {
            Target::All => true,
            Target::App(_) => sys::processes().map_or(true, |procs| procs.iter().any(|p| p.pid == pid)),
        }
    }

    /// Drop the clients of processes that have gone and ask for clients for new ones. A
    /// failed listing keeps what runs.
    fn update(&mut self, now: Instant) {
        let Some(want) = self.look() else {
            return;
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
        for &(pid, mode) in &want {
            let running = self.clients.iter().any(|(p, _)| *p == pid);
            if running || self.pending.contains(&pid) || self.retry_at.contains_key(&pid) {
                continue;
            }
            if self.requests.send(Request { pid, mode }).is_ok() {
                self.pending.push(pid);
            }
        }
        self.want = want;
    }

    /// Take the clients the activator has started (or failed to).
    fn receive(&mut self, now: Instant) {
        loop {
            let (pid, made) = match self.answers.try_recv() {
                Ok(answer) => answer,
                Err(TryRecvError::Empty) => return,
                // The activator has died: what it was starting won't come, so `open`
                // (waiting on the pending ones) isn't left waiting for ever.
                Err(TryRecvError::Disconnected) => {
                    for pid in std::mem::take(&mut self.pending) {
                        self.retry_at.insert(pid, now + RETRY);
                        self.errors.push("App capture failed (its activation thread stopped)".into());
                    }
                    return;
                }
            };
            self.pending.retain(|p| *p != pid);
            match made {
                // A client for a process that went while it started is dropped.
                Ok(client) if self.want.iter().any(|(p, _)| *p == pid) => {
                    self.mixer.add(pid);
                    self.clients.push((pid, client));
                }
                Ok(_) => {}
                Err(e) => self.failed(pid, e, now),
            }
        }
    }

    fn failed(&mut self, pid: u32, e: String, now: Instant) {
        self.retry_at.insert(pid, now + RETRY);
        if self.alive(pid) {
            self.errors.push(e);
        }
    }

    /// Pass every client's waiting packets through the mixer to the pump. A client that
    /// fails is dropped and tried again in 5 s; the failure is told unless its process
    /// has gone.
    fn drain(&mut self, now: Instant) {
        let mut i = 0;
        let mut all_well = !self.clients.is_empty();
        while i < self.clients.len() {
            let pid = self.clients[i].0;
            let Capture { clients, mixer, zeros, .. } = self;
            match clients[i].1.drain(zeros, &mut |d| mixer.push(pid, d, now)) {
                Ok(()) => i += 1,
                Err(e) => {
                    all_well = false;
                    self.clients.swap_remove(i);
                    self.mixer.remove(pid);
                    self.failed(pid, failed(e), now);
                }
            }
        }
        // Every client drained and nothing is failing or starting: an error told before
        // may be told again if it recurs.
        if all_well && self.retry_at.is_empty() && self.pending.is_empty() {
            self.last_error = None;
        }
        let Capture { mixer, pump, .. } = self;
        mixer.flush(now, &mut |d| pump.push(d, now));
    }
}
