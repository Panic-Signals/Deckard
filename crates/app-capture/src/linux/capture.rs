//! Capture: one PipeWire capture stream per app node the target means, each linked to
//! that node. Their `process` callbacks (on PipeWire's real-time thread) only copy into
//! a lock-free ring; a timer thread drains the rings every 10 ms into the `Mixer` (keyed
//! by node id) and on to the `Pump`, which fills silence while nothing plays.
//!
//! A stream passes on nothing until the registry's links show it is fed by its target
//! and by nothing else. One still not linked to its target 3 s after connecting, or
//! linked from anything else (a session manager falling back to the microphone), is
//! taken down and told as "Couldn't connect to <app>'s audio"; so is one that fails
//! before it was ever linked right.

use super::FORMAT;
use super::ffi::{self, Fns, SpaDict, SpaDictItem, SpaHook, Stream, StreamEvents};
use super::session::{Handler, Pw};
use crate::mixer::Mixer;
use crate::pipewire_links::{Links, Verdict, link_nodes};
use crate::pipewire_pod::audio_format_f32;
use crate::pipewire_props::NodeApp;
use crate::pump::Pump;
use crate::ring::Ring;
use crate::{DataFn, ErrorFn, Target};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(10);
/// Each ring holds about a third of a second of 48 kHz stereo.
const RING_SAMPLES: usize = 1 << 15;
/// `EPIPE`: the server closed the connection.
const EPIPE: c_int = 32;
/// The timer lets the session look at its streams every this many ticks.
const LOOK_EVERY: u32 = 10;
/// How long a stream's error waits to be told: if its target's node goes meanwhile
/// (a browser tab paused), it was no failure.
const ERROR_GRACE: Duration = Duration::from_millis(500);

/// From the loop's thread to the timer.
pub enum Msg {
    Add(u32, Arc<Ring>),
    Remove(u32),
    Error(String),
    /// A stream is running, so an error told before may be told again if it recurs.
    Streaming,
}

/// The timer thread: rings → mixer → pump, every 10 ms, until stopped, and `look` every
/// 100 ms. Errors are told once each.
pub fn pump(rx: Receiver<Msg>, data: DataFn, mut error: ErrorFn, stop: &AtomicBool, look: &dyn Fn()) {
    let mut mixer = Mixer::new(FORMAT.channels);
    let mut pump = Pump::new(FORMAT, data, Instant::now());
    let mut rings: Vec<(u32, Arc<Ring>)> = Vec::new();
    let mut scratch = vec![0.0f32; 4096];
    let mut last_error: Option<String> = None;
    let mut ticks = 0u32;
    while !stop.load(Ordering::Relaxed) {
        thread::sleep(TICK);
        ticks += 1;
        if ticks.is_multiple_of(LOOK_EVERY) {
            look();
        }
        let now = Instant::now();
        while let Ok(msg) = rx.try_recv() {
            match msg {
                Msg::Add(node, ring) => {
                    mixer.add(node);
                    rings.push((node, ring));
                }
                Msg::Remove(node) => {
                    mixer.remove(node);
                    rings.retain(|(n, _)| *n != node);
                }
                Msg::Error(e) => {
                    if last_error.as_ref() != Some(&e) {
                        last_error = Some(e.clone());
                        error(e);
                    }
                }
                Msg::Streaming => last_error = None,
            }
        }
        for (node, ring) in &rings {
            loop {
                let n = ring.pop(&mut scratch);
                if n == 0 {
                    break;
                }
                mixer.push(*node, &scratch[..n], now);
            }
        }
        mixer.flush(now, &mut |d| pump.push(d, now));
        pump.tick(now);
    }
}

/// One capture stream and what its callbacks reach. Shared by the loop's thread
/// (`state_changed`, `Capture`) and the real-time thread (`process`); freed only by
/// `close`, when neither calls any more.
struct StreamData {
    fns: &'static Fns,
    stream: *mut Stream,
    hook: SpaHook,
    ring: Arc<Ring>,
    tx: Sender<Msg>,
    /// Fed by its target and nothing else: until then `process` passes nothing on.
    verified: AtomicBool,
    /// Used with the loop locked, never on the real-time thread.
    status: Mutex<Status>,
}

