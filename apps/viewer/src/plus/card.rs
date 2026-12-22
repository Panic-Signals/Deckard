//! The Maschine+'s SD card, as the sync sees it: over Wi-Fi (its file server's
//! `/_deckard/` requests, src/sync_server.rs) or in a card reader on this computer. Both
//! copy through a `.part` file renamed into place, and keep the file's modified time.

use super::plan::{Listing, Stamp};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, SystemTime};

/// Bytes copied so far, and Cancel (a copy stops within one read of it).
#[derive(Default)]
pub(crate) struct Tally {
    pub bytes: AtomicU64,
    pub cancel: AtomicBool,
}

pub(crate) use crate::file_server::STICK;

pub(crate) trait Card: Send + Sync {
    /// Every file under `dir` (a path on the card, `/`s; "" the whole card).
    fn list(&self, dir: &str) -> Result<Listing, String>;
    /// The names of `dir`'s subfolders.
    fn folders(&self, dir: &str) -> Result<Vec<String>, String>;
    /// Free and total bytes.
    fn space(&self) -> Result<(u64, u64), String>;
    /// Free and total bytes on the Maschine+'s USB stick (its files under [`STICK`]), if
    /// files go there.
    fn stick(&self) -> Result<Option<(u64, u64)>, String> {
        Ok(None)
    }
    /// The project open on the Maschine+ (its path on the card), if it says.
    fn open(&self) -> Option<String>;
    /// The card's `path` into `to` (its folders made), modified at `modified`.
    fn fetch(&self, path: &str, to: &Path, modified: u64, t: &Tally) -> Result<(), String>;
    /// `from` to the card's `path`, modified at `modified`.
    fn send(&self, from: &Path, path: &str, modified: u64, t: &Tally) -> Result<(), String>;
    /// Each of `files` sent: whether it was.
    fn send_many(&self, files: &[super::batch::Outgoing], t: &Tally) -> Vec<Result<(), String>> {
        files.iter().map(|o| self.send(&o.from, &o.path, o.modified, t)).collect()
    }
    /// Ask the Maschine+ to look for libraries newly on its card.
    fn rescan(&self);
    /// What tells this card from another ([`ID`] on it); none: it was never synced.
    fn id(&self) -> Result<Option<String>, String> {
        Ok(None)
    }
}

/// The card's file that tells it from another, so what the last sync left on one card isn't
/// taken for what's on the next.
pub(crate) const ID: &str = "DECKARD/.sync-id";

/// The id in that file's `text`.
fn id_in(text: &str) -> Option<String> {
    Some(text.trim().to_string()).filter(|t| !t.is_empty() && t.len() <= 64)
}

/// The card's id, one made for it if it has none.
pub(crate) fn named(card: &dyn Card) -> Result<String, String> {
    if let Some(id) = card.id()? {
        return Ok(id);
    }
    let id: String = crate::sync_server::random::<16>().iter().map(|b| format!("{b:02x}")).collect();
    let file = std::env::temp_dir().join(format!("deckard-sync-{id}"));
    std::fs::write(&file, &id).map_err(|e| format!("{}: {e}", file.display()))?;
    let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let sent = card.send(&file, ID, now, &Tally::default());
    let _ = std::fs::remove_file(&file);
    sent?;
    Ok(id)
}

/// A reader that counts into `t` and stops when it's cancelled.
struct Counted<'a, R> {
    inner: R,
    t: &'a Tally,
}

impl<R: Read> Read for Counted<'_, R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.t.cancel.load(Ordering::Relaxed) {
            // (Not `Interrupted`: what copies tries that again.)
            return Err(io::Error::other("cancelled"));
        }
        let n = self.inner.read(buf)?;
        self.t.bytes.fetch_add(n as u64, Ordering::Relaxed);
        Ok(n)
    }
}

/// A file here, and why reading it failed, if it did (what's sending it only says that its
/// connection failed).
struct Local {
    file: std::fs::File,
    failed: Option<String>,
}

