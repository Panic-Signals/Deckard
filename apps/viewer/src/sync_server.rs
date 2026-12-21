//! The desktop's sync with the Maschine+: the file server's `/_deckard/` requests
//! (docs/superpowers/specs/2026-12-18-desktop-sync-design.md).
//!
//!   GET  /_deckard/hello          open: `{name, version, paired, open}` (`open`, the
//!                                 project open here, only to a paired desktop)
//!   POST /_deckard/pair           open: a 6-digit code, shown on the controller
//!   POST /_deckard/pair/<code>    open: with the code, `{token}` (the body: the
//!                                 desktop's name)
//!
//! With `Authorization: Bearer <token>` only:
//!
//!   GET  /_deckard/list/<folder>  every file under it: `{files: [{path, size, modified}]}`
//!   GET  /_deckard/folders/<folder>  its subfolders' names: `{folders: [name]}`
//!   GET  /_deckard/space          `{free, total}` bytes on the card
//!   GET  /_deckard/files/<path>   a file
//!   PUT  /_deckard/files/<path>   a file sent (folders made; `X-Deckard-Modified` its time);
//!                                 409 for the project open here, which isn't replaced
//!   POST /_deckard/rescan         look for libraries added to the card
//!   GET  /_deckard/settings       the Maschine+'s settings (src/unit_settings.rs)
//!   PUT  /_deckard/settings       change them

use std::io::{self, BufRead, Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use crate::file_server::{Roots, reply};
use crate::unit_settings::{Ask, Now};

/// How long a pairing code is good for.
const CODE_LIFE: Duration = Duration::from_secs(120);
/// The wrong codes taken, one code after another, before pairing waits for [`WAIT`].
const TRIES: u8 = 5;
const WAIT: Duration = Duration::from_secs(15 * 60);
/// How long the controller says it's syncing after a desktop's last file.
const SYNCING_FOR: Duration = Duration::from_secs(5);

/// A desktop paired with this Maschine+.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Paired {
    pub name: String,
    pub token: String,
}

struct Code {
    digits: String,
    made: Instant,
}

/// What the server's threads and the app share: pairing, and what the app is asked to do.
#[derive(Default)]
pub(crate) struct SyncState {
    code: Option<Code>,
    /// Wrong codes since a desktop last paired (or since the last wait).
    wrong: u8,
    /// Too many: no code is made until then.
    wait_until: Option<Instant>,
    paired: Vec<Paired>,
    paired_changed: bool,
    open: Option<String>,
    rescan: bool,
    /// The settings as they are, and what desktops asked to change.
    settings: Now,
    asks: Vec<Ask>,
    /// The desktop sending or fetching files: its name, files under way, and when the last
    /// one ended.
    syncing: Option<(String, usize, Instant)>,
}

impl SyncState {
    /// The desktops paired (from the settings).
    pub(crate) fn with_paired(paired: Vec<Paired>) -> SyncState {
        SyncState { paired, ..SyncState::default() }
    }

    pub(crate) fn paired(&self) -> &[Paired] {
        &self.paired
    }

    /// A pairing code, shown from now on: the one showing already, or a new one. None: too
    /// many wrong ones were given, and it's not time yet.
    pub(crate) fn ask_code(&mut self, now: Instant) -> Option<String> {
        if self.wait_until.is_some_and(|t| now < t) {
            return None;
        }
        self.wait_until = None;
        let digits = match self.code_showing(now) {
            Some(code) => code.to_string(),
            None => format!("{:06}", u32::from_le_bytes(random::<4>()) % 1_000_000),
        };
        self.code = Some(Code { digits: digits.clone(), made: now });
        Some(digits)
    }

    /// The code to show, while it's good.
    pub(crate) fn code_showing(&self, now: Instant) -> Option<&str> {
        self.code.as_ref().filter(|c| now.saturating_duration_since(c.made) < CODE_LIFE).map(|c| c.digits.as_str())
    }

    /// Pair desktop `name` with `code`: its token, if the code is the one showing.
    pub(crate) fn redeem(&mut self, code: &str, name: &str, now: Instant) -> Option<String> {
        let good = self.code_showing(now)?.to_string();
        if !crate::secret::same(&good, code) {
            self.wrong += 1;
            if self.wrong >= TRIES {
                self.wrong = 0;
                self.code = None;
                self.wait_until = Some(now + WAIT);
            }
            return None;
        }
        self.code = None;
        self.wrong = 0;
        let token: String = random::<32>().iter().map(|b| format!("{b:02x}")).collect();
        let name = name.trim();
        self.paired.push(Paired {
            name: if name.is_empty() { "A desktop".into() } else { name.chars().take(64).collect() },
            token: token.clone(),
        });
        self.paired_changed = true;
        Some(token)
    }

