//! Ask a bridged Kontakt to open a preset through Wine's X11 file drop.
use crate::state::State;
use crate::{Host, Slot, Why, editor::Editor, scan::Entry};
use std::fmt::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use x11rb::connection::Connection;
use x11rb::protocol::{Event, xproto::*};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;
use x11rb::{CURRENT_TIME, NONE};

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        XdndAware,
        XdndEnter,
        XdndPosition,
        XdndStatus,
        XdndDrop,
        XdndLeave,
        XdndFinished,
        XdndSelection,
        XdndActionCopy,
        uri_list: b"text/uri-list",
    }
}

pub(crate) fn open_snapshot(path: &Path, bytes: &[u8], entry: &Entry, id: &str) -> Result<Vec<u8>, String> {
    let name = &entry.name;
    let prefix = wine_prefix(Path::new(&entry.location));
    let factory_dir = Path::new(r"C:\Program Files\Common Files").join("Native Instruments").join(name);
    super::check_snapshot_paths(bytes, name, &factory_dir, |path| {
        prefix.as_ref().is_none_or(|prefix| {
            path.to_str().and_then(|path| deckard_ni_content::wine_to_host(prefix, path).ok()).is_some_and(|path| path.exists())
        })
    })?;
    open_preset(path, id, name)
}

/// Drop the selected file on the Kontakt rack and retain the state Kontakt saves.
pub(crate) fn open_preset(path: &Path, id: &str, name: &str) -> Result<Vec<u8>, String> {
    let path = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
    if !path.is_file() {
        return Err(format!("{}: not a regular file", path.display()));
    }
    let mut host = Host::default();
    let plugin = host.instance(Slot::Sound { group: 0, sound: 0 }, id, name, &[], 48_000.0)?;
    let editor = Editor::open(&plugin, &format!("Loading {name} preset…"))?;
    let mut pump = || editor.tick();
    let (empty_len, format, cid) = {
        let mut instance = plugin.park(Why::Library);
        (instance.state().component.len(), instance.id.format, instance.id.cid)
    };
    if empty_len == 0 {
        return Err(format!("{name} couldn't save its empty state"));
    }
    let (conn, _) = x11rb::connect(None).map_err(|e| format!("{name} preset drop: {e}"))?;
    drop_file(conn, editor.x11_window(), &file_uri(&path), &mut pump, DROP_TIMEOUTS).map_err(|e| format!("{name} preset drop: {e}"))?;
    let state = wait_for_loaded_state(empty_len, Duration::from_secs(5), || {
        pump();
        plugin.park(Why::Library).state()
    })?;
    Ok(crate::state::wrap_chunk(&state, format, &cid))
}

fn wait_for_loaded_state(empty_len: usize, timeout: Duration, mut read: impl FnMut() -> State) -> Result<State, String> {
    let deadline = Instant::now() + timeout;
    loop {
        let state = read();
        if state.component.len() > empty_len {
            return Ok(state);
        }
        if Instant::now() >= deadline {
            return Err(super::NOT_OPENED.into());
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Use the prefix yabridge selects: the environment, the Windows module's prefix,
/// then Wine's default. Without a local mapping, Kontakt resolves its own paths.
fn wine_prefix(bundle: &Path) -> Option<PathBuf> {
    if let Some(prefix) = std::env::var_os("WINEPREFIX") {
        return Some(prefix.into());
    }
    let module = bundle
        .file_name()
        .and_then(|name| bundle.join("Contents").join(format!("{}-win", std::env::consts::ARCH)).join(name).canonicalize().ok());
    module
        .as_deref()
        .and_then(|module| module.ancestors().find(|ancestor| ancestor.join("dosdevices").is_dir()))
        .map(Path::to_path_buf)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".wine")).filter(|p| p.join("dosdevices").is_dir()))
}