impl Read for Local {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.file.read(buf).inspect_err(|e| self.failed = Some(e.to_string()))
    }
}

/// `from` (`length` bytes) into `to` through `to.part`, modified at `modified`.
pub(crate) fn write_file(from: &mut dyn Read, length: Option<u64>, to: &Path, modified: u64, t: &Tally) -> Result<(), String> {
    let part = write_part(from, length, to, modified, t)?;
    // (Opened to write: Windows doesn't put a file opened only to read on the drive.)
    let done = std::fs::OpenOptions::new().write(true).open(&part).and_then(|f| f.sync_all()).and_then(|()| std::fs::rename(&part, to));
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done.map_err(|e| format!("{}: {e}", to.display()))
}

/// [`write_file`] up to its `.part` beside `to`, not yet on the drive nor put in place:
/// the part.
fn write_part(from: &mut dyn Read, length: Option<u64>, to: &Path, modified: u64, t: &Tally) -> Result<PathBuf, String> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let mut part = to.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let done = (|| -> io::Result<()> {
        let mut f = std::fs::File::create(&part)?;
        let got = io::copy(&mut Counted { inner: from, t }, &mut f)?;
        if length.is_some_and(|l| l != got) {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "the file ended early"));
        }
        f.flush()?;
        f.set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(modified))
    })();
    if let Err(e) = done {
        let _ = std::fs::remove_file(&part);
        return Err(format!("{}: {e}", to.display()));
    }
    Ok(part)
}

/// A file's stamp on this computer.
pub(crate) fn stamp(meta: &std::fs::Metadata) -> Stamp {
    let modified = meta.modified().ok().and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    Stamp { size: meta.len(), modified }
}

/// Every file under `dir` (not hidden ones, nor unfinished ones), by path under `root`.
/// A link to a file is that file. A link to a folder is gone into once, and not at all when
/// it's to a folder listed anyway, or one around it.
pub(crate) fn walk(root: &Path, dir: &Path, out: &mut Listing) {
    walk_into(root, dir, &mut vec![dir.canonicalize().unwrap_or_else(|_| dir.to_path_buf())], out);
}

/// [`walk`], with the folders gone into by a link (and the first one).
fn walk_into(root: &Path, dir: &Path, gone: &mut Vec<PathBuf>, out: &mut Listing) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || name.ends_with(".part") {
            continue;
        }
        let Ok(meta) = std::fs::metadata(e.path()) else { continue };
        if meta.is_dir() {
            if e.file_type().is_ok_and(|t| t.is_symlink()) {
                let Ok(to) = e.path().canonicalize() else { continue };
                if gone.iter().any(|g| to.starts_with(g) || g.starts_with(&to)) {
                    continue;
                }
                gone.push(to);
            }
            walk_into(root, &e.path(), gone, out);
        } else if let Ok(rel) = e.path().strip_prefix(root) {
            let path: Vec<String> = rel.components().map(|c| c.as_os_str().to_string_lossy().into_owned()).collect();
            out.insert(path.join("/"), stamp(&meta));
        }
    }
}

/// The card in a card reader, at `root`.
pub(crate) struct Reader {
    pub root: PathBuf,
}

impl Reader {
    fn at(&self, path: &str) -> Result<PathBuf, String> {
        let mut out = self.root.clone();
        for c in path.split('/').filter(|c| !c.is_empty() && *c != ".") {
            if c == ".." {
                return Err(format!("{path}: outside the card"));
            }
            out.push(c);
        }
        Ok(out)
    }
}

impl Card for Reader {
    fn list(&self, dir: &str) -> Result<Listing, String> {
        let (mut out, at) = (Listing::new(), self.at(dir)?);
        // (Not there is empty; what can't be read isn't.)
        if let Err(e) = std::fs::read_dir(&at)
            && e.kind() != io::ErrorKind::NotFound
        {
            return Err(format!("{}: {e}", at.display()));
        }
        walk(&self.root, &at, &mut out);
        Ok(out)
    }