struct Status {
    /// When `pw_stream_connect` was called: the link wait counts from here.
    connected_at: Instant,
    /// It has been linked right at least once.
    linked: bool,
    /// A failure not yet told, and when it came.
    error: Option<(Instant, String)>,
}

impl StreamData {
    fn status(&self) -> MutexGuard<'_, Status> {
        self.status.lock().unwrap_or_else(|e| e.into_inner())
    }
}

struct Entry {
    /// From `Box::into_raw`.
    data: *mut StreamData,
    /// The app's name, for messages.
    name: String,
}

static STREAM_EVENTS: StreamEvents = StreamEvents {
    version: 0,
    destroy: None,
    state_changed: Some(on_state_changed),
    control_info: None,
    io_changed: None,
    param_changed: None,
    add_buffer: None,
    remove_buffer: None,
    process: Some(on_process),
    drained: None,
};

/// The session's handler for a capture: streams for the target's nodes.
pub struct Capture {
    target: Target,
    tx: Sender<Msg>,
    /// By target node id.
    streams: HashMap<u32, Entry>,
    links: Links,
}

// SAFETY: the stream pointers are used on the loop's thread, or with it stopped.
unsafe impl Send for Capture {}

impl Capture {
    pub fn new(target: Target, tx: Sender<Msg>) -> Capture {
        Capture { target, tx, streams: HashMap::new(), links: Links::default() }
    }

    fn wants(&self, app: &NodeApp) -> bool {
        match &self.target {
            Target::All => true,
            Target::App(id) => &app.1 == id,
        }
    }

    /// A capture stream linked to `node`, running.
    ///
    /// # Safety
    /// On the loop's thread (or with the loop locked); `pw.core` is live.
    unsafe fn open(&self, pw: &Pw, node: u32, serial: Option<&str>) -> Result<*mut StreamData, String> {
        let fns = pw.fns;
        let node_id = node.to_string();
        let mut props: Vec<(&CStr, CString)> = vec![
            (c"media.type", c"Audio".into()),
            (c"media.category", c"Capture".into()),
            (c"node.name", c"deckard-app-capture".into()),
            (c"node.passive", c"true".into()),
            // Never the default source in place of the target (WirePlumber 0.5).
            (c"node.dont-fallback", c"true".into()),
            // The target as 0.3.48 names it (a node id), and as later versions do (an
            // object serial, when the server gives one).
            (c"node.target", CString::new(node_id).unwrap_or_default()),
        ];
        if let Some(serial) = serial.and_then(|s| CString::new(s).ok()) {
            props.push((c"target.object", serial));
        }
        let items: Vec<SpaDictItem> = props.iter().map(|(k, v)| SpaDictItem { key: k.as_ptr(), value: v.as_ptr() }).collect();
        let dict = SpaDict { flags: 0, n_items: items.len() as u32, items: items.as_ptr() };
        // The pod, 8-byte aligned as SPA expects.
        let bytes = audio_format_f32(FORMAT.rate, FORMAT.channels as u32);
        let mut pod = vec![0u64; bytes.len().div_ceil(8)];
        // SAFETY: `pod` has room for every byte.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), pod.as_mut_ptr().cast::<u8>(), bytes.len()) };
        // SAFETY: the dictionary's strings outlive `pw_properties_new_dict`, which copies
        // them; `pw_stream_new` takes the properties; the stream's data is boxed and
        // outlives the stream (freed after `pw_stream_destroy`); the pod outlives
        // `pw_stream_connect`, which copies it.
        unsafe {
            let properties = (fns.properties_new_dict)(&dict);
            let stream = (fns.stream_new)(pw.core, c"DECKARD app capture".as_ptr(), properties);
            if stream.is_null() {
                return Err("App capture failed (PipeWire didn't make a stream)".into());
            }
            let data = Box::into_raw(Box::new(StreamData {
                fns,
                stream,
                hook: SpaHook::new(),
                ring: Arc::new(Ring::new(RING_SAMPLES, FORMAT.channels)),
                tx: self.tx.clone(),
                verified: AtomicBool::new(false),
                status: Mutex::new(Status { connected_at: Instant::now(), linked: false, error: None }),
            }));
            (fns.stream_add_listener)(stream, &raw mut (*data).hook, &STREAM_EVENTS, data.cast());
            let flags =
                ffi::STREAM_FLAG_AUTOCONNECT | ffi::STREAM_FLAG_MAP_BUFFERS | ffi::STREAM_FLAG_RT_PROCESS | ffi::STREAM_FLAG_DONT_RECONNECT;
            let mut params = [pod.as_ptr().cast::<ffi::Pod>()];
            (*data).status().connected_at = Instant::now();
            let res = (fns.stream_connect)(stream, ffi::DIRECTION_INPUT, ffi::ID_ANY, flags, params.as_mut_ptr(), 1);
            if res < 0 {
                close(data);
                return Err(format!("App capture failed (PipeWire error {})", -res));
            }
            Ok(data)
        }
    }
}

