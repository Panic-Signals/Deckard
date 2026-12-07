//! Core Audio's process objects, and the application each belongs to.

use super::ffi::{self, AudioObjectId, OsStatus};
use crate::AppId;
use objc2::rc::Retained;
use objc2_app_kit::{NSApplicationActivationPolicy, NSRunningApplication};
use objc2_foundation::NSString;
use std::ffi::c_void;

/// A process that has talked to Core Audio.
pub struct Process {
    pub object: AudioObjectId,
    pub pid: i32,
    pub id: AppId,
    pub name: String,
    /// Playing audio right now.
    pub playing: bool,
    /// Belongs to an app with a Dock icon (not a daemon or a command-line tool).
    pub regular: bool,
}

/// Every process object, with the app it belongs to.
pub fn processes() -> Result<Vec<Process>, OsStatus> {
    let objects = ffi::get_ids(ffi::SYSTEM_OBJECT, ffi::HARDWARE_PROCESS_OBJECT_LIST)?;
    Ok(objects.into_iter().filter_map(process).collect())
}

/// DECKARD's own process object, once it has one.
pub fn own_object() -> Option<AudioObjectId> {
    let pid = std::process::id() as i32;
    ffi::get_with::<AudioObjectId, i32>(ffi::SYSTEM_OBJECT, ffi::HARDWARE_TRANSLATE_PID_TO_PROCESS_OBJECT, &[pid]).ok().filter(|&o| o != 0)
}

/// Whether any of the process objects a tap hears is playing (other than DECKARD's).
pub fn any_playing(only: Option<&[AudioObjectId]>, except: &[AudioObjectId]) -> bool {
    let all;
    let objects = match only {
        Some(o) => o,
        None => {
            all = ffi::get_ids(ffi::SYSTEM_OBJECT, ffi::HARDWARE_PROCESS_OBJECT_LIST).unwrap_or_default();
            &all
        }
    };
    let own = own_object();
    objects.iter().filter(|o| !except.contains(o) && Some(**o) != own).any(|&o| is_playing(o))
}

fn is_playing(object: AudioObjectId) -> bool {
    ffi::get::<u32>(object, ffi::PROCESS_IS_RUNNING_OUTPUT).is_ok_and(|v| v != 0)
}

fn process(object: AudioObjectId) -> Option<Process> {
    let pid: i32 = ffi::get(object, ffi::PROCESS_PID).ok()?;
    let playing = is_playing(object);
    let (id, name, regular) = identity(pid, &bundle_id(object));
    Some(Process { object, pid, id, name, playing, regular })
}

/// The process's bundle ID, or "" (a command-line tool has none).
fn bundle_id(object: AudioObjectId) -> String {
    let Ok(raw) = ffi::get::<*mut c_void>(object, ffi::PROCESS_BUNDLE_ID) else {
        return String::new();
    };
    if raw.is_null() {
        return String::new();
    }
    // SAFETY: the property is a CFStringRef we own (+1), toll-free bridged to NSString.
    let s = unsafe { Retained::from_raw(raw.cast::<NSString>()) };
    s.map(|s| s.to_string()).unwrap_or_default()
}

/// The app a process plays for: a helper (Chrome's renderers, Safari's WebKit GPU
/// process) counts as the app responsible for it. Also whether that app is a regular one.
fn identity(pid: i32, bundle: &str) -> (AppId, String, bool) {
    if !bundle.is_empty()
        && let Some(parent) = responsible_pid(pid).filter(|&p| p != pid)
        && let Some(app) = running(parent)
        && let Some(parent_bundle) = app.bundleIdentifier()
    {
        let id = parent_bundle.to_string();
        let name = app.localizedName().map(|n| n.to_string()).unwrap_or_else(|| id.clone());
        return (AppId(id), name, is_regular(Some(&app)));
    }
    let own = running(pid);
    if !bundle.is_empty() {
        let id = without_helper(bundle);
        let app = if id == bundle { own } else { running_bundle(id) };
        let name = app.as_ref().and_then(|a| a.localizedName());
        return (AppId(id.to_string()), name.map(|n| n.to_string()).unwrap_or_else(|| id.to_string()), is_regular(app.as_deref()));
    }
    let exe = process_name(pid);
    let name = own.as_ref().and_then(|a| a.localizedName()).map(|n| n.to_string()).unwrap_or_else(|| exe.clone());
    (AppId(exe), name, is_regular(own.as_deref()))
}

fn is_regular(app: Option<&NSRunningApplication>) -> bool {
    app.is_some_and(|a| a.activationPolicy() == NSApplicationActivationPolicy::Regular)
}

/// `com.google.Chrome.helper.Renderer` → `com.google.Chrome`.
pub(crate) fn without_helper(bundle: &str) -> &str {
    match bundle.to_ascii_lowercase().find(".helper") {
        Some(i) if i > 0 => &bundle[..i],
        _ => bundle,
    }
}

fn running(pid: i32) -> Option<Retained<NSRunningApplication>> {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
}

fn running_bundle(bundle: &str) -> Option<Retained<NSRunningApplication>> {
    NSRunningApplication::runningApplicationsWithBundleIdentifier(&NSString::from_str(bundle)).firstObject()
}

/// The process launchd holds responsible for `pid` (libSystem, not in the headers).
fn responsible_pid(pid: i32) -> Option<i32> {
    // SAFETY: dlsym with RTLD_DEFAULT; the function, when present, is `pid_t (pid_t)`.
    unsafe {
        let f = libc::dlsym(libc::RTLD_DEFAULT, c"responsibility_get_pid_responsible_for_pid".as_ptr());
        if f.is_null() {
            return None;
        }
        let f = std::mem::transmute::<*mut c_void, unsafe extern "C" fn(i32) -> i32>(f);
        Some(f(pid)).filter(|&p| p > 0)
    }
}

/// The executable's name, as `ps` shows it.
fn process_name(pid: i32) -> String {
    let mut buf = [0u8; 256];
    // SAFETY: `buf` has room for the size given.
    let n = unsafe { libc::proc_name(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n <= 0 {
        return format!("pid {pid}");
    }
    String::from_utf8_lossy(&buf[..n as usize]).into_owned()
}