    fn folders(&self, dir: &str) -> Result<Vec<String>, String> {
        let mut out: Vec<String> = std::fs::read_dir(self.at(dir)?)
            .into_iter()
            .flatten()
            .flatten()
            .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .filter(|n| !n.starts_with('.'))
            .collect();
        out.sort();
        Ok(out)
    }

    fn space(&self) -> Result<(u64, u64), String> {
        fs4::available_space(&self.root)
            .and_then(|free| fs4::total_space(&self.root).map(|total| (free, total)))
            .map_err(|e| format!("{}: {e}", self.root.display()))
    }

    fn open(&self) -> Option<String> {
        None
    }

    fn fetch(&self, path: &str, to: &Path, modified: u64, t: &Tally) -> Result<(), String> {
        let from = self.at(path)?;
        let mut f = std::fs::File::open(&from).map_err(|e| format!("{}: {e}", from.display()))?;
        let length = f.metadata().ok().map(|m| m.len());
        write_file(&mut f, length, to, modified, t)
    }

    fn send(&self, from: &Path, path: &str, modified: u64, t: &Tally) -> Result<(), String> {
        let mut f = std::fs::File::open(from).map_err(|e| format!("{}: {e}", from.display()))?;
        let length = f.metadata().ok().map(|m| m.len());
        write_file(&mut f, length, &self.at(path)?, modified, t)
    }

    /// Each written beside its file, then all of them onto the card at once, then put in
    /// place: one at a time, each waiting for the card, a folder of small files took ages.
    fn send_many(&self, files: &[super::batch::Outgoing], t: &Tally) -> Vec<Result<(), String>> {
        let mut out = Vec::with_capacity(files.len());
        let mut parts = Vec::new();
        for (i, o) in files.iter().enumerate() {
            let part = self.at(&o.path).and_then(|to| {
                let mut f = std::fs::File::open(&o.from).map_err(|e| format!("{}: {e}", o.from.display()))?;
                let length = f.metadata().ok().map(|m| m.len());
                write_part(&mut f, length, &to, o.modified, t).map(|part| (part, to))
            });
            match part {
                Ok(p) => {
                    parts.push((i, p));
                    out.push(Ok(()));
                }
                Err(e) => out.push(Err(e)),
            }
        }
        crate::sync_batch::flush(parts.iter().map(|(_, (part, _))| part.as_path()));
        for (i, (part, to)) in parts {
            if let Err(e) = std::fs::rename(&part, &to) {
                let _ = std::fs::remove_file(&part);
                out[i] = Err(format!("{}: {e}", to.display()));
            }
        }
        out
    }

    fn rescan(&self) {}

    fn id(&self) -> Result<Option<String>, String> {
        let file = self.at(ID)?;
        match std::fs::read_to_string(&file) {
            Ok(t) => Ok(id_in(&t)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(format!("{}: {e}", file.display())),
        }
    }
}

/// A Maschine+ over Wi-Fi: `address` (host, or host:port) and the token pairing gave.
pub(crate) struct Wifi {
    pub address: String,
    pub token: String,
    pub(super) agent: ureq::Agent,
}

/// `s` with what a URL path can't hold %-encoded (`/`s kept).
pub(crate) fn encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~/".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// How long a Maschine+ may say and take nothing, in the middle of a file, before it's lost.
const LOST: Duration = Duration::from_secs(60);

pub(super) fn agent() -> ureq::Agent {
    patient(LOST)
}

fn patient(lost: Duration) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_per_read(Some(lost))
        .timeout_per_write(Some(lost))
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_recv_response(Some(Duration::from_secs(60)))
        .build()
        .into()
}

/// What a Maschine+ that doesn't know this computer's token answers.
pub(crate) const UNKNOWN: &str = "the Maschine+ doesn't know this computer: pair again";

