//! Factory Battery kits enter the existing preset transaction only after a
//! disposable Wine process has returned standard VST3 component state.
use super::{App, Shared};
use deckard_doc::{Chain, Target};
use deckard_library::{Item, Kind};
use deckard_plugins::{
    module::same_class,
    nks::Resolved,
    scan::{Entry, Kind as ScanKind},
    state::{PluginId, State, wrap_chunk},
};
use std::fs;
use std::io::{self, Read};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::{Duration, Instant};

const BATTERY_CID: [u8; 16] = *b"VSTNBa4battery 4";
const MAX_STATE: u64 = 64 * 1024 * 1024;
const DEADLINE: Duration = Duration::from_secs(60);

#[cfg(target_arch = "x86_64")]
const HELPER: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/battery-helper.exe"));
#[cfg(not(target_arch = "x86_64"))]
const HELPER: &[u8] = &[];

pub(super) fn is_factory_kit(item: &Item) -> bool {
    item.kind == Kind::Instrument && !item.user && item.path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("nbkt"))
}

pub(super) struct Load {
    doc: Shared,
    group: u64,
    sound: u64,
    revision: u64,
    worker: Option<Worker>,
}

impl Load {
    pub(super) fn new(app: &App, target: Chain) -> Result<Self, String> {
        let Chain::Sound(g, s) = target else { return Err("Choose an empty Sound to load a Battery kit".into()) };
        let doc = app.doc.clone().ok_or("no project")?;
        let (group, sound, revision) = {
            let d = doc.borrow();
            if !d.chain_slots(target).ok_or("no such Sound")?.is_empty() {
                return Err("Choose an empty Sound to load a Battery kit".into());
            }
            (d.object_id(Target::Group(g)).ok_or("no such Group")?, d.object_id(Target::Sound(g, s)).ok_or("no such Sound")?, d.revision())
        };
        Ok(Self { doc, group, sound, revision, worker: None })
    }

    fn destination_is_current(&self, app: &App, target: Chain) -> bool {
        let Chain::Sound(g, s) = target else { return false };
        if !app.doc.as_ref().is_some_and(|doc| Rc::ptr_eq(doc, &self.doc)) {
            return false;
        }
        let doc = self.doc.borrow();
        // Replacement can preserve IDs for pattern routing. Check revision too.
        self.revision == doc.revision()
            && doc.object_id(Target::Group(g)) == Some(self.group)
            && doc.object_id(Target::Sound(g, s)) == Some(self.sound)
            && doc.chain_slots(target).is_some_and(|slots| slots.is_empty())
    }

    pub(super) fn poll(&mut self, app: &App, target: Chain, item: &Item) -> Option<Result<Resolved, String>> {
        if !self.destination_is_current(app, target) {
            return Some(Err("Battery kit load cancelled because the destination changed".into()));
        }
        if let Some(worker) = &self.worker {
            if Instant::now() >= worker.deadline {
                return Some(Err("Battery 4 timed out while opening the kit".into()));
            }
            return match worker.result.try_recv() {
                Ok(result) => Some(result),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err("The Battery loader stopped before returning the kit".into())),
            };
        }
        let result = factory_entry(&app.catalog.entries).and_then(|entry| Worker::start(entry.clone(), item.path.clone()));
        match result {
            Ok(worker) => {
                self.worker = Some(worker);
                None
            }
            Err(error) => Some(Err(error)),
        }
    }
}

struct Worker {
    result: Receiver<Result<Resolved, String>>,
    cancel: Arc<AtomicBool>,
    deadline: Instant,
}

