//! What the app says while it runs, kept where it can be read: the last lines in memory
//! (the debug console shows them) and in `deckard.log` in the settings folder.
//!
//! The app, its crates and the plug-ins it hosts write to stderr, which nobody sees in an
//! installed app (and which a Windows release build doesn't have). So stderr is taken
//! over at start ([`start`]): a thread reads what is written, passes it on to where
//! stderr went before (a terminal still shows it), and keeps each line. Nothing has to
//! call into this module to be logged; [`line`] is for what the app says only here.

use std::collections::VecDeque;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

/// How many lines are kept in memory.
pub const KEPT: usize = 5000;
/// A longer line is cut here.
const MAX_LINE: usize = 2000;
/// The file starts again past this size, the old one kept as `deckard.log.1`.
const MAX_FILE: u64 = 2 * 1024 * 1024;
/// The file's name in the settings folder.
pub const FILE: &str = "deckard.log";

/// One line of the log.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    /// Its number, counting every line since start (so a reader can tell what is new).
    pub seq: u64,
    /// Seconds since the app started.
    pub secs: f64,
    pub text: String,
}

/// The log: the newest lines, and the file they are also written to.
pub struct Log {
    lines: VecDeque<Line>,
    next: u64,
    file: Option<std::fs::File>,
    path: Option<PathBuf>,
    written: u64,
}

impl Default for Log {
    fn default() -> Log {
        Log::new()
    }
}

impl Log {
    pub const fn new() -> Log {
        Log { lines: VecDeque::new(), next: 0, file: None, path: None, written: 0 }
    }

    /// Add `text`, a line for each of its lines.
    pub fn add(&mut self, text: &str, secs: f64) {
        for l in text.lines() {
            let mut text = l.trim_end().to_string();
            if text.len() > MAX_LINE {
                let mut at = MAX_LINE;
                while !text.is_char_boundary(at) {
                    at -= 1;
                }
                text.truncate(at);
                text.push('…');
            }
            self.to_file(secs, &text);
            self.lines.push_back(Line { seq: self.next, secs, text });
            self.next += 1;
            if self.lines.len() > KEPT {
                self.lines.pop_front();
            }
        }
    }

    /// The number the next line gets: it changes when anything is added.
    pub fn next(&self) -> u64 {
        self.next
    }

    pub fn lines(&self) -> Vec<Line> {
        self.lines.iter().cloned().collect()
    }

    /// Forget the lines in memory (the file keeps them).
    pub fn clear(&mut self) {
        self.lines.clear();
    }

    /// Write to `deckard.log` in `dir` from now on, after a line saying what started and
    /// the lines already kept.
    pub fn write_to(&mut self, dir: &Path, header: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(FILE);
        if std::fs::metadata(&path).is_ok_and(|m| m.len() > MAX_FILE) {
            let _ = std::fs::rename(&path, old_file(&path));
        }
        let file = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
        self.written = file.metadata().map_or(0, |m| m.len());
        (self.file, self.path) = (Some(file), Some(path));
        self.raw(&format!("=== {header} ===\n"));
        for l in self.lines.clone() {
            self.to_file(l.secs, &l.text);
        }
        Ok(())
    }

    /// Where the file is, once it is being written.
    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    fn to_file(&mut self, secs: f64, text: &str) {
        if self.file.is_some() {
            self.raw(&format!("{secs:10.3}  {text}\n"));
        }
    }

    fn raw(&mut self, text: &str) {
        let Some(file) = &mut self.file else { return };
        if file.write_all(text.as_bytes()).is_err() {
            // (A full disk, a folder that went away: the lines stay in memory.)
            self.file = None;
            return;
        }
        self.written += text.len() as u64;
        if self.written > MAX_FILE
            && let Some(path) = self.path.clone()
        {
            self.file = None;
            let _ = std::fs::rename(&path, old_file(&path));
            self.file = std::fs::OpenOptions::new().create(true).append(true).open(&path).ok();
            self.written = 0;
        }
    }
}