    pub(crate) fn authorized(&self, token: &str) -> bool {
        !token.is_empty() && self.paired.iter().any(|p| p.token == token)
    }

    /// Unpair every desktop.
    pub(crate) fn forget(&mut self) {
        if !self.paired.is_empty() {
            self.paired.clear();
            self.paired_changed = true;
        }
    }

    /// Whether the paired desktops changed since asked (to save them).
    pub(crate) fn take_paired_changed(&mut self) -> bool {
        std::mem::take(&mut self.paired_changed)
    }

    /// Whether a desktop asked for the card's libraries to be looked for again.
    pub(crate) fn take_rescan(&mut self) -> bool {
        std::mem::take(&mut self.rescan)
    }

    /// What desktops asked to change. (It's being done until the next [`Self::set_settings`].)
    pub(crate) fn take_asks(&mut self) -> Vec<Ask> {
        std::mem::take(&mut self.asks)
    }

    pub(crate) fn set_settings(&mut self, now: Now) {
        self.settings = Now { busy: now.busy || !self.asks.is_empty(), ..now };
    }

    /// The project open here, as a path on the card.
    pub(crate) fn set_open(&mut self, path: Option<String>) {
        self.open = path;
    }

    /// Whether `name` (a path on the card) is the project open here.
    fn is_open(&self, name: Option<String>) -> bool {
        name.is_some() && name == self.open
    }

    /// What the controller shows in the project's name's place: the pairing code, else that
    /// a desktop is syncing.
    pub(crate) fn notice(&self, now: Instant) -> Option<String> {
        if let Some(code) = self.code_showing(now) {
            return Some(format!("Pairing code {code}"));
        }
        let (name, under_way, ended) = self.syncing.as_ref()?;
        (*under_way > 0 || now.saturating_duration_since(*ended) < SYNCING_FOR).then(|| format!("Syncing with {name}"))
    }
}

/// A file being sent or fetched by the desktop with `token`: the controller says it's
/// syncing until a while after.
struct Syncing<'a>(&'a std::sync::Mutex<SyncState>);

impl<'a> Syncing<'a> {
    fn start(state: &'a std::sync::Mutex<SyncState>, token: &str) -> Syncing<'a> {
        let mut st = state.lock().unwrap();
        let name = st.paired.iter().find(|p| p.token == token).map_or_else(String::new, |p| p.name.clone());
        let under_way = match st.syncing.take() {
            Some((n, k, _)) if n == name => k,
            _ => 0,
        };
        st.syncing = Some((name, under_way + 1, Instant::now()));
        Syncing(state)
    }
}

impl Drop for Syncing<'_> {
    fn drop(&mut self) {
        if let Some((_, under_way, ended)) = self.0.lock().unwrap().syncing.as_mut() {
            *under_way = under_way.saturating_sub(1);
            *ended = Instant::now();
        }
    }
}

/// `N` random bytes (the system's).
pub(crate) fn random<const N: usize>() -> [u8; N] {
    let mut out = [0u8; N];
    #[cfg(unix)]
    if std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut out)).is_ok() {
        return out;
    }
    // (No /dev/urandom: the hasher's random keys. The server runs only on the Maschine+.)
    use std::hash::{BuildHasher, Hasher};
    for (i, b) in out.iter_mut().enumerate() {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_usize(i);
        *b = h.finish() as u8;
    }
    out
}

/// A request's head, as the server read it.
pub(crate) struct Request<'a> {
    pub method: &'a str,
    pub url: &'a str,
    pub headers: &'a [(String, String)],
    pub length: u64,
}

impl Request<'_> {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(k, _)| k.eq_ignore_ascii_case(name)).map(|(_, v)| v.as_str())
    }

    fn token(&self) -> &str {
        self.header("authorization").and_then(|v| v.strip_prefix("Bearer ")).unwrap_or("").trim()
    }
}

fn json(s: &mut TcpStream, status: &str, v: &serde_json::Value) -> io::Result<()> {
    reply(s, status, "application/json", v.to_string().as_bytes())
}

/// Bytes of the stick kept back, for the settings and the session.
const KEPT_BACK: u64 = 1_000_000_000;

