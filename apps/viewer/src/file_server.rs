//! The Maschine+'s file server (the controller's Settings ▸ WI-FI ▸ FILES): the SD card
//! in any browser on the network, to look through, download from, upload to and make
//! folders in. Nothing is deleted from here. Plain HTTP on port 80 (8080 if that's
//! taken), a thread for the listener and one a connection; only paths inside the card
//! are served, and those only to a browser that gave the password (src/file_login.rs). Off
//! until switched on; the settings remember which. A paired desktop's
//! sync (`/_deckard/`, src/sync_server.rs) keeps it running with FILES off, when only
//! the sync answers.
//!
//!   POST /anything       the password, typed on the page that asks for it
//!   GET  /folder/        the folder's page
//!   GET  /folder/file    the file
//!   PUT  /folder/file    a file uploaded (the body; written beside, then put in place)
//!   PUT  /folder/new/    a folder made

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::file_login::Login;
use crate::sync_server::SyncState;
use std::thread::JoinHandle;
use std::time::Duration;

/// The ports tried, in order.
const PORTS: [u16; 2] = [80, 8080];
/// A request's head, at most.
const HEAD_MAX: usize = 16 * 1024;
/// Requests answered at a time: from everyone, and from one address.
const MOST: usize = 64;
const MOST_EACH: usize = 16;
/// How long a connection may stand still before it's closed.
const STILL: Duration = Duration::from_secs(30);

/// The requests being answered, by address.
type Crowd = Arc<Mutex<HashMap<IpAddr, usize>>>;

/// A place among them, given up when it's dropped.
struct Place(Crowd, IpAddr);

impl Place {
    /// None: there's no room.
    fn take(crowd: &Crowd, from: IpAddr) -> Option<Place> {
        let mut c = crowd.lock().unwrap();
        if c.values().sum::<usize>() >= MOST || c.get(&from).is_some_and(|n| *n >= MOST_EACH) {
            return None;
        }
        *c.entry(from).or_default() += 1;
        Some(Place(crowd.clone(), from))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut c = self.0.lock().unwrap();
        if let Some(n) = c.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                c.remove(&self.1);
            }
        }
    }
}

struct Running {
    port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

/// What's served: the SD card, with the drive's own storage as its folder [`STICK`].
#[derive(Clone)]
pub(crate) struct Roots {
    pub card: PathBuf,
    pub stick: Option<PathBuf>,
}

/// The stick's folder in paths on the Maschine+, beside the card's.
pub(crate) const STICK: &str = "USB stick";

impl Roots {
    /// The file or folder a URL path names ([`resolve`]).
    pub(crate) fn resolve(&self, url: &str) -> Option<PathBuf> {
        let path = resolve(&self.card, url)?;
        match (&self.stick, path.strip_prefix(self.card.join(STICK))) {
            (Some(stick), Ok(rest)) => Some(stick.join(rest)),
            _ => Some(path),
        }
    }

    pub(crate) fn is_root(&self, path: &Path) -> bool {
        path == self.card || self.stick.as_deref() == Some(path)
    }