/// Take a stream down and free its data: disconnect it (which takes its node off the
/// real-time thread, synchronously), remove its listener, destroy it.
///
/// # Safety
/// `data` came from `Box::into_raw` in `Capture::open`, and is closed once; the loop is
/// locked or stopped.
unsafe fn close(data: *mut StreamData) {
    // SAFETY: as the caller promises: after the disconnect only this thread reaches the
    // stream's listener list.
    unsafe {
        let fns = (*data).fns;
        let stream = (*data).stream;
        (fns.stream_disconnect)(stream);
        ffi::hook_remove(&raw mut (*data).hook);
        (fns.stream_destroy)(stream);
        drop(Box::from_raw(data));
    }
}

impl Capture {
    /// Gate each stream on its links; take down the ones refused.
    ///
    /// # Safety
    /// The loop is locked (or this is its thread).
    unsafe fn verify(&mut self, pw: &Pw, now: Instant) {
        let mut refused = Vec::new();
        for (&node, entry) in &self.streams {
            // SAFETY: a live stream of ours.
            let data = unsafe { &*entry.data };
            let own = unsafe { (pw.fns.stream_get_node_id)(data.stream) };
            let own = (own != ffi::ID_INVALID).then_some(own);
            let since_connect = now.saturating_duration_since(data.status().connected_at);
            match self.links.verdict(node, own, since_connect) {
                Verdict::Good => {
                    data.status().linked = true;
                    data.verified.store(true, Ordering::Release);
                }
                Verdict::Wait => data.verified.store(false, Ordering::Release),
                Verdict::Refused => {
                    data.verified.store(false, Ordering::Release);
                    refused.push(node);
                }
            }
        }
        for node in refused {
            if let Some(entry) = self.streams.remove(&node) {
                // SAFETY: ours, closed once, the loop locked.
                unsafe { close(entry.data) };
                let _ = self.tx.send(Msg::Remove(node));
                let _ = self.tx.send(Msg::Error(format!("Couldn't connect to {}'s audio", entry.name)));
            }
        }
    }
}

impl Handler for Capture {
    fn app_node(&mut self, pw: &Pw, node: u32, serial: Option<&str>, app: &NodeApp) {
        if !self.wants(app) || self.streams.contains_key(&node) {
            return;
        }
        // SAFETY: called on the loop's thread, locked.
        match unsafe { self.open(pw, node, serial) } {
            Ok(data) => {
                self.streams.insert(node, Entry { data, name: app.2.clone() });
                // SAFETY: just made; freed only by `close`.
                let ring = unsafe { (*data).ring.clone() };
                let _ = self.tx.send(Msg::Add(node, ring));
            }
            Err(e) => {
                let _ = self.tx.send(Msg::Error(e));
            }
        }
    }

    fn node_gone(&mut self, _pw: &Pw, node: u32) {
        if let Some(entry) = self.streams.remove(&node) {
            // SAFETY: one of ours, closed once, on the loop's thread.
            unsafe { close(entry.data) };
            let _ = self.tx.send(Msg::Remove(node));
        }
    }