/// A `/_deckard/` request, answered.
pub(crate) fn handle(
    root: &Roots,
    state: &std::sync::Mutex<SyncState>,
    req: &Request,
    body: &mut impl BufRead,
    s: &mut TcpStream,
) -> io::Result<()> {
    let path = req.url.split(['?', '#']).next().unwrap_or("");
    let rest = path.strip_prefix("/_deckard/").unwrap_or("");
    let now = Instant::now();
    let read_body = |body: &mut dyn BufRead| {
        let mut text = String::new();
        body.take(req.length.min(1024)).read_to_string(&mut text).map(|_| text)
    };
    match (req.method, rest) {
        ("GET", "hello") => {
            let st = state.lock().unwrap();
            let paired = st.authorized(req.token());
            let open = if paired { st.open.clone() } else { None };
            drop(st);
            json(
                s,
                "200 OK",
                &serde_json::json!({ "name": "DECKARD Plus", "version": env!("CARGO_PKG_VERSION"), "paired": paired, "open": open }),
            )
        }
        ("POST", "pair") => {
            let code = state.lock().unwrap().ask_code(now);
            match code {
                Some(_) => reply(s, "202 Accepted", "text/plain", b"the code is on the Maschine+'s screen"),
                None => reply(s, "429 Too Many Requests", "text/plain", b"too many wrong codes: wait 15 minutes"),
            }
        }
        ("POST", r) if r.starts_with("pair/") => {
            let name = read_body(body)?;
            match state.lock().unwrap().redeem(&r["pair/".len()..], &name, now) {
                Some(token) => json(s, "200 OK", &serde_json::json!({ "token": token })),
                None => reply(s, "403 Forbidden", "text/plain", b"not the code shown"),
            }
        }
        _ if !state.lock().unwrap().authorized(req.token()) => reply(s, "401 Unauthorized", "text/plain", b"pair first"),
        ("GET", "space") => {
            let (free, total) = space(&root.card);
            json(s, "200 OK", &serde_json::json!({ "free": free, "total": total }))
        }
        ("GET", "space/stick") if root.stick.is_some() => {
            let (free, total) = root.stick.as_deref().map_or((0, 0), space);
            json(s, "200 OK", &serde_json::json!({ "free": free.saturating_sub(KEPT_BACK), "total": total }))
        }
        ("POST", "rescan") => {
            state.lock().unwrap().rescan = true;
            reply(s, "202 Accepted", "text/plain", b"looking")
        }
        ("GET", "settings") => {
            let now = state.lock().unwrap().settings.to_json();
            json(s, "200 OK", &now)
        }
        ("PUT", "settings") => {
            let ask = Ask::from_json(&serde_json::from_str(&read_body(body)?).unwrap_or_default());
            let mut st = state.lock().unwrap();
            if let Some(why) = ask.refused(&st.settings) {
                drop(st);
                return reply(s, "400 Bad Request", "text/plain", why.as_bytes());
            }
            st.settings.busy = true;
            st.asks.push(ask);
            drop(st);
            reply(s, "202 Accepted", "text/plain", b"changing")
        }
        ("GET", r) if r.starts_with("list/") || r == "list" => {
            let Some(dir) = root.resolve(r.strip_prefix("list").unwrap_or("")) else {
                return reply(s, "404 Not Found", "text/plain", b"not found");
            };
            // (A folder that isn't there is empty; one that can't be read isn't: the desktop
            // would take its files for gone.)
            if let Err(e) = std::fs::read_dir(&dir)
                && e.kind() != io::ErrorKind::NotFound
            {
                return reply(s, "500 Internal Server Error", "text/plain", e.to_string().as_bytes());
            }
            let mut files = Vec::new();
            list(root, &dir, &mut files);
            json(s, "200 OK", &serde_json::json!({ "files": files }))
        }
        ("GET", r) if r.starts_with("folders/") || r == "folders" => {
            let mut folders: Vec<String> = root
                .resolve(r.strip_prefix("folders").unwrap_or(""))
                .and_then(|dir| std::fs::read_dir(dir).ok())
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .filter(|n| !n.starts_with('.'))
                .collect();
            folders.sort();
            json(s, "200 OK", &serde_json::json!({ "folders": folders }))
        }
        ("GET" | "HEAD", r) if r.starts_with("files/") => {
            let _syncing = (req.method == "GET").then(|| Syncing::start(state, req.token()));
            let Some(file) = root.resolve(&r["files".len()..]).filter(|p| p.is_file()) else {
                return reply(s, "404 Not Found", "text/plain", b"not found");
            };
            let mut f = std::fs::File::open(&file)?;
            let len = f.metadata()?.len();
            write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n")?;
            if req.method == "GET" {
                io::copy(&mut f, s)?;
            }
            Ok(())
        }
        ("PUT", r) if r.starts_with("files/") => {
            let Some(file) = root.resolve(&r["files".len()..]).filter(|p| !root.is_root(p) && !path.ends_with('/')) else {
                return reply(s, "404 Not Found", "text/plain", b"not found");
            };
            let _syncing = Syncing::start(state, req.token());
            let modified = req.header("x-deckard-modified").and_then(|v| v.trim().parse::<u64>().ok());
            // (Asked as it's put in place too: it may have been opened while it came.)
            let free = || !state.lock().unwrap().is_open(root.name(&file));
            if !free() {
                // (Read, so the desktop hears the answer rather than a closed connection.)
                io::copy(&mut body.take(req.length), &mut io::sink())?;
                return reply(s, "409 Conflict", "text/plain", b"open on the Maschine+");
            }
            match receive(&file, body, req.length, modified, free) {
                Ok(true) => reply(s, "201 Created", "text/plain", b"saved"),
                Ok(false) => reply(s, "409 Conflict", "text/plain", b"open on the Maschine+"),
                Err(e) => reply(s, "500 Internal Server Error", "text/plain", e.to_string().as_bytes()),
            }
        }
        ("POST", "batch") => {
            let _syncing = Syncing::start(state, req.token());
            match crate::sync_batch::receive(root, body, req.length) {
                Ok(failed) => json(s, "200 OK", &serde_json::json!({ "failed": failed })),
                Err(e) => reply(s, "400 Bad Request", "text/plain", e.to_string().as_bytes()),
            }
        }
        _ => reply(s, "404 Not Found", "text/plain", b"not found"),
    }
}

