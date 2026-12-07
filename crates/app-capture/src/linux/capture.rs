//! Capture: one PipeWire capture stream per app node the target means, each linked to
//! that node. Their `process` callbacks (on PipeWire's real-time thread) only copy into
//! a lock-free ring; a timer thread drains the rings every 10 ms into the `Mixer` (keyed
//! by node id) and on to the `Pump`, which fills silence while nothing plays.

use super::FORMAT;
use super::ffi::{self, Fns, SpaDict, SpaDictItem, SpaHook, Stream, StreamEvents};
use super::session::{Handler, Pw};
use crate::mixer::Mixer;
use crate::pipewire_pod::audio_format_f32;
use crate::pipewire_props::NodeApp;
use crate::pump::Pump;
use crate::ring::Ring;
use crate::{DataFn, ErrorFn, Target};
use std::collections::HashMap;
use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_millis(10);
/// Each ring holds about a third of a second of 48 kHz stereo.
const RING_SAMPLES: usize = 1 << 15;
/// `EPIPE`: the server closed the connection.
const EPIPE: c_int = 32;

/// From the loop's thread to the timer.
pub enum Msg {
    Add(u32, Arc<Ring>),
    Remove(u32),
    Error(String),
    /// A stream is running, so an error told before may be told again if it recurs.
    Streaming,
}

/// The timer thread: rings → mixer → pump, every 10 ms, until stopped. Errors are told
/// once each.
pub fn pump(rx: Receiver<Msg>, data: DataFn, mut error: ErrorFn, stop: &AtomicBool) {
    let mut mixer = Mixer::new(FORMAT.channels);
    let mut pump = Pump::new(FORMAT, data, Instant::now());
    let mut rings: Vec<(u32, Arc<Ring>)> = Vec::new();
    let mut scratch = vec![0.0f32; 4096];
    let mut last_error: Option<String> = None;
    while !stop.load(Ordering::Relaxed) {
        thread::sleep(TICK);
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
/// (`state_changed`) and the real-time thread (`process`); freed only after
/// `pw_stream_destroy` has returned, when neither calls any more.
struct StreamData {
    fns: &'static Fns,
    stream: *mut Stream,
    hook: SpaHook,
    ring: Arc<Ring>,
    tx: Sender<Msg>,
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
    /// By node id; each from `Box::into_raw`.
    streams: HashMap<u32, *mut StreamData>,
}

// SAFETY: the stream pointers are used on the loop's thread, or with it stopped.
unsafe impl Send for Capture {}

impl Capture {
    pub fn new(target: Target, tx: Sender<Msg>) -> Capture {
        Capture { target, tx, streams: HashMap::new() }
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
            }));
            (fns.stream_add_listener)(stream, &raw mut (*data).hook, &STREAM_EVENTS, data.cast());
            let flags =
                ffi::STREAM_FLAG_AUTOCONNECT | ffi::STREAM_FLAG_MAP_BUFFERS | ffi::STREAM_FLAG_RT_PROCESS | ffi::STREAM_FLAG_DONT_RECONNECT;
            let mut params = [pod.as_ptr().cast::<ffi::Pod>()];
            let res = (fns.stream_connect)(stream, ffi::DIRECTION_INPUT, ffi::ID_ANY, flags, params.as_mut_ptr(), 1);
            if res < 0 {
                close(data);
                return Err(format!("App capture failed (PipeWire error {})", -res));
            }
            Ok(data)
        }
    }
}

/// Destroy a stream (which stops its callbacks, the real-time one included), then free
/// its data.
///
/// # Safety
/// `data` came from `Box::into_raw` in `Capture::open`, and is closed once.
unsafe fn close(data: *mut StreamData) {
    // SAFETY: as the caller promises.
    unsafe {
        ((*data).fns.stream_destroy)((*data).stream);
        drop(Box::from_raw(data));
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
                self.streams.insert(node, data);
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
        if let Some(data) = self.streams.remove(&node) {
            // SAFETY: one of ours, closed once.
            unsafe { close(data) };
            let _ = self.tx.send(Msg::Remove(node));
        }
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
        for (_, data) in self.streams.drain() {
            // SAFETY: ours, closed once; the session drops its handler with the loop
            // stopped.
            unsafe { close(data) };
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
    if state == ffi::STREAM_STATE_ERROR {
        let _ = data.tx.send(Msg::Error(format!("App capture failed (PipeWire: {error})")));
    } else if state == ffi::STREAM_STATE_STREAMING {
        let _ = data.tx.send(Msg::Streaming);
    }
}

/// On PipeWire's real-time thread: copy the buffer into the ring. No allocation, no
/// locks.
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
                if samples.is_aligned() {
                    data.ring.push(std::slice::from_raw_parts(samples, size / 4));
                }
            }
        }
        (data.fns.stream_queue_buffer)(data.stream, b);
    }
}