/// The file the log moves to when it starts again.
pub fn old_file(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(".1");
    PathBuf::from(name)
}

/// Bytes as they arrive, cut into lines (the last one waits for its end).
#[derive(Default)]
pub struct Splitter {
    pending: Vec<u8>,
}

impl Splitter {
    /// Take `bytes`; give back the lines they complete.
    pub fn feed(&mut self, bytes: &[u8]) -> Vec<String> {
        self.pending.extend_from_slice(bytes);
        let mut out = Vec::new();
        while let Some(end) = self.pending.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.pending.drain(..=end).collect();
            out.push(String::from_utf8_lossy(&line[..end]).trim_end_matches('\r').to_string());
        }
        // (A program that never ends its line still shows up.)
        if self.pending.len() > 2 * MAX_LINE {
            out.push(String::from_utf8_lossy(&std::mem::take(&mut self.pending)).into_owned());
        }
        out
    }
}

static LOG: Mutex<Log> = Mutex::new(Log::new());

fn started() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

fn log() -> std::sync::MutexGuard<'static, Log> {
    LOG.lock().unwrap_or_else(|e| e.into_inner())
}

/// Add a line (or several) to the log.
pub fn line(text: &str) {
    let secs = started().elapsed().as_secs_f64();
    log().add(text, secs);
}

/// The lines kept, oldest first.
pub fn lines() -> Vec<Line> {
    log().lines()
}

/// The number the next line gets.
pub fn next() -> u64 {
    log().next()
}

pub fn clear() {
    log().clear();
}

/// Where `deckard.log` is, once it is being written.
pub fn path() -> Option<PathBuf> {
    log().path().map(Path::to_path_buf)
}

/// Start keeping the log: the file in the settings folder, and stderr from now on.
/// (`DECKARD_NO_LOG_CAPTURE=1` leaves stderr alone.)
pub fn start() {
    started();
    if let Some(dir) = crate::menu::settings_dir() {
        let header = format!("DECKARD {} started {}", crate::VERSION, crate::panic_log::utc_timestamp(std::time::SystemTime::now()));
        if let Err(e) = log().write_to(&dir, &header) {
            line(&format!("[deckard] no log file in {}: {e}", dir.display()));
        }
    }
    if std::env::var_os("DECKARD_NO_LOG_CAPTURE").is_some_and(|v| !v.is_empty()) {
        return;
    }
    if let Err(e) = capture::start() {
        line(&format!("[deckard] stderr isn't captured: {e}"));
    }
}

/// Wait a moment for what was just written to stderr to be passed on (before the
/// process ends at once, after a panic).
pub fn flush() {
    capture::flush();
}

/// Keep what the reader thread reads from `read`, passing it on with `pass`.
#[cfg(unix)]
pub(crate) fn pump(read: i32, mut pass: impl FnMut(&[u8]), mut keep: impl FnMut(&str)) {
    let mut split = Splitter::default();
    let mut buf = [0u8; 4096];
    loop {
        // SAFETY: `buf` is ours and `read` is an open descriptor for as long as the pump runs.
        let n = unsafe { libc::read(read, buf.as_mut_ptr().cast(), buf.len()) };
        if n < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
            continue;
        }
        if n <= 0 {
            break;
        }
        let bytes = &buf[..n as usize];
        pass(bytes);
        for l in split.feed(bytes) {
            keep(&l);
        }
    }
}

#[cfg(unix)]
mod capture {
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::time::{Duration, Instant};

    /// The pipe's reading end, once stderr is captured.
    static READ: AtomicI32 = AtomicI32::new(-1);

