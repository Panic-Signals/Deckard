//! Automatic ASIO driver watch and wake-from-sleep recovery.
//!
//! When the computer sleeps or a USB audio interface (such as a Behringer UMC) re-enumerates
//! on wake, the ASIO driver often isn't ready the instant the app resumes. Rather than giving
//! up after a few synchronous UI-thread tries, we:
//!
//! 1. Listen for OS power-resume (`WM_POWERBROADCAST`) and device-arrival (`WM_DEVICECHANGE`)
//!    events on Windows, plus cross-platform wall-clock vs monotonic-clock sleep jumps.
//! 2. Probe the configured ASIO driver on a background thread so the UI never freezes.
//! 3. Retry with stepped backoff (never permanently giving up) and immediately reset the
//!    backoff whenever the system wakes or USB devices change.
//! 4. Release any idle WASAPI fallback stream before switching back to ASIO (and once per
//!    wake cycle if a probe fails while an idle fallback holds a device open).

use crate::{App, open_system_output, set_up_output};
use deckard_engine::devices::{self, ASIO_BUILT, AudioDriver};
use deckard_engine::output::Output;
use eframe::egui;
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::time::{Duration, Instant, SystemTime};

/// Least time between honoring consecutive driver-initiated ASIO reset requests.
pub(crate) const ASIO_REOPEN_GAP: Duration = Duration::from_secs(5);

/// Stepped backoff between background ASIO readiness probes (seconds).
/// Never permanently stops: stays at 15 s until a wake/device-change event resets it to 2 s.
const RETRY_DELAYS_SECS: [u64; 7] = [2, 3, 4, 5, 8, 10, 15];

/// Safety-net UI poll interval while a background ASIO probe is running (the worker also
/// calls `ctx.request_repaint()` immediately on completion).
const PROBE_POLL_GAP: Duration = Duration::from_millis(100);

/// Wall-clock vs monotonic-clock drift that indicates the OS suspended.
const SLEEP_JUMP_THRESHOLD: Duration = Duration::from_secs(3);

/// Delay before attempt `tries` (0-indexed: 0 is the first retry after fallback or wake).
pub(crate) fn retry_delay(tries: u32) -> Duration {
    let idx = (tries as usize).min(RETRY_DELAYS_SECS.len() - 1);
    Duration::from_secs(RETRY_DELAYS_SECS[idx])
}

struct ProbeInFlight {
    driver: String,
    rx: Receiver<Result<(), String>>,
    released_idle_fallback: bool,
}

struct RetryState {
    /// When the last retry finished (or when fallback started / was reset).
    last: Instant,
    /// Number of completed failed probe attempts since the last reset.
    tries: u32,
    /// Whether we already tried one clean-slate probe with the idle WASAPI fallback closed
    /// during this fallback/wake cycle (in case WASAPI held the USB audio interface open).
    tried_without_fallback: bool,
    /// Background readiness probe currently in flight, if any.
    probe: Option<ProbeInFlight>,
}

/// Per-`App` state for ASIO reset watching and wake-from-sleep retry.
pub(crate) struct AsioWatch {
    /// The ASIO fallback reason last shown on the status line.
    pub(crate) fallback_told: Option<String>,
    /// Driver asked for its streams to be reopened (`Output::take_invalidated`).
    reopen_due: bool,
    /// When `reopen_due` was last acted on.
    reopened: Option<Instant>,
    /// Active retry schedule while ASIO is wanted and in fallback.
    retry: Option<RetryState>,
    /// Last observed OS wake/device-change event generation.
    seen_system_gen: u64,
    /// Previous `(Instant, SystemTime)` pair for cross-platform sleep-jump detection.
    last_clocks: Option<(Instant, SystemTime)>,
    /// Test-only probe hook to avoid loading real ASIO drivers in unit tests.
    #[cfg(test)]
    pub(crate) probe_hook: Option<std::sync::Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>>,
}

impl Default for AsioWatch {
    fn default() -> Self {
        Self {
            fallback_told: None,
            reopen_due: false,
            reopened: None,
            retry: None,
            seen_system_gen: system_events::generation(),
            last_clocks: None,
            #[cfg(test)]
            probe_hook: None,
        }
    }
}