impl Worker {
    fn start(entry: Entry, kit: PathBuf) -> Result<Self, String> {
        let deadline = Instant::now() + DEADLINE;
        let (sender, result) = mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        std::thread::Builder::new()
            .name("deckard-battery-loader".into())
            .spawn(move || {
                let _ = sender.send(load(&entry, &kit, &stop));
            })
            .map_err(|e| format!("Could not start the Battery loader: {e}"))?;
        Ok(Self { result, cancel, deadline })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

fn factory_entry(entries: &[Entry]) -> Result<&Entry, String> {
    let mut matching = entries.iter().filter(|entry| {
        entry.kind == ScanKind::Vst3
            && entry.instrument
            && entry.maschine_id().and_then(|id| PluginId::parse(&id, &entry.name)).is_some_and(|id| same_class(&id.cid, &BATTERY_CID))
    });
    let entry = matching.next().ok_or("Battery 4 VST3 is required to load this kit")?;
    if matching.next().is_some() {
        return Err("More than one Battery 4 VST3 is registered. Choose one installation in Plug-ins and rescan".into());
    }
    Ok(entry)
}

struct WineModule {
    prefix: PathBuf,
    module: String,
}

impl WineModule {
    fn resolve(entry: &Entry, explicit: Option<PathBuf>, home: Option<PathBuf>) -> Result<Self, String> {
        let bundle = Path::new(&entry.location);
        let name = bundle.file_name().ok_or("Invalid Battery 4 VST3 registration")?;
        if bundle.join("Contents/x86-win").join(name).is_file() {
            return Err("A 32-bit Battery 4 bridge is registered. Rescan a 64-bit Battery 4 installation".into());
        }
        let registered = bundle
            .join("Contents/x86_64-win")
            .join(name)
            .canonicalize()
            .map_err(|_| "Battery 4 requires a registered 64-bit yabridge VST3 module")?;
        let module = if registered.is_dir() {
            registered
                .join("Contents/x86_64-win")
                .join(registered.file_name().ok_or("Invalid Battery bundle")?)
                .canonicalize()
                .map_err(|_| "Battery's Windows bundle has no x86-64 module")?
        } else {
            registered
        };
        if !module.is_file() {
            return Err("The registered Battery 4 Windows module is missing".into());
        }
        // yabridge checks WINEPREFIX first, then the module's ancestors, then
        // Wine's default. An explicit but invalid prefix must not fall through.
        let prefix = explicit
            .or_else(|| module.ancestors().find(|p| p.join("dosdevices").is_dir()).map(Path::to_path_buf))
            .or_else(|| home.map(|path| path.join(".wine")))
            .and_then(|path| path.canonicalize().ok())
            .filter(|path| path.join("dosdevices").is_dir())
            .ok_or("Could not locate the registered Battery 4 Wine prefix")?;
        Ok(Self { module: mapped_path(&prefix, &module)?, prefix })
    }
}

/// Map an absolute, canonical host path. The file itself may be a new output
/// below a canonical parent. Prefer the most specific actual DOS drive alias.
fn mapped_path(prefix: &Path, path: &Path) -> Result<String, String> {
    let drives = fs::read_dir(prefix.join("dosdevices")).map_err(|e| format!("Could not read Wine drives: {e}"))?;
    drives
        .filter_map(|drive| {
            let drive = drive.ok()?;
            let name = drive.file_name();
            let [letter, b':'] = name.as_encoded_bytes() else { return None };
            if !letter.is_ascii_alphabetic() {
                return None;
            }
            let root = drive.path().canonicalize().ok()?;
            let tail = path.strip_prefix(&root).ok()?;
            let tail = tail.to_str()?;
            if tail.split('/').any(|part| part.contains(['\\', ':']) || part.ends_with(['.', ' '])) {
                return None;
            }
            Some((root.components().count(), char::from(letter.to_ascii_uppercase()), tail.replace('/', "\\")))
        })
        .max()
        .map(|(_, drive, tail)| format!("{drive}:\\{tail}"))
        .ok_or_else(|| format!("This path is not mapped in Battery's Wine prefix: {}", path.display()))
}

fn load(entry: &Entry, kit: &Path, cancel: &AtomicBool) -> Result<Resolved, String> {
    let win = WineModule::resolve(entry, std::env::var_os("WINEPREFIX").map(PathBuf::from), std::env::var_os("HOME").map(PathBuf::from))?;
    let wine = std::env::var_os("WINELOADER").filter(|p| !p.is_empty()).unwrap_or_else(|| "wine".into());
    load_in(entry, kit, win, &wine, &std::env::temp_dir(), cancel)
}

fn load_in(
    entry: &Entry,
    kit: &Path,
    win: WineModule,
    wine: &std::ffi::OsStr,
    temp_root: &Path,
    cancel: &AtomicBool,
) -> Result<Resolved, String> {
    if HELPER.is_empty() {
        return Err("This Deckard build has no compatible Battery 4 Wine helper".into());
    }
    let kit = kit.canonicalize().map_err(|e| format!("Could not open the Battery kit: {e}"))?;
    if !kit.is_file() {
        return Err("The Battery kit is not a regular file".into());
    }
    let kit_path = mapped_path(&win.prefix, &kit)?;
    let temp_root = temp_root.canonicalize().map_err(|e| format!("Could not locate temporary files: {e}"))?;
    let temp_root = if mapped_path(&win.prefix, &temp_root).is_ok() {
        temp_root
    } else {
        win.prefix.join("dosdevices/c:").canonicalize().map_err(|_| "Wine needs a mapped temporary folder to load Battery kits")?
    };
    let dir = tempfile::Builder::new()
        .prefix("deckard-battery-")
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir_in(temp_root)
        .map_err(|e| format!("Could not create a private Battery loader directory: {e}"))?;
    let helper = dir.path().join("battery-helper.exe");
    let reply = dir.path().join("state.bin");
    fs::write(&helper, HELPER).map_err(|e| format!("Could not unpack the Battery helper: {e}"))?;
    let mut command = Command::new(wine);
    command
        .env("WINEPREFIX", &win.prefix)
        .arg(mapped_path(&win.prefix, &helper)?)
        .arg(&win.module)
        .arg(kit_path)
        .arg(mapped_path(&win.prefix, &reply)?);
    run_command(command, cancel, DEADLINE)?;
    let component = read_reply(&reply)?;
    let id = entry.maschine_id().ok_or("Invalid Battery 4 VST3 identifier")?;
    let plugin = PluginId::parse(&id, &entry.name).ok_or("Invalid Battery 4 VST3 class")?;
    let chunk = wrap_chunk(&State { component, controller: Vec::new() }, plugin.format, &plugin.cid);
    Ok(Resolved { id, name: entry.name.clone(), chunk, pages: Vec::new() })
}

fn read_reply(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_STATE + 1).read_to_end(&mut bytes))
        .map_err(|e| format!("Battery returned no readable kit state: {e}"))?;
    match bytes.len() as u64 {
        0 => Err("Battery returned empty kit state".into()),
        n if n > MAX_STATE => Err("Battery kit state is too large".into()),
        _ => Ok(bytes),
    }
}