/// Why a project wasn't sent: it's open on the Maschine+ (replaced, its next save there
/// would put back what was replaced).
pub(crate) const OPEN: &str = "it's open on the Maschine+, so it's sent at the next sync, once it's closed there";

pub(super) fn failed(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(401) => UNKNOWN.into(),
        ureq::Error::StatusCode(429) => "too many wrong codes were given: the Maschine+ shows a new one in 15 minutes".into(),
        ureq::Error::StatusCode(n) => format!("the Maschine+ answered {n}"),
        e => format!("can't reach the Maschine+: {e}"),
    }
}

/// `GET /_deckard/hello` at `address`: `{name, version, paired, open}`.
pub(crate) fn hello(address: &str, token: Option<&str>) -> Result<serde_json::Value, String> {
    let mut req = agent().get(format!("http://{address}/_deckard/hello"));
    if let Some(t) = token {
        req = req.header("Authorization", format!("Bearer {t}"));
    }
    let mut res = req.call().map_err(failed)?;
    let text = res.body_mut().read_to_string().map_err(failed)?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("not DECKARD: {e}"))?;
    if v["name"].as_str().is_none() {
        return Err("not DECKARD".into());
    }
    Ok(v)
}

/// What a Maschine+ that's found but doesn't answer is told: its server runs only while
/// FILES is on or a computer is paired with it.
pub(crate) const FILES_OFF: &str =
    "The Maschine+ isn't answering. On it, press SETTINGS, then WI-FI, and turn on FILES. Then press Pair again.";

/// Ask the Maschine+ at `address` to show a pairing code.
pub(crate) fn ask_code(address: &str) -> Result<(), String> {
    match agent().post(format!("http://{address}/_deckard/pair")).send_empty() {
        Ok(_) => Ok(()),
        Err(e @ ureq::Error::StatusCode(_)) => Err(failed(e)),
        Err(_) => Err(FILES_OFF.into()),
    }
}

/// The code shown, with this computer's `name`: the token to keep.
pub(crate) fn pair(address: &str, code: &str, name: &str) -> Result<String, String> {
    let res = agent().post(format!("http://{address}/_deckard/pair/{}", encode(code.trim()))).send(name.as_bytes());
    let mut res = match res {
        Err(ureq::Error::StatusCode(403)) => return Err("not the code the Maschine+ shows (ask for a new one)".into()),
        r => r.map_err(failed)?,
    };
    let text = res.body_mut().read_to_string().map_err(failed)?;
    let v: serde_json::Value = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    v["token"].as_str().map(str::to_string).ok_or_else(|| "no token came back".into())
}

impl Wifi {
    pub(crate) fn new(address: &str, token: &str) -> Wifi {
        Wifi { address: address.to_string(), token: token.to_string(), agent: agent() }
    }

    /// [`Wifi::new`], lost after `lost`.
    #[cfg(test)]
    pub(crate) fn patient(address: &str, token: &str, lost: Duration) -> Wifi {
        Wifi { agent: patient(lost), ..Wifi::new(address, token) }
    }

    fn url(&self, what: &str, path: &str) -> String {
        format!("http://{}/_deckard/{what}/{}", self.address, encode(path.trim_start_matches('/')))
    }

    fn get_json(&self, url: &str) -> Result<serde_json::Value, String> {
        let mut res = self.agent.get(url).header("Authorization", format!("Bearer {}", self.token)).call().map_err(failed)?;
        let text = res.body_mut().with_config().limit(u64::MAX).read_to_string().map_err(failed)?;
        serde_json::from_str(&text).map_err(|e| e.to_string())
    }
}

impl Card for Wifi {
    fn list(&self, dir: &str) -> Result<Listing, String> {
        let v = self.get_json(&self.url("list", dir))?;
        Ok(v["files"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|f| {
                let path = f["path"].as_str()?.to_string();
                Some((path, Stamp { size: f["size"].as_u64()?, modified: f["modified"].as_u64().unwrap_or(0) }))
            })
            .collect())
    }