    pub fn start() -> std::io::Result<()> {
        let os = std::io::Error::last_os_error;
        let mut fds = [0i32; 2];
        // SAFETY: plain descriptor calls on values checked as they are made; stderr (2) is
        // only replaced once the pipe and the copy of the old stderr exist.
        let (read, old) = unsafe {
            if libc::pipe(fds.as_mut_ptr()) != 0 {
                return Err(os());
            }
            let old = libc::dup(2);
            if old < 0 || libc::dup2(fds[1], 2) < 0 {
                let e = os();
                libc::close(fds[0]);
                libc::close(fds[1]);
                if old >= 0 {
                    libc::close(old);
                }
                return Err(e);
            }
            libc::close(fds[1]);
            // (Helper processes write to stderr like everything else; they don't need these.)
            libc::fcntl(fds[0], libc::F_SETFD, libc::FD_CLOEXEC);
            libc::fcntl(old, libc::F_SETFD, libc::FD_CLOEXEC);
            (fds[0], old)
        };
        READ.store(read, Ordering::Release);
        let pass = move |bytes: &[u8]| {
            let mut at = 0;
            while at < bytes.len() {
                // SAFETY: `bytes[at..]` is valid for its length; `old` stays open.
                let n = unsafe { libc::write(old, bytes[at..].as_ptr().cast(), bytes.len() - at) };
                if n <= 0 {
                    // (The terminal went away: the log still keeps it.)
                    break;
                }
                at += n as usize;
            }
        };
        std::thread::Builder::new().name("deckard-log".into()).spawn(move || super::pump(read, pass, super::line))?;
        Ok(())
    }

    pub fn flush() {
        let read = READ.load(Ordering::Acquire);
        if read < 0 {
            return;
        }
        let until = Instant::now() + Duration::from_millis(300);
        while Instant::now() < until {
            let mut waiting: libc::c_int = 0;
            // SAFETY: FIONREAD writes one int, the bytes waiting in the pipe.
            if unsafe { libc::ioctl(read, libc::FIONREAD, &mut waiting) } != 0 || waiting == 0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        // (What was read is passed on a moment after.)
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(windows)]
mod capture {
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::{ReadFile, WriteFile};
    use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, SetStdHandle};
    use windows_sys::Win32::System::Pipes::CreatePipe;

    pub fn start() -> std::io::Result<()> {
        let (mut read, mut write): (HANDLE, HANDLE) = (std::ptr::null_mut(), std::ptr::null_mut());
        // SAFETY: the handles are checked as they are made; the process's stderr handle is
        // only replaced once the pipe exists. (Rust asks for the handle at each write, so
        // `eprintln!` goes to the pipe from here on.)
        let old = unsafe {
            if CreatePipe(&mut read, &mut write, std::ptr::null(), 0) == 0 {
                return Err(std::io::Error::last_os_error());
            }
            let old = GetStdHandle(STD_ERROR_HANDLE);
            if SetStdHandle(STD_ERROR_HANDLE, write) == 0 {
                let e = std::io::Error::last_os_error();
                CloseHandle(read);
                CloseHandle(write);
                return Err(e);
            }
            old
        };
        // (A release build has no stderr to pass on to.)
        let old = (!old.is_null() && old != INVALID_HANDLE_VALUE).then_some(old as usize);
        let read = read as usize;
        std::thread::Builder::new().name("deckard-log".into()).spawn(move || {
            let mut split = super::Splitter::default();
            let mut buf = [0u8; 4096];
            loop {
                let mut n = 0u32;
                // SAFETY: `buf` is ours for its length and `read` stays open.
                let ok = unsafe { ReadFile(read as HANDLE, buf.as_mut_ptr(), buf.len() as u32, &mut n, std::ptr::null_mut()) };
                if ok == 0 || n == 0 {
                    break;
                }
                let bytes = &buf[..n as usize];
                if let Some(old) = old {
                    let mut wrote = 0u32;
                    // SAFETY: `bytes` is valid for its length and `old` was the process's stderr.
                    unsafe { WriteFile(old as HANDLE, bytes.as_ptr(), bytes.len() as u32, &mut wrote, std::ptr::null_mut()) };
                }
                for l in split.feed(bytes) {
                    super::line(&l);
                }
            }
        })?;
        Ok(())
    }

    pub fn flush() {
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[cfg(not(any(unix, windows)))]
mod capture {
    pub fn start() -> std::io::Result<()> {
        Ok(())
    }
    pub fn flush() {}
}