impl AsioWatch {
    /// Drop retry state (when the output is explicitly closed/reopened or ASIO succeeds).
    pub(crate) fn clear_retry(&mut self) {
        self.retry = None;
    }

    /// True while a background probe temporarily closed an idle WASAPI fallback output.
    pub(crate) fn holding_for_probe(&self) -> bool {
        self.retry.as_ref().and_then(|r| r.probe.as_ref()).is_some_and(|p| p.released_idle_fallback)
    }

    /// Whether a background probe is currently running (useful for UI status).
    pub(crate) fn probing(&self) -> bool {
        self.retry.as_ref().is_some_and(|r| r.probe.is_some())
    }

    /// Reset backoff on system wake or USB device change so recovery runs quickly.
    /// Does not push back an already-imminent first retry (`tries == 0`), avoiding
    /// starvation during a burst of `DBT_DEVNODES_CHANGED` notifications.
    pub(crate) fn note_system_event(&mut self, now: Instant) {
        if let Some(r) = &mut self.retry {
            r.tried_without_fallback = false;
            if r.tries > 0 {
                r.tries = 0;
                r.last = now;
            }
        }
    }

    /// Detect OS suspend/resume or device-arrival events (Windows messages + clock jump).
    fn check_system_events(&mut self, now: Instant, wall: SystemTime) {
        let mut woke = false;
        let event_gen = system_events::generation();
        if event_gen != self.seen_system_gen {
            self.seen_system_gen = event_gen;
            woke = true;
        }
        if let Some((prev_mono, prev_wall)) = self.last_clocks {
            let mono_dt = now.duration_since(prev_mono);
            if let Ok(wall_dt) = wall.duration_since(prev_wall)
                && wall_dt > mono_dt.saturating_add(SLEEP_JUMP_THRESHOLD)
            {
                woke = true;
            }
        }
        self.last_clocks = Some((now, wall));
        if woke {
            self.note_system_event(now);
        }
    }

    /// How long until the UI should wake again to honor a pending reopen or ASIO retry.
    pub(crate) fn next_repaint(&self, now: Instant) -> Option<Duration> {
        let mut soonest: Option<Duration> = None;
        let mut consider = |d: Duration| {
            soonest = Some(match soonest {
                Some(cur) => cur.min(d),
                None => d,
            });
        };
        if self.reopen_due {
            let wait = self.reopened.map_or(Duration::ZERO, |t| ASIO_REOPEN_GAP.saturating_sub(now.duration_since(t)));
            consider(wait);
        }
        if let Some(r) = &self.retry {
            if r.probe.is_some() {
                consider(PROBE_POLL_GAP);
            } else {
                let gap = retry_delay(r.tries);
                let wait = gap.saturating_sub(now.duration_since(r.last));
                consider(wait);
            }
        }
        soonest
    }

    #[cfg(test)]
    pub(crate) fn retry_tries(&self) -> Option<u32> {
        self.retry.as_ref().map(|r| r.tries)
    }

    #[cfg(test)]
    pub(crate) fn advance_retry_due(&mut self) {
        if let Some(r) = &mut self.retry {
            let gap = retry_delay(r.tries);
            r.last = Instant::now() - gap - Duration::from_secs(1);
        }
    }

    #[cfg(test)]
    pub(crate) fn simulate_clock_jump(&mut self, wall_jump: Duration) {
        let now = Instant::now();
        self.last_clocks = Some((now, SystemTime::now() - wall_jump));
    }
}

impl App {
    /// Attach the egui context so Windows wake/device-change events and background ASIO
    /// probes can wake the UI loop immediately.
    pub(crate) fn attach_asio_context(&mut self, ctx: &egui::Context) {
        if ASIO_BUILT && self.settings.audio_driver == AudioDriver::Asio {
            system_events::ensure_started(ctx);
        } else {
            system_events::update_context(ctx);
        }
    }