    fn folders(&self, dir: &str) -> Result<Vec<String>, String> {
        let v = self.get_json(&self.url("folders", dir))?;
        Ok(v["folders"].as_array().into_iter().flatten().filter_map(|f| f.as_str().map(str::to_string)).collect())
    }

    fn space(&self) -> Result<(u64, u64), String> {
        let v = self.get_json(&format!("http://{}/_deckard/space", self.address))?;
        Ok((v["free"].as_u64().unwrap_or(0), v["total"].as_u64().unwrap_or(0)))
    }

    fn stick(&self) -> Result<Option<(u64, u64)>, String> {
        let url = format!("http://{}/_deckard/space/stick", self.address);
        match self.agent.get(&url).header("Authorization", format!("Bearer {}", self.token)).call() {
            // (An earlier DECKARD's, or one without storage of its own.)
            Err(ureq::Error::StatusCode(404)) => return Ok(None),
            Err(e) => return Err(failed(e)),
            Ok(_) => {}
        }
        let v = self.get_json(&url)?;
        Ok(Some((v["free"].as_u64().unwrap_or(0), v["total"].as_u64().unwrap_or(0))))
    }

    fn open(&self) -> Option<String> {
        hello(&self.address, Some(&self.token)).ok()?["open"].as_str().map(str::to_string)
    }

    fn fetch(&self, path: &str, to: &Path, modified: u64, t: &Tally) -> Result<(), String> {
        let res =
            self.agent.get(self.url("files", path)).header("Authorization", format!("Bearer {}", self.token)).call().map_err(failed)?;
        let length = res.headers().get("content-length").and_then(|v| v.to_str().ok()?.parse().ok());
        let mut body = res.into_body().into_reader();
        write_file(&mut body, length, to, modified, t)
    }

    fn send(&self, from: &Path, path: &str, modified: u64, t: &Tally) -> Result<(), String> {
        self.send_one(from, path, modified, t)
    }

    fn send_many(&self, files: &[super::batch::Outgoing], t: &Tally) -> Vec<Result<(), String>> {
        self.batch(files, t)
    }

    fn rescan(&self) {
        let _ = self
            .agent
            .post(format!("http://{}/_deckard/rescan", self.address))
            .header("Authorization", format!("Bearer {}", self.token))
            .send_empty();
    }

    fn id(&self) -> Result<Option<String>, String> {
        match self.agent.get(self.url("files", ID)).header("Authorization", format!("Bearer {}", self.token)).call() {
            Ok(mut res) => Ok(id_in(&res.body_mut().read_to_string().map_err(failed)?)),
            Err(ureq::Error::StatusCode(404)) => Ok(None),
            Err(e) => Err(failed(e)),
        }
    }
}

impl Wifi {
    /// `from` to the card's `path`, in a request of its own.
    pub(super) fn send_one(&self, from: &Path, path: &str, modified: u64, t: &Tally) -> Result<(), String> {
        let f = std::fs::File::open(from).map_err(|e| format!("{}: {e}", from.display()))?;
        let length = f.metadata().map_err(|e| e.to_string())?.len();
        let mut body = Counted { inner: Local { file: f, failed: None }, t };
        let sent = self
            .agent
            .put(self.url("files", path))
            .header("Authorization", format!("Bearer {}", self.token))
            .header("Content-Length", length.to_string())
            .header("X-Deckard-Modified", modified.to_string())
            .send(ureq::SendBody::from_reader(&mut body));
        match (sent, body.inner.failed) {
            (Ok(_), _) => Ok(()),
            (Err(_), _) if t.cancel.load(Ordering::Relaxed) => Err("cancelled".into()),
            (Err(ureq::Error::StatusCode(409)), _) => Err(format!("{}: {OPEN}", path.rsplit('/').next().unwrap_or(path))),
            (Err(_), Some(why)) => Err(format!("{}: {why}", from.display())),
            (Err(e), None) => Err(failed(e)),
        }
    }
}