    fn global(&mut self, pw: &Pw, id: u32, type_: &CStr, props: &[(String, String)]) {
        if type_ == ffi::TYPE_LINK
            && let Some((output, input)) = link_nodes(props)
        {
            self.links.add(id, output, input);
            // SAFETY: on the loop's thread.
            unsafe { self.verify(pw, Instant::now()) };
        }
    }

    fn global_removed(&mut self, _pw: &Pw, id: u32) {
        self.links.remove(id);
    }

    fn tick(&mut self, pw: &Pw) {
        let now = Instant::now();
        // A stream's failure is told once it has waited out the grace: one whose
        // target went meanwhile was closed by `node_gone`, untold. One that fails
        // before it was ever linked right couldn't connect.
        for entry in self.streams.values() {
            // SAFETY: a live stream of ours; the loop is locked.
            let mut status = unsafe { (*entry.data).status() };
            if status.error.as_ref().is_some_and(|(at, _)| now.saturating_duration_since(*at) >= ERROR_GRACE)
                && let Some((_, e)) = status.error.take()
            {
                let e = if status.linked { e } else { format!("Couldn't connect to {}'s audio", entry.name) };
                let _ = self.tx.send(Msg::Error(e));
            }
        }
        // SAFETY: the loop is locked.
        unsafe { self.verify(pw, now) };
    }

    fn core_error(&mut self, _pw: &Pw, res: c_int, message: &str) {
        let e = if res == -EPIPE {
            "App capture stopped: PipeWire went away".to_string()
        } else {
            format!("App capture failed (PipeWire: {message})")
        };
        let _ = self.tx.send(Msg::Error(e));
    }
}

impl Drop for Capture {
    fn drop(&mut self) {
        for (_, entry) in self.streams.drain() {
            // SAFETY: ours, closed once; the session drops its handler with the loop
            // stopped.
            unsafe { close(entry.data) };
        }
    }
}

unsafe extern "C" fn on_state_changed(data: *mut c_void, _old: c_int, state: c_int, error: *const c_char) {
    // SAFETY: `data` is the stream's, alive until after `pw_stream_destroy`; the error is
    // NUL-terminated or null.
    let (data, error) = unsafe {
        let text = if error.is_null() { "unknown error".into() } else { CStr::from_ptr(error).to_string_lossy() };
        (&*data.cast::<StreamData>(), text)
    };
    let mut status = data.status();
    if state == ffi::STREAM_STATE_STREAMING {
        status.error = None;
        let _ = data.tx.send(Msg::Streaming);
    } else if state == ffi::STREAM_STATE_ERROR {
        // Told later, by `tick`, unless the target has gone by then.
        status.error = Some((Instant::now(), format!("App capture failed (PipeWire: {error})")));
    }
}

/// On PipeWire's real-time thread: copy the buffer into the ring, once the stream is
/// verified. No allocation, no locks.
unsafe extern "C" fn on_process(data: *mut c_void) {
    // SAFETY: `data` is the stream's; a dequeued buffer stays ours until queued back, and
    // its mapped data holds `chunk.size` bytes at `chunk.offset` (within `maxsize`).
    unsafe {
        let data = &*data.cast::<StreamData>();
        let b = (data.fns.stream_dequeue_buffer)(data.stream);
        if b.is_null() {
            return;
        }
        let buf = (*b).buffer;
        if !buf.is_null() && (*buf).n_datas > 0 && !(*buf).datas.is_null() {
            let d = &*(*buf).datas;
            if !d.data.is_null() && !d.chunk.is_null() {
                let chunk = &*d.chunk;
                let max = d.maxsize as usize;
                let offset = (chunk.offset as usize).min(max);
                let size = (chunk.size as usize).min(max - offset);
                let samples = d.data.cast::<u8>().add(offset).cast::<f32>();
                if samples.is_aligned() && data.verified.load(Ordering::Acquire) {
                    data.ring.push(std::slice::from_raw_parts(samples, size / 4));
                }
            }
        }
        (data.fns.stream_queue_buffer)(data.stream, b);
    }
}