    /// What ASIO asks of the app, off its callbacks, each pass: to have its absence told,
    /// and to be opened afresh with what the driver is set to now (its control panel or
    /// wake from sleep). A driver that keeps asking is only obeyed now and then, so it
    /// gets to play in between.
    pub(crate) fn watch_audio_driver(&mut self) {
        let asio_wanted = self.settings.audio_driver == AudioDriver::Asio;
        if asio_wanted && self.output_fallback != self.asio.fallback_told {
            self.asio.fallback_told = self.output_fallback.clone();
            if let Some(why) = &self.asio.fallback_told {
                self.status = format!("audio: ASIO isn't in use ({why}); playing through {}", AudioDriver::System.name());
            }
        }
        if let Some(Ok(out)) = &self.output
            && out.take_invalidated()
        {
            self.asio.reopen_due = true;
        }
        let now = Instant::now();
        if !self.asio.reopen_due || self.asio.reopened.is_some_and(|t| now.duration_since(t) < ASIO_REOPEN_GAP) {
            return;
        }
        self.asio.reopen_due = false;
        self.asio.reopened = Some(now);
        self.close_output();
        self.recorder.release_input();
        devices::rescan_for_reopen();
        (self.inputs, self.outputs) = (None, None);
        self.channel_names.clear();
        self.open_output_now();
    }

    /// ASIO wanted but the system's driver standing in (or nothing playing): probe the
    /// configured ASIO driver on a background thread with stepped backoff, resetting
    /// immediately on OS wake or USB device arrival, and never permanently giving up.
    /// Never interrupts active playback or recording.
    pub(crate) fn retry_asio(&mut self) {
        let now = Instant::now();
        self.asio.check_system_events(now, SystemTime::now());

        let missing = ASIO_BUILT
            && self.settings.audio_driver == AudioDriver::Asio
            && self.settings.asio_device.is_some()
            && (self.output.is_some() || self.asio.holding_for_probe())
            && self.output_fallback.is_some();
        if !missing {
            self.asio.clear_retry();
            return;
        }

        let state = self.asio.retry.get_or_insert_with(|| RetryState { last: now, tries: 0, tried_without_fallback: false, probe: None });

        // 1. Poll any in-flight background probe.
        if let Some(probe) = &state.probe {
            match probe.rx.try_recv() {
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    let released = probe.released_idle_fallback;
                    state.probe = None;
                    state.last = now;
                    state.tries = state.tries.saturating_add(1);
                    if released && self.output.is_none() {
                        self.restore_system_fallback();
                    }
                    return;
                }
                Ok(Ok(())) => {
                    let driver = probe.driver.clone();
                    let released = probe.released_idle_fallback;
                    state.probe = None;
                    // Driver looks ready; only switch while idle and still asking for this driver.
                    if self.playing.is_some() || self.recorder.busy() || self.session.active() {
                        // Try right away once playback/recording stops.
                        state.tries = 0;
                        state.last = now.checked_sub(retry_delay(0)).unwrap_or(now);
                        if released && self.output.is_none() {
                            self.restore_system_fallback();
                        }
                        return;
                    }
                    if self.settings.audio_driver != AudioDriver::Asio || self.settings.asio_device.as_deref() != Some(driver.as_str()) {
                        if released && self.output.is_none() {
                            self.restore_system_fallback();
                        }
                        return;
                    }
                    self.switch_to_asio_now(now);
                    return;
                }
                Ok(Err(why)) => {
                    let released = probe.released_idle_fallback;
                    state.probe = None;
                    state.last = now;
                    state.tries = state.tries.saturating_add(1);
                    self.output_fallback = Some(why);
                    if released && self.output.is_none() {
                        self.restore_system_fallback();
                    }
                    return;
                }
            }
        }

        // 2. No probe in flight: check if the next attempt is due and the app is idle.
        let gap = retry_delay(state.tries);
        if now.duration_since(state.last) < gap
            || self.asio.reopen_due
            || self.playing.is_some()
            || self.recorder.busy()
            || self.session.active()
        {
            return;
        }

