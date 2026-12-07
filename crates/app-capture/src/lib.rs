//! Another application's audio, as a stream of interleaved `f32` frames.
//!
//! `apps()` lists what can be recorded; `open()` starts a capture and returns a guard
//! that stops it when dropped. The per-OS backends live in `macos`, `windows` and
//! `linux`; the logic they share (the app list, silence filling, mixing several
//! streams) lives in `book`, `pump` and `mixer`.

// Used by every backend but the unsupported one (the mixer is Windows' and Linux's).
#[cfg_attr(not(any(target_os = "macos", target_os = "windows", target_os = "linux")), allow(dead_code))]
mod book;
#[cfg_attr(not(any(target_os = "windows", target_os = "linux")), allow(dead_code))]
mod mixer;
#[cfg_attr(not(any(target_os = "macos", target_os = "windows", target_os = "linux")), allow(dead_code))]
mod pump;
#[cfg_attr(any(target_os = "macos", target_os = "windows", target_os = "linux"), allow(dead_code))]
mod unsupported;
// Plain logic of the Linux backend (the format pod, which nodes are apps, the queue off
// PipeWire's real-time thread), built everywhere so its tests run on any OS.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod pipewire_links;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod pipewire_pod;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod pipewire_props;
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
mod ring;
// Plain logic of the Windows backend, built everywhere so its tests run on any OS.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
mod windows_names;

#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
use macos as backend;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(target_os = "windows")]
use windows as backend;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as backend;
#[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
use unsupported as backend;

#[cfg(test)]
mod book_tests;
#[cfg(all(test, target_os = "macos"))]
mod macos_tests;
#[cfg(test)]
mod mixer_tests;
#[cfg(test)]
mod pipewire_links_tests;
#[cfg(test)]
mod pipewire_pod_tests;
#[cfg(test)]
mod pipewire_props_tests;
#[cfg(test)]
mod pump_tests;
#[cfg(test)]
mod ring_tests;
#[cfg(test)]
mod windows_tests;

/// The name of the "everything" choice in the App source's list.
pub const ALL_APPS: &str = "All apps";

/// An application's identity: bundle ID (macOS), executable stem (Windows) or
/// `application.name` (Linux).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct AppId(pub String);

/// What to record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    All,
    App(AppId),
}

/// An application that can be chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AppInfo {
    pub id: AppId,
    pub name: String,
    /// Playing audio right now (else only seen this session, or open but quiet).
    pub live: bool,
}

/// The stream's format: interleaved `f32` at `rate` Hz.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Format {
    pub rate: u32,
    pub channels: usize,
}

pub(crate) type DataFn = Box<dyn FnMut(&[f32]) + Send>;
pub(crate) type ErrorFn = Box<dyn FnMut(String) + Send>;

/// A running capture: dropping it stops it.
pub struct CaptureStream {
    _guard: Box<dyn std::any::Any + Send>,
}

impl CaptureStream {
    /// For the backends: wrap whatever stops the capture when dropped.
    #[cfg_attr(not(any(target_os = "macos", target_os = "windows", target_os = "linux")), allow(dead_code))]
    pub(crate) fn new(guard: impl std::any::Any + Send) -> Self {
        CaptureStream { _guard: Box::new(guard) }
    }
}

/// The applications that are playing audio, or have been this session (on macOS also
/// those open but quiet); `live` tells which play now.
pub fn apps() -> Result<Vec<AppInfo>, String> {
    backend::apps_impl()
}

/// Start capturing `target`. `data` gets interleaved frames (on an audio thread, so it
/// must not block); `error` hears of a failure after the start.
pub fn open<D, E>(target: &Target, data: D, error: E) -> Result<(CaptureStream, Format), String>
where
    D: FnMut(&[f32]) + Send + 'static,
    E: FnMut(String) + Send + 'static,
{
    backend::open_impl(target, Box::new(data), Box::new(error))
}