fn file_uri(path: &Path) -> String {
    let mut uri = String::from("file://");
    for &byte in path.as_os_str().as_encoded_bytes() {
        if byte.is_ascii_alphanumeric() || b"/-._~".contains(&byte) {
            uri.push(char::from(byte));
        } else {
            write!(uri, "%{byte:02X}").unwrap();
        }
    }
    uri.push_str("\r\n");
    uri
}

type XResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

struct DropTimeouts {
    target: Duration,
    status: Duration,
    finished: Duration,
}

const DROP_TIMEOUTS: DropTimeouts =
    DropTimeouts { target: Duration::from_secs(3), status: Duration::from_secs(2), finished: Duration::from_secs(15) };

fn drop_file(conn: RustConnection, window: Window, uri: &str, pump: &mut impl FnMut(), timeouts: DropTimeouts) -> XResult<()> {
    // Wine requests the URI on Enter. An editor callback can block while Wine
    // is waiting for that reply, especially during the first editor startup.
    // Keep serving XDND on its own connection while the editor stays on the main thread.
    std::thread::scope(|scope| {
        let worker = std::thread::Builder::new()
            .name("kontakt-file-drop".into())
            .spawn_scoped(scope, move || send_file_drop(conn, window, uri, timeouts))?;
        while !worker.is_finished() {
            pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        worker.join().map_err(|_| "the file drop worker stopped")?
    })
}

fn send_file_drop(conn: RustConnection, window: Window, uri: &str, timeouts: DropTimeouts) -> XResult<()> {
    let atoms = Atoms::new(&conn)?.reply()?;
    let deadline = Instant::now() + timeouts.target;
    let (target, version) = loop {
        if let Some(target) = drop_target(&conn, &atoms, window)? {
            break target;
        }
        if Instant::now() >= deadline {
            return Err("the editor has no file drop target".into());
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    let bounds = conn.get_geometry(target)?.reply()?;
    let coordinates = |x, y| -> XResult<u32> {
        let position = conn.translate_coordinates(target, bounds.root, x, y)?.reply()?;
        Ok((u32::from(position.dst_x as u16) << 16) | u32::from(position.dst_y as u16))
    };
    let source = conn.generate_id()?;
    conn.create_window(0, source, bounds.root, 0, 0, 1, 1, 0, WindowClass::INPUT_ONLY, 0, &CreateWindowAux::new())?.check()?;
    // The source window and its selection are released with this X11 connection.
    claim_selection(&conn, atoms.XdndSelection, source)?;
    let send = |kind, data| {
        conn.send_event(false, target, EventMask::NO_EVENT, ClientMessageEvent::new(32, target, kind, data))?.check()?;
        Ok::<(), Box<dyn std::error::Error + Send + Sync>>(())
    };
    let mut uri_delivered = false;
    let mut wait = |kind, deadline| -> XResult<(bool, bool)> {
        while Instant::now() < deadline {
            match conn.poll_for_event()? {
                Some(Event::SelectionRequest(request)) if request.owner == source && request.selection == atoms.XdndSelection => {
                    let mut property = NONE;
                    if request.requestor == target && request.target == atoms.uri_list {
                        check_selection(&conn, atoms.XdndSelection, source)?;
                        property = if request.property == NONE { request.target } else { request.property };
                        conn.change_property8(PropMode::REPLACE, request.requestor, property, atoms.uri_list, uri.as_bytes())?.check()?;
                    }
                    let reply = SelectionNotifyEvent {
                        response_type: SELECTION_NOTIFY_EVENT,
                        sequence: 0,
                        time: request.time,
                        requestor: request.requestor,
                        selection: request.selection,
                        target: request.target,
                        property,
                    };
                    conn.send_event(false, request.requestor, EventMask::NO_EVENT, reply)?.check()?;
                    uri_delivered |= property != NONE;
                }
                Some(Event::ClientMessage(message)) if message.window == source && message.type_ == kind && message.format == 32 => {
                    let data = message.data.as_data32();
                    if data[0] == target {
                        check_selection(&conn, atoms.XdndSelection, source)?;
                        if kind == atoms.XdndFinished && !uri_delivered {
                            return Err("the editor did not receive the preset URI".into());
                        }
                        return Ok((data[1] & 1 != 0, uri_delivered));
                    }
                }
                Some(Event::SelectionClear(event)) if event.owner == source && event.selection == atoms.XdndSelection => {
                    return Err("another drag took the file drop selection".into());
                }
                None => std::thread::sleep(Duration::from_millis(5)),
                _ => {}
            }
        }
        Err("the editor did not respond to the file drop".into())
    };
    send(atoms.XdndEnter, [source, version << 24, atoms.uri_list, 0, 0])?;
    // The rack is an editor region, and its location depends on the Kontakt view.
    // Start in the lower right, away from the library sidebar. Ask before dropping.
    let position = (|| {
        for (x, y) in [(7, 8), (7, 5), (5, 8), (5, 5)] {
            let x = (u32::from(bounds.width) * x / 10) as i16;
            let y = (u32::from(bounds.height) * y / 10) as i16;
            let point = coordinates(x, y)?;
            let deadline = Instant::now() + timeouts.status;
            let mut offer = || {
                send(atoms.XdndPosition, [source, 0, point, CURRENT_TIME, atoms.XdndActionCopy])?;
                wait(atoms.XdndStatus, deadline)
            };
            let (accepted, delivered) = offer()?;
            // Wine ignores DragEnter's effect. Once it has the URI, give the
            // same rack position a DragOver within its original status deadline.
            if accepted || (delivered && Instant::now() < deadline && offer()?.0) {
                return Ok(());
            }
        }
        Err("the editor rejected the file".into())
    })();
    if let Err(error) = position {
        let _ = send(atoms.XdndLeave, [source, 0, 0, 0, 0]);
        return Err(error);
    }
    send(atoms.XdndDrop, [source, 0, CURRENT_TIME, 0, 0])?;
    // Wine imports the URI on Enter and can report failure even after a drop
    // loads Kontakt. Require delivery and completion, then check saved state.
    wait(atoms.XdndFinished, Instant::now() + timeouts.finished)?;
    Ok(())
}

fn claim_selection(conn: &RustConnection, selection: Atom, source: Window) -> XResult<()> {
    // The owner check and claim must be atomic with respect to other clients.
    // Release the server before pumping the editor or waiting for the target.
    conn.grab_server()?.check()?;
    let result = (|| {
        if conn.get_selection_owner(selection)?.reply()?.owner != NONE {
            return Err("another drag already owns the file drop selection".into());
        }
        conn.set_selection_owner(source, selection, CURRENT_TIME)?.check()?;
        check_selection(conn, selection, source)
    })();
    conn.ungrab_server()?.check()?;
    result
}

fn check_selection(conn: &RustConnection, selection: Atom, source: Window) -> XResult<()> {
    if conn.get_selection_owner(selection)?.reply()?.owner != source {
        return Err("another drag took the file drop selection".into());
    }
    Ok(())
}

fn drop_target(conn: &RustConnection, atoms: &Atoms, window: Window) -> XResult<Option<(Window, u32)>> {
    let mut pending = conn.query_tree(window)?.reply()?.children;
    while let Some(child) = pending.pop() {
        let aware = conn.get_property(false, child, atoms.XdndAware, AtomEnum::ATOM, 0, 1)?.reply()?;
        if let Some(version) = aware.value32().and_then(|mut values| values.next()).filter(|&v| v >= 3)
            && conn.get_window_attributes(child)?.reply()?.map_state == MapState::VIEWABLE
        {
            return Ok(Some((child, version.min(5))));
        }
        pending.extend(conn.query_tree(child)?.reply()?.children);
    }
    Ok(None)
}

#[cfg(test)]
#[path = "kontakt_linux_tests.rs"]
mod tests;