        // If an earlier probe failed while an idle WASAPI fallback stream was open (no engine
        // playing), try once per wake/fallback cycle with WASAPI closed in case WASAPI held the
        // USB audio interface open (e.g. default WASAPI device landed on UMC while HDMI slept).
        let idle_output = matches!(&self.output, Some(Ok(o)) if !o.has_engine());
        let release_idle = !state.tried_without_fallback && state.tries >= 1 && idle_output;
        if release_idle {
            state.tried_without_fallback = true;
            self.output = None;
            self.midi_wired = false;
            self.live_input = None;
            self.recorder.release_input();
        }

        let Some(driver) = self.settings.asio_device.clone() else { return };
        let rx = self.spawn_asio_probe(driver.clone());
        if let Some(state) = &mut self.asio.retry {
            state.probe = Some(ProbeInFlight { driver, rx, released_idle_fallback: release_idle });
        }
    }

    /// Spawn a background probe for `driver` that never touches `devices::IN_USE` or blocks UI.
    fn spawn_asio_probe(&self, driver: String) -> Receiver<Result<(), String>> {
        let (tx, rx) = mpsc::channel();
        #[cfg(test)]
        if let Some(hook) = self.asio.probe_hook.clone() {
            let _ = tx.send(hook(&driver));
            return rx;
        }
        let tx_bg = tx.clone();
        let driver_bg = driver.clone();
        let spawn = std::thread::Builder::new().name("deckard-asio-probe".into()).spawn(move || {
            let res = devices::probe_asio(&driver_bg);
            let _ = tx_bg.send(res);
            system_events::request_repaint();
        });
        if spawn.is_err() {
            let _ = tx.send(devices::probe_asio(&driver));
        }
        rx
    }

    /// Close any fallback WASAPI stream/input first, then open the configured ASIO driver.
    /// If opening still fails, restores the WASAPI fallback cleanly and advances backoff.
    fn switch_to_asio_now(&mut self, now: Instant) {
        let prev_tries = self.asio.retry.as_ref().map_or(0, |r| r.tries);
        let prev_tried_without = self.asio.retry.as_ref().is_some_and(|r| r.tried_without_fallback);
        // Release fallback WASAPI output, live_input and recorder input before opening ASIO so
        // nothing in this process holds the audio interface.
        self.close_output();
        self.recorder.release_input();
        devices::set_driver(AudioDriver::Asio);
        match Output::with_device(self.settings.asio_device.as_deref(), self.settings.buffer_frames, self.settings.multicore) {
            Ok(out) => {
                self.output = Some(Ok(set_up_output(out, &self.settings)));
                self.output_fallback = None;
                self.settings_input_failed = None;
                self.asio.clear_retry();
                self.asio.fallback_told = None;
                (self.inputs, self.outputs) = (None, None);
                self.channel_names.clear();
                self.open_output_now();
            }
            Err(why) => {
                self.output_fallback = Some(why);
                self.restore_system_fallback();
                self.asio.retry = Some(RetryState {
                    last: now,
                    tries: prev_tries.saturating_add(1),
                    tried_without_fallback: prev_tried_without,
                    probe: None,
                });
            }
        }
    }

    /// Reopen the system fallback output (WASAPI) without synchronously re-trying ASIO.
    fn restore_system_fallback(&mut self) {
        self.output = Some(open_system_output(&self.settings, &mut self.output_fallback));
    }

    /// How long until `watch_audio_driver` / `retry_asio` needs another frame.
    pub(crate) fn asio_next_repaint(&self) -> Option<Duration> {
        self.asio.next_repaint(Instant::now())
    }
}