    /// `path` as it's named here, `/`s between ([`Roots::resolve`]'s other way).
    pub(crate) fn name(&self, path: &Path) -> Option<String> {
        let names = |p: &Path| p.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect::<Vec<_>>().join("/");
        if let Some(rel) = self.stick.as_ref().and_then(|s| path.strip_prefix(s).ok()) {
            return Some(format!("{STICK}/{}", names(rel)));
        }
        path.strip_prefix(&self.card).ok().map(names)
    }
}

#[derive(Default)]
pub(crate) struct FileServer {
    /// What's served, and the ports to try; none: no files to serve here.
    root: Option<(Roots, Vec<u16>)>,
    running: Option<Running>,
    status: String,
    /// FILES: the browser pages on.
    browse: Arc<AtomicBool>,
    /// The password, and the browsers that gave it.
    login: Arc<Login>,
    /// Where the password is kept.
    password_file: Option<PathBuf>,
    /// The desktops' sync.
    sync: Arc<Mutex<SyncState>>,
}

impl Drop for FileServer {
    fn drop(&mut self) {
        self.set(false);
    }
}

/// `%XX` decoded (`None` if that isn't UTF-8).
pub(crate) fn decode(s: &str) -> Option<String> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            let hex = std::str::from_utf8(&b[i + 1..i + 3]).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            i += 3;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// `s` with everything but letters, digits and `-_.~/` as `%XX`, for a link.
fn encode(s: &str) -> String {
    s.bytes()
        .map(|c| if c.is_ascii_alphanumeric() || b"-_.~/".contains(&c) { (c as char).to_string() } else { format!("%{c:02X}") })
        .collect()
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// The file or folder a URL path names inside `root`, or `None` if it would leave it.
pub(crate) fn resolve(root: &Path, url: &str) -> Option<PathBuf> {
    let path = decode(url.split(['?', '#']).next().unwrap_or(""))?;
    let mut out = root.to_path_buf();
    for c in Path::new(&path).components() {
        match c {
            Component::Normal(p) => out.push(p),
            Component::RootDir | Component::CurDir => {}
            Component::ParentDir | Component::Prefix(_) => return None,
        }
    }
    Some(out)
}

pub(crate) fn reply(s: &mut TcpStream, status: &str, kind: &str, body: &[u8]) -> io::Result<()> {
    write!(s, "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len())?;
    s.write_all(body)
}

/// A folder's page: its folders, then its files, and the upload and new-folder controls.
fn page(dir: &Path, url: &str, stick: bool) -> io::Result<String> {
    let mut entries: Vec<(bool, String, u64)> = std::fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let meta = e.metadata().ok()?;
            (!name.starts_with('.')).then_some((meta.is_dir(), name, meta.len()))
        })
        .collect();
    entries.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.to_lowercase().cmp(&b.1.to_lowercase())));
    let here = decode(url).unwrap_or_default();
    let base = if url.ends_with('/') { url.to_string() } else { format!("{url}/") };
    let mut rows = String::new();
    if here != "/" {
        rows += r#"<tr><td><a href="../">⬑ Up</a></td><td></td></tr>"#;
    }
    if here == "/" && stick {
        rows += &format!("<tr><td><a href=\"/{}/\">📁 {STICK}</a></td><td></td></tr>", encode(STICK));
    }
    for (is_dir, name, len) in &entries {
        let href = format!("{}{}{}", encode(&decode(&base).unwrap_or_default()), encode(name), if *is_dir { "/" } else { "" });
        let size = if *is_dir { String::new() } else { size(*len) };
        let icon = if *is_dir { "📁" } else { "📄" };
        rows += &format!("<tr><td><a href=\"{href}\">{icon} {}</a></td><td>{size}</td></tr>", escape(name));
    }
    Ok(format!(
        r#"<!DOCTYPE html><html><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>DECKARD Plus — {title}</title><style>
body{{font:15px system-ui,sans-serif;background:#151515;color:#eee;margin:0;padding:16px}}
h1{{font-size:18px;margin:0 0 12px;word-break:break-all}} a{{color:#8cf;text-decoration:none}}
table{{width:100%;border-collapse:collapse}} td{{padding:6px 4px;border-bottom:1px solid #2a2a2a}}
td+td{{text-align:right;color:#999;white-space:nowrap}} .bar{{display:flex;gap:8px;margin:0 0 12px;flex-wrap:wrap}}
button,label{{background:#333;color:#eee;border:0;border-radius:4px;padding:8px 12px;font:inherit;cursor:pointer}}
#note{{color:#9c9;margin:0 0 12px}}</style></head><body>
<h1>DECKARD Plus — {place}{title}</h1>
<div class="bar"><label>Upload files<input id="up" type="file" multiple hidden></label><button id="mk">New folder</button></div>
<div id="note"></div><table>{rows}</table>
<script>
const note=document.getElementById('note');
const here=location.pathname.endsWith('/')?location.pathname:location.pathname+'/';
document.getElementById('up').onchange=async e=>{{
  const files=[...e.target.files];
  for(const [i,f] of files.entries()){{
    note.textContent=`Uploading ${{f.name}} (${{i+1}} of ${{files.length}})…`;
    const r=await fetch(here+encodeURIComponent(f.name),{{method:'PUT',body:f}});
    if(r.status==401)return location.reload();
    if(!r.ok){{note.textContent=`${{f.name}}: ${{await r.text()}}`;return;}}
  }}
  location.reload();
}};
document.getElementById('mk').onclick=async()=>{{
  const n=prompt('New folder');
  if(!n)return;
  const r=await fetch(here+encodeURIComponent(n)+'/',{{method:'PUT'}});
  if(r.ok||r.status==401)location.reload();else note.textContent=await r.text();
}};
</script></body></html>"#,
        place = if here.trim_start_matches('/').starts_with(STICK) { "files" } else { "SD card" },
        title = if here == "/" { String::new() } else { escape(&format!(" › {}", here.trim_matches('/'))) },
    ))
}

fn size(n: u64) -> String {
    match n {
        n if n >= 1 << 30 => format!("{:.1} GB", n as f64 / f64::from(1u32 << 30)),
        n if n >= 1 << 20 => format!("{:.1} MB", n as f64 / f64::from(1u32 << 20)),
        n if n >= 1 << 10 => format!("{} KB", n >> 10),
        n => format!("{n} B"),
    }
}

/// One connection: a request read, answered, closed.
fn serve(root: &Roots, browse: &AtomicBool, login: &Login, sync: &Mutex<SyncState>, mut s: TcpStream) -> io::Result<()> {
    s.set_read_timeout(Some(STILL))?;
    s.set_write_timeout(Some(STILL))?;
    let mut r = BufReader::new(s.try_clone()?);
    let mut head = Vec::new();
    while !head.ends_with(b"\r\n\r\n") {
        let before = head.len();
        (&mut r).take((HEAD_MAX - before) as u64).read_until(b'\n', &mut head)?;
        if head.len() == before || (head.len() == HEAD_MAX && !head.ends_with(b"\r\n\r\n")) {
            return reply(&mut s, "400 Bad Request", "text/plain", b"bad request");
        }
    }
    let head = String::from_utf8_lossy(&head);
    let mut lines = head.lines();
    let mut first = lines.next().unwrap_or("").split(' ');
    let (method, url) = (first.next().unwrap_or(""), first.next().unwrap_or("/"));
    let headers: Vec<(String, String)> =
        lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.trim().to_string(), v.trim().to_string())).collect();
    let length: u64 = headers.iter().find(|(k, _)| k.eq_ignore_ascii_case("content-length")).and_then(|(_, v)| v.parse().ok()).unwrap_or(0);
    if url.starts_with("/_deckard/") {
        let req = crate::sync_server::Request { method, url, headers: &headers, length };
        return crate::sync_server::handle(root, sync, &req, &mut r, &mut s);
    }
    if !browse.load(Ordering::Relaxed) {
        return reply(&mut s, "404 Not Found", "text/plain", b"not found");
    }
    if method == "POST" || !login.let_in(&headers) {
        return login.ask(method, url, length, &mut r, &mut s);
    }
    let Some(path) = root.resolve(url) else {
        return reply(&mut s, "404 Not Found", "text/plain", b"not found");
    };
    match method {
        "GET" | "HEAD" if path.is_dir() => {
            if !url.split('?').next().unwrap_or("").ends_with('/') {
                let to = format!("{}/", url.split('?').next().unwrap_or(""));
                write!(s, "HTTP/1.1 301 Moved\r\nLocation: {to}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")?;
                return Ok(());
            }
            let body = page(&path, url.split('?').next().unwrap_or("/"), root.stick.is_some())?;
            reply(&mut s, "200 OK", "text/html; charset=utf-8", body.as_bytes())
        }
        "GET" | "HEAD" if path.is_file() => {
            let mut f = std::fs::File::open(&path)?;
            let len = f.metadata()?.len();
            write!(s, "HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n")?;
            if method == "GET" {
                io::copy(&mut f, &mut s)?;
            }
            Ok(())
        }
        "PUT" if url.split('?').next().unwrap_or("").ends_with('/') => match std::fs::create_dir(&path) {
            Ok(()) => reply(&mut s, "201 Created", "text/plain", b"made"),
            Err(e) if path.parent().is_some_and(Path::is_dir) => reply(&mut s, "409 Conflict", "text/plain", e.to_string().as_bytes()),
            Err(_) => reply(&mut s, "404 Not Found", "text/plain", b"no such folder"),
        },
        "PUT" => {
            if !path.parent().is_some_and(Path::is_dir) || root.is_root(&path) {
                return reply(&mut s, "404 Not Found", "text/plain", b"no such folder");
            }
            let mut part = path.clone().into_os_string();
            part.push(".part");
            let part = PathBuf::from(part);
            let written = (|| {
                let mut f = std::fs::File::create(&part)?;
                let got = io::copy(&mut (&mut r).take(length), &mut f)?;
                if got != length {
                    return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the upload ended early"));
                }
                f.sync_all()?;
                std::fs::rename(&part, &path)
            })();
            match written {
                Ok(()) => reply(&mut s, "201 Created", "text/plain", b"saved"),
                Err(e) => {
                    let _ = std::fs::remove_file(&part);
                    reply(&mut s, "500 Internal Server Error", "text/plain", e.to_string().as_bytes())
                }
            }
        }
        "GET" | "HEAD" => reply(&mut s, "404 Not Found", "text/plain", b"not found"),
        _ => reply(&mut s, "405 Method Not Allowed", "text/plain", b"not allowed"),
    }
}

impl crate::App {
    /// The file server on (with the password typed there, if one was) or off from the
    /// controller, remembered for the next start.
    pub(crate) fn files_set(&mut self, on: bool) {
        let password = self.surface.take_files_password();
        self.files_change(on, password);
    }

    pub(crate) fn files_change(&mut self, on: bool, password: Option<String>) {
        if let Some(password) = password {
            self.file_server.set_password(&password);
        }
        self.file_server.set(on);
        if self.settings.file_server != self.file_server.on() {
            self.settings.file_server = self.file_server.on();
            self.settings.save();
        }
    }
}

impl FileServer {
    /// Serving `root`, on the first of `ports` free (0: any).
    pub(crate) fn with(root: PathBuf, ports: Vec<u16>) -> FileServer {
        let mut f = FileServer::default();
        f.root = Some((Roots { card: root, stick: None }, ports));
        f
    }

    /// With the drive's own storage, at `stick` (made if it's not there).
    pub(crate) fn and_stick(mut self, stick: PathBuf) -> FileServer {
        let made = std::fs::create_dir_all(&stick).is_ok();
        if let Some((roots, _)) = self.root.as_mut().filter(|_| made) {
            roots.stick = Some(stick);
        }
        self
    }

    /// `path` as a path on the card ("Native Instruments/…/x.mxprj"), if it's on it.
    pub(crate) fn card_path(&self, path: &Path) -> Option<String> {
        self.root.as_ref()?.0.name(path)
    }

    /// The desktops' sync, shared with the server's threads.
    pub(crate) fn sync(&self) -> &Arc<Mutex<SyncState>> {
        &self.sync
    }

    /// The SD card (`DECKARD_FILES`, the Maschine+ drive's), if there is one to serve, and
    /// the drive's own storage (`DECKARD_STORAGE`).
    pub(crate) fn from_system() -> FileServer {
        let card = std::env::var_os("DECKARD_FILES").map(|r| FileServer::with(PathBuf::from(r), PORTS.to_vec())).unwrap_or_default();
        let card = match std::env::var_os("HOME") {
            Some(home) => card.keeping_password(PathBuf::from(home).join("files-password")),
            None => card,
        };
        match std::env::var_os("DECKARD_STORAGE") {
            Some(stick) => card.and_stick(PathBuf::from(stick)),
            None => card,
        }
    }

    /// With the password kept in `file`, the one in it taken.
    pub(crate) fn keeping_password(mut self, file: PathBuf) -> FileServer {
        self.login.set(&crate::secret::read(&file));
        self.password_file = Some(file);
        self
    }

    pub(crate) fn password(&self) -> String {
        self.login.password()
    }

    /// A new password, kept; whoever gave the old one has to give it. False: it's too short.
    pub(crate) fn set_password(&mut self, password: &str) -> bool {
        if !crate::secret::good(password) {
            return false;
        }
        self.login.set(password);
        if let Some(Err(e)) = self.password_file.as_ref().map(|f| crate::secret::write(f, password)) {
            eprintln!("files: can't keep the password: {e}");
        }
        true
    }

    pub(crate) fn available(&self) -> bool {
        self.root.is_some()
    }

    /// FILES on: the browser pages served.
    pub(crate) fn on(&self) -> bool {
        self.running.is_some() && self.browse.load(Ordering::Relaxed)
    }

    /// The port it answers on (0 while off).
    pub(crate) fn port(&self) -> u16 {
        self.running.as_ref().map_or(0, |r| r.port)
    }

    pub(crate) fn status(&self) -> &str {
        &self.status
    }

    /// FILES on or off: the browser pages served, or not. Never without a password: one is
    /// made up if there's none yet.
    pub(crate) fn set(&mut self, on: bool) {
        if on && self.root.is_some() && self.password().is_empty() {
            self.set_password(&crate::wifi::new_password());
        }
        self.browse.store(on, Ordering::Relaxed);
        self.refresh();
        if self.root.is_some() {
            self.status = if !on {
                "File server off".into()
            } else if self.running.is_some() {
                "File server on".into()
            } else {
                "The file server couldn't start: its port is taken".into()
            };
        }
    }

    /// Running while FILES is on or a desktop is paired; stopped otherwise.
    pub(crate) fn refresh(&mut self) {
        let wanted = self.browse.load(Ordering::Relaxed) || !self.sync.lock().unwrap().paired().is_empty();
        if !wanted {
            if let Some(mut r) = self.running.take() {
                r.stop.store(true, Ordering::Relaxed);
                if let Some(t) = r.thread.take() {
                    let _ = t.join();
                }
            }
            return;
        }
        let Some((root, ports)) = self.root.clone() else { return };
        if self.running.is_some() {
            return;
        }
        let Some(listener) = ports.iter().find_map(|p| TcpListener::bind(("0.0.0.0", *p)).ok()) else {
            return;
        };
        let port = listener.local_addr().map_or(0, |a| a.port());
        if listener.set_nonblocking(true).is_err() {
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let (browse, login, sync) = (self.browse.clone(), self.login.clone(), self.sync.clone());
        let crowd = Crowd::default();
        let thread = std::thread::Builder::new()
            .name("file-server".into())
            .spawn(move || {
                while !flag.load(Ordering::Relaxed) {
                    match listener.accept() {
                        Ok((s, from)) => {
                            // (No room: closed, and asked again by whoever wants it.)
                            let Some(place) = Place::take(&crowd, from.ip()) else { continue };
                            let (root, browse, login, sync) = (root.clone(), browse.clone(), login.clone(), sync.clone());
                            let _ = s.set_nonblocking(false);
                            std::thread::spawn(move || {
                                let _place = place;
                                let _ = serve(&root, &browse, &login, &sync, s);
                            });
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                        Err(_) => std::thread::sleep(Duration::from_millis(200)),
                    }
                }
            })
            .ok();
        self.running = Some(Running { port, stop, thread });
    }
}