fn run_command(mut command: Command, cancel: &AtomicBool, timeout: Duration) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Battery kit load cancelled".into());
    }
    let deadline = Instant::now() + timeout;
    let mut child = command
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("Could not start the Battery kit helper with Wine: {e}"))?;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                if cancel.load(Ordering::Relaxed) {
                    return Err("Battery kit load cancelled".into());
                }
                if Instant::now() >= deadline {
                    return Err("Battery 4 timed out while opening the kit".into());
                }
                return if status.success() {
                    Ok(())
                } else {
                    Err(match status.code() {
                        Some(4) => "Battery could not open the mapped kit path".into(),
                        Some(5) => "This Battery kit header layout is unsupported".into(),
                        Some(7..=9) => "Wine could not initialize the registered Battery 4 VST3".into(),
                        Some(10) => "This Battery 4 version has no NI preset-reference interface".into(),
                        Some(11) => "Battery rejected the kit reference. Check its installation and Wine path".into(),
                        Some(13..=14) => "Battery could not save the loaded kit state".into(),
                        Some(16) => "Battery 4 timed out while opening the kit".into(),
                        _ => format!("The Battery helper failed ({status})"),
                    })
                };
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
            Err(e) => return Err(format!("Could not wait for the Battery loader: {e}")),
            Ok(None) => {}
        }
        let cancelled = cancel.load(Ordering::Relaxed);
        if cancelled || Instant::now() >= deadline {
            // try_wait has not reaped the leader. Its group cannot be reused.
            // Never stop the shared Wine server or any other plug-in's process.
            unsafe { libc::kill(-(child.id() as libc::pid_t), libc::SIGKILL) };
            let _ = child.wait();
            return Err(if cancelled { "Battery kit load cancelled" } else { "Battery 4 timed out while opening the kit" }.into());
        }
        std::thread::sleep(Duration::from_millis(15));
    }
}

#[cfg(test)]
#[path = "../battery-helper/reference.rs"]
mod reference;
#[cfg(test)]
#[path = "battery_load_tests.rs"]
mod tests;