/// A file `length` bytes long from `body` into `file` (its folders made), through a
/// `.part` beside it, its modified time `modified` (seconds) if given. False: not put in
/// place, since `free` said no once it had come.
fn receive(file: &Path, body: &mut impl BufRead, length: u64, modified: Option<u64>, free: impl Fn() -> bool) -> io::Result<bool> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let mut part = file.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let done = (|| {
        let mut f = std::fs::File::create(&part)?;
        let got = io::copy(&mut body.take(length), &mut f)?;
        if got != length {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the file ended early"));
        }
        if let Some(t) = modified {
            f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(t))?;
        }
        f.sync_all()?;
        if !free() {
            return Ok(false);
        }
        std::fs::rename(&part, file).map(|()| true)
    })();
    if !matches!(done, Ok(true)) {
        let _ = std::fs::remove_file(&part);
    }
    done
}

/// Every file under `dir` (not hidden ones, nor ones still arriving), as paths on the card.
fn list(root: &Roots, dir: &Path, out: &mut Vec<serde_json::Value>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.ends_with(".part") {
            continue;
        }
        let Ok(meta) = e.metadata() else { continue };
        if meta.is_dir() {
            list(root, &e.path(), out);
        } else if let Some(path) = root.name(&e.path()) {
            let modified = meta.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
            out.push(serde_json::json!({ "path": path, "size": meta.len(), "modified": modified }));
        }
    }
}

/// The card's free and total bytes.
fn space(root: &Path) -> (u64, u64) {
    fs4::statvfs(root).map_or((0, 0), |s| (s.available_space(), s.total_space()))
}

impl crate::App {
    /// Settings ▸ WI-FI, SHIFT + HOTSPOT: unpair every desktop.
    pub(crate) fn sync_forget(&mut self) {
        self.file_server.sync().lock().unwrap().forget();
        self.sync_tick();
    }

    /// Each frame: what the sync asked of the app. Paired desktops kept in the settings
    /// (and the server running for them, or not), the libraries on the card looked for
    /// again, and the project open here told.
    pub(crate) fn sync_tick(&mut self) {
        self.unit_settings_tick();
        let open = self.path.as_ref().and_then(|p| self.file_server.card_path(p));
        let (changed, rescan, paired) = {
            let mut st = self.file_server.sync().lock().unwrap();
            st.set_open(open);
            (st.take_paired_changed(), st.take_rescan(), st.paired().to_vec())
        };
        if changed {
            self.settings.paired_desktops = paired;
            self.settings.save();
            self.file_server.refresh();
        }
        if rescan {
            self.rescan_card_libraries();
            self.catalog.rescan(&self.settings);
        }
    }

    /// What to show on the controller for the sync: the pairing code while a desktop waits
    /// for it, else that a desktop is syncing.
    pub(crate) fn sync_notice(&self) -> Option<String> {
        self.file_server.sync().lock().unwrap().notice(Instant::now())
    }
}