/// Process-wide OS power-resume and USB device-change event monitor.
#[cfg(windows)]
mod system_events {
    use eframe::egui;
    use std::ptr::null_mut;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Mutex, OnceLock};
    use windows_sys::Win32::Foundation::{HANDLE, HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Power::RegisterSuspendResumeNotification;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DBT_DEVICEARRIVAL, DBT_DEVNODES_CHANGED, DEVICE_NOTIFY_WINDOW_HANDLE, DefWindowProcW, DispatchMessageW,
        GetMessageW, MSG, PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMECRITICAL, PBT_APMRESUMESUSPEND, RegisterClassW, TranslateMessage,
        WM_DEVICECHANGE, WM_POWERBROADCAST, WNDCLASSW, WS_OVERLAPPED,
    };

    static EVENT_GEN: AtomicU64 = AtomicU64::new(0);
    static CTX_SET: AtomicBool = AtomicBool::new(false);
    static WAKE_CTX: OnceLock<Mutex<Option<egui::Context>>> = OnceLock::new();
    static STARTED: OnceLock<()> = OnceLock::new();

    pub fn generation() -> u64 {
        EVENT_GEN.load(Ordering::Acquire)
    }

    pub fn update_context(ctx: &egui::Context) {
        if CTX_SET.load(Ordering::Relaxed) {
            return;
        }
        let lock = WAKE_CTX.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = lock.lock()
            && guard.is_none()
        {
            *guard = Some(ctx.clone());
            CTX_SET.store(true, Ordering::Release);
        }
    }

    pub fn ensure_started(ctx: &egui::Context) {
        update_context(ctx);
        STARTED.get_or_init(|| {
            let _ = std::thread::Builder::new().name("deckard-power-watch".into()).spawn(run_message_loop);
        });
    }

    pub fn request_repaint() {
        if let Some(lock) = WAKE_CTX.get()
            && let Ok(guard) = lock.lock()
            && let Some(ctx) = guard.as_ref()
        {
            ctx.request_repaint();
        }
    }

    fn notify_event() {
        EVENT_GEN.fetch_add(1, Ordering::Release);
        request_repaint();
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_POWERBROADCAST => {
                let kind = wparam as u32;
                if kind == PBT_APMRESUMEAUTOMATIC || kind == PBT_APMRESUMESUSPEND || kind == PBT_APMRESUMECRITICAL {
                    notify_event();
                }
            }
            WM_DEVICECHANGE => {
                let kind = wparam as u32;
                if kind == DBT_DEVNODES_CHANGED || kind == DBT_DEVICEARRIVAL {
                    notify_event();
                }
            }
            _ => {}
        }
        // SAFETY: forwards all messages to the default Win32 window procedure.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    fn run_message_loop() {
        let class_name: Vec<u16> = "DeckardPowerWatch\0".encode_utf16().collect();
        // SAFETY: standard Win32 hidden top-level window for broadcast power/device events
        // (top-level rather than HWND_MESSAGE so WM_POWERBROADCAST and WM_DEVICECHANGE arrive).
        unsafe {
            let hinstance = GetModuleHandleW(null_mut());
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(wndproc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: null_mut(),
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null_mut(),
                lpszClassName: class_name.as_ptr(),
            };
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                0,
                class_name.as_ptr(),
                class_name.as_ptr(),
                WS_OVERLAPPED,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                hinstance,
                null_mut(),
            );
            if hwnd.is_null() {
                return;
            }
            // Modern Standby (S0ix) delivers WM_POWERBROADCAST to registered windows.
            let _notify = RegisterSuspendResumeNotification(hwnd as HANDLE, DEVICE_NOTIFY_WINDOW_HANDLE);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}

#[cfg(not(windows))]
mod system_events {
    use eframe::egui;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, OnceLock};

    static CTX_SET: AtomicBool = AtomicBool::new(false);
    static WAKE_CTX: OnceLock<Mutex<Option<egui::Context>>> = OnceLock::new();

    pub fn generation() -> u64 {
        0
    }

    pub fn update_context(ctx: &egui::Context) {
        if CTX_SET.load(Ordering::Relaxed) {
            return;
        }
        let lock = WAKE_CTX.get_or_init(|| Mutex::new(None));
        if let Ok(mut guard) = lock.lock()
            && guard.is_none()
        {
            *guard = Some(ctx.clone());
            CTX_SET.store(true, Ordering::Release);
        }
    }

    pub fn ensure_started(ctx: &egui::Context) {
        update_context(ctx);
    }

    pub fn request_repaint() {
        if let Some(lock) = WAKE_CTX.get()
            && let Ok(guard) = lock.lock()
            && let Some(ctx) = guard.as_ref()
        {
            ctx.request_repaint();
        }
    }
}
