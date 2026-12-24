//! Files dragged out of the window onto another application (a sampler plug-in, a
//! track, the Finder): the system's own drag, begun from the mouse press egui saw. The
//! windowing layer has no such thing, so the system is asked (macOS only for now).

use std::path::PathBuf;

fn url_escape_path(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'/' | b'-' | b'_' | b'.' | b'~' | b':' => out.push(b as char),
            _ => out.push_str(&format!("%{:02X}", b)),
        }
    }
    out
}

/// Begin dragging `files` (each there on disk) from where the pointer is. The system
/// takes the mouse from here: the window never hears the button come up.
pub fn start(files: &[PathBuf]) -> Result<(), String> {
    if files.is_empty() {
        return Err("nothing to drag".into());
    }
    if let Some(f) = files.iter().find(|f| !f.is_file()) {
        return Err(format!("{} isn't there", f.display()));
    }
    system(files)
}

impl crate::App {
    /// The file a drag out of the Sampling view gives: the focused zone's sample, or its
    /// stem lane `lane`. The part selected, else the part the zone plays, written as a
    /// WAV in the project's `Samples/Dragged` (once: the same part again is the same
    /// file); `whole`, or a part that's all of it: the file itself.
    pub(crate) fn drag_file(&mut self, lane: Option<usize>, whole: bool) -> Result<PathBuf, String> {
        let st = &self.sampling;
        let (sample, file) = match lane {
            None => (st.sample.clone(), st.sample_key.as_ref().map(|k| k.3.clone())),
            Some(k) => {
                let l = st.lanes.get(k).and_then(Option::as_ref);
                (l.map(|l| l.sample.clone()), l.map(|l| l.file.clone()))
            }
        };
        let (Some(sample), Some(file)) = (sample, file) else { return Err("no sample here".into()) };
        let len = sample.frames.len();
        let (a, b) = if whole { (0, len) } else { self.edit_range().unwrap_or((0, len)) };
        self.drag_file_for_sample(&sample, &file, a, b, whole)
    }

    /// Export a sample range as a WAV file (reused for slice drag/drop).
    pub(crate) fn drag_file_for_sample(
        &mut self,
        sample: &deckard_engine::sample::Sample,
        file: &str,
        a: usize,
        b: usize,
        whole: bool,
    ) -> Result<PathBuf, String> {
        let len = sample.frames.len();
        let (a, b) = (a.min(len), b.min(len));
        if b <= a || sample.rate == 0 {
            return Err("nothing there".into());
        }
        let original = PathBuf::from(file);
        let _ = whole;
        let all = (a, b) == (0, len);
        if all && original.is_file() {
            return Ok(original);
        }
        let dir = self.settings.drag_out_dir.clone().unwrap_or_else(|| self.sample_dir("Samples").join("Dragged"));
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let stem = original.file_stem().map_or("Sample".to_string(), |s| s.to_string_lossy().into_owned());
        let seconds = |f: usize| f as f64 / f64::from(sample.rate);
        let name = if all { format!("{stem}.wav") } else { format!("{stem} {:.3}-{:.3}s.wav", seconds(a), seconds(b)) };
        let target = dir.join(name);
        if !target.is_file() {
            let part = deckard_engine::sample::Sample { rate: sample.rate, frames: sample.frames[a..b].to_vec() };
            deckard_engine::edit::write_wav(&target, &part)?;
        }
        Ok(target)
    }

    /// Drag it out of the window ([`App::drag_file`]).
    pub(crate) fn drag_out(&mut self, lane: Option<usize>, whole: bool) {
        match self.drag_file(lane, whole).and_then(|f| start(std::slice::from_ref(&f)).map(|()| f)) {
            Ok(f) => {
                self.status = format!("Dragging {}", f.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()));
                self.drag_release = true;
            }
            Err(e) => self.status = format!("can't drag it out: {e}"),
        }
    }

    /// Drop a dragged slice onto a sound (internal DnD).
    pub(crate) fn drop_slice_to_sound(&mut self, drag: crate::layout::sampling::DraggedSlice, g: usize, s: usize) {
        let Some(sample) = self.sampling.sample.clone() else {
            self.status = "no sample to drag".into();
            return;
        };
        let file = self.sampling.sample_key.as_ref().map(|k| k.3.clone()).unwrap_or_default();
        match self.drag_file_for_sample(&sample, &file, drag.start, drag.end, false) {
            Ok(path) => self.browse(crate::browser::BrowseAct::LoadFile(path, Some((g, s)))),
            Err(e) => self.status = format!("can't drag slice: {e}"),
        }
    }

    /// Handle a dropped slice payload (sound row or FILE DROP zone).
    pub(crate) fn handle_slice_drop(&mut self, ctx: &eframe::egui::Context) {
        if ctx.input(|i| i.pointer.any_released())
            && eframe::egui::DragAndDrop::has_payload_of_type::<crate::layout::sampling::DraggedSlice>(ctx)
            && let Some(p) = ctx.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos()))
        {
            let rows = ctx
                .data(|d| d.get_temp::<Vec<(eframe::egui::Rect, (usize, usize))>>(eframe::egui::Id::new(crate::layout::DROP_ROWS)))
                .unwrap_or_default();
            let drop_out = ctx.data(|d| d.get_temp::<eframe::egui::Rect>(eframe::egui::Id::new("deckard-slice-dropout-zone")));
            if drop_out.is_some_and(|r| r.contains(p)) {
                if let Some(dragged) = eframe::egui::DragAndDrop::take_payload::<crate::layout::sampling::DraggedSlice>(ctx) {
                    let t = ctx.input(|i| i.time);
                    let color = self
                        .doc
                        .as_ref()
                        .map(|d| {
                            let p = d.borrow();
                            let p = p.project();
                            if self.settings.group_sound_auto_color {
                                crate::layout::sound_colors::auto_color(self.sound)
                            } else {
                                crate::layout::sound_color(p, self.group, self.sound)
                            }
                        })
                        .unwrap_or(eframe::egui::Color32::from_rgb(0xf2, 0xa2, 0x3c));
                    ctx.data_mut(|d| {
                        d.insert_temp(eframe::egui::Id::new("slice-dropout-flash"), (t, color, 0.45f32));
                    });
                    ctx.request_repaint();
                    self.drag_out_slice(dragged.start, dragged.end);
                }
            } else if let Some(&(_, (g, s))) = rows.iter().find(|(r, _)| r.contains(p)) {
                if let Some(dragged) = eframe::egui::DragAndDrop::take_payload::<crate::layout::sampling::DraggedSlice>(ctx) {
                    let t = ctx.input(|i| i.time);
                    let color = self
                        .doc
                        .as_ref()
                        .map(|d| {
                            let pdoc = d.borrow();
                            let pdoc = pdoc.project();
                            if self.settings.group_sound_auto_color {
                                crate::layout::sound_colors::auto_color(s)
                            } else {
                                crate::layout::sound_color(pdoc, g, s)
                            }
                        })
                        .unwrap_or(eframe::egui::Color32::from_rgb(0xf2, 0xa2, 0x3c));
                    ctx.data_mut(|d| d.insert_temp(eframe::egui::Id::new(("slice-drop-flash-pad", g, s)), (t, color, 0.45f32)));
                    ctx.request_repaint();
                    self.drop_slice_to_sound(*dragged, g, s);
                }
            }
        }
    }

    /// On Linux, commit to external drag when a slice drag leaves the window.
    #[cfg(target_os = "linux")]
    pub(crate) fn maybe_external_drag_handoff(&mut self, ctx: &eframe::egui::Context) {
        let id = eframe::egui::Id::new("slice-external-drag-started");
        let active = eframe::egui::DragAndDrop::payload::<crate::layout::sampling::DraggedSlice>(ctx);
        if let Some(drag) = active {
            let outside = ctx.input(|i| {
                let sr = i.raw.screen_rect.unwrap_or(eframe::egui::Rect::EVERYTHING);
                i.pointer.latest_pos().is_some_and(|p| !sr.contains(p))
            });
            let started = ctx.data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
            if outside && !started {
                let drag = *drag;
                ctx.data_mut(|d| d.insert_temp(id, true));
                eframe::egui::DragAndDrop::clear_payload(ctx);
                self.drag_out_slice(drag.start, drag.end);
            }
        } else {
            ctx.data_mut(|d| d.remove::<bool>(id));
        }
    }

    /// Start external drag for a slice range.
    pub(crate) fn drag_out_slice(&mut self, start_frame: usize, end_frame: usize) {
        let Some(sample) = self.sampling.sample.clone() else {
            self.status = "no sample to drag".into();
            return;
        };
        let file = self.sampling.sample_key.as_ref().map(|k| k.3.clone()).unwrap_or_default();
        let exported = self.drag_file_for_sample(&sample, &file, start_frame, end_frame, false);
        #[cfg(target_os = "windows")]
        {
            match exported {
                Ok(f) => {
                    if self.settings.drag_out_dir.is_none() {
                        self.status = format!("Saved {} (set Dragged samples folder in Preferences ▸ General)", f.display());
                        self.prefs = Some(7);
                    } else {
                        self.status = format!("Saved {}", f.display());
                    }
                }
                Err(e) => self.status = format!("can't export slice: {e}"),
            }
            return;
        }
        match exported.and_then(|f| start(std::slice::from_ref(&f)).map(|()| f)) {
            Ok(f) => {
                self.status = format!("Dragging {}", f.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()));
                self.drag_release = true;
            }
            Err(e) => {
                // Internal DnD still works; only show error for real external-drag attempts.
                if e.contains("copied file URI") || e.contains("exported —") {
                    self.status = e;
                } else if e.contains("drop target did not accept file drag")
                    || e.contains("no X11 drop target")
                    || e.contains("drag cancelled")
                {
                    // Likely an internal drag or cancelled drag; don't spam status.
                } else if !e.contains("only on macOS") && !e.contains("not supported") {
                    self.status = format!("can't drag it out: {e}");
                }
            }
        }
    }
}

#[cfg(target_os = "macos")]
fn system(files: &[PathBuf]) -> Result<(), String> {
    mac::start(files)
}

#[cfg(target_os = "linux")]
fn system(files: &[PathBuf]) -> Result<(), String> {
    linux::start(files)
}

#[cfg(target_os = "windows")]
fn system(files: &[PathBuf]) -> Result<(), String> {
    windows_drag::start(files)
}

#[cfg(all(not(target_os = "macos"), not(target_os = "linux"), not(target_os = "windows")))]
fn system(_files: &[PathBuf]) -> Result<(), String> {
    Err("dragging out is not supported on this platform yet".into())
}

#[cfg(target_os = "windows")]
mod windows_drag {
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    /// Windows handoff: export is already done; open Explorer with the file selected
    /// so the user can drag it from Explorer (real OLE DoDragDrop source not implemented).
    pub fn start(files: &[PathBuf]) -> Result<(), String> {
        let Some(file) = files.first() else {
            return Err("nothing to drag".into());
        };
        let arg = format!("/select,{}", file.display());
        Command::new("explorer.exe")
            .arg(&arg)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .or_else(|_| Command::new("explorer").arg(&arg).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn())
            .map_err(|e| format!("could not open Explorer: {e}"))?;
        let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        Err(format!("slice exported — drag it from Explorer ({name})"))
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::path::PathBuf;
    use std::process::{Command, Stdio};

    pub fn start(files: &[PathBuf]) -> Result<(), String> {
        let uris = files
            .iter()
            .map(|p| {
                let p = p.canonicalize().unwrap_or_else(|_| p.clone());
                format!("file://{}", super::url_escape_path(&p.to_string_lossy()))
            })
            .collect::<Vec<_>>();

        let forced = std::env::var("WINIT_UNIX_BACKEND").ok();
        let has_wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
        let has_x11 = std::env::var_os("DISPLAY").is_some();
        let prefer_x11 = forced.as_deref() == Some("x11");
        let prefer_wayland = forced.as_deref() == Some("wayland");

        if prefer_x11 {
            if has_x11 {
                let _ = start_xdnd(&uris);
                // Also show a real GTK4 drag window (user drags from it to file manager).
                if start_gtk4_drag_window(files).is_ok() {
                    return Ok(());
                }
                return copy_uri_list_to_clipboard(&uris, ClipboardKind::X11);
            }
            return Err("WINIT_UNIX_BACKEND=x11 but DISPLAY is not set".into());
        }
        if prefer_wayland {
            if has_wayland {
                if start_gtk4_drag_window(files).is_ok() {
                    return Ok(());
                }
                return copy_uri_list_to_clipboard(&uris, ClipboardKind::WaylandOrX11);
            }
            return Err("WINIT_UNIX_BACKEND=wayland but WAYLAND_DISPLAY is not set".into());
        }

        // Default: try X11 XDND opportunistically; also show GTK4 drag window for real DnD.
        if has_x11 || has_wayland {
            let _ = start_xdnd(&uris);
            if start_gtk4_drag_window(files).is_ok() {
                return Ok(());
            }
            return copy_uri_list_to_clipboard(&uris, if has_wayland { ClipboardKind::WaylandOrX11 } else { ClipboardKind::X11 });
        }
        Err("no Linux display (WAYLAND_DISPLAY/DISPLAY missing)".into())
    }

    fn start_wayland(_files: &[PathBuf], uris: &[String]) -> Result<(), String> {
        // Real Wayland data-device needs window handle+serial; use clipboard URI fallback for now.
        copy_uri_list_to_clipboard(uris, ClipboardKind::WaylandOrX11)
    }

    #[derive(Clone, Copy)]
    enum ClipboardKind {
        X11,
        WaylandOrX11,
    }

    fn copy_uri_list_to_clipboard(uris: &[String], kind: ClipboardKind) -> Result<(), String> {
        let text = uris.join("\r\n") + "\r\n";
        let try_wl = matches!(kind, ClipboardKind::WaylandOrX11);
        if try_wl {
            if clipboard_cmd("wl-copy", &["--type", "text/uri-list"], &text).is_ok() {
                return Err("Native file drag unavailable; copied file URI to clipboard (Ctrl+V in file manager)".into());
            }
        }
        // X11 clipboard fallback.
        if clipboard_cmd("xclip", &["-selection", "clipboard", "-t", "text/uri-list"], &text).is_ok() {
            return Err("Native file drag unavailable; copied file URI to clipboard (Ctrl+V in file manager)".into());
        }
        Err("Native file drag unavailable (and clipboard fallback failed: install wl-copy or xclip)".into())
    }

    fn clipboard_cmd(cmd: &str, args: &[&str], text: &str) -> Result<(), String> {
        let mut c = Command::new(cmd);
        c.args(args);
        c.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null());
        let mut child = c.spawn().map_err(|e| e.to_string())?;
        if let Some(mut stdin) = child.stdin.take() {
            use std::io::Write;
            stdin.write_all(text.as_bytes()).map_err(|e| e.to_string())?;
        }
        let ok = child.wait().map(|s| s.success()).unwrap_or(false);
        if ok { Ok(()) } else { Err("failed".into()) }
    }

    fn start_gtk4_drag_window(files: &[PathBuf]) -> Result<(), String> {
        // Real native file drag via GTK4 window (Wayland/X11). Shows a small drag handle window.
        let py = r#"
import sys, os, urllib.parse, pathlib
paths = sys.argv[1:]
try:
    import gi
    gi.require_version('Gtk', '4.0')
    from gi.repository import Gtk, Gdk, GLib
except Exception as e:
    print('no-gtk4:' + str(e))
    sys.exit(2)

uris = ['file://' + urllib.parse.quote(str(pathlib.Path(p).resolve())) for p in paths]
name = pathlib.Path(paths[0]).name if paths else 'sample.wav'

class App(Gtk.Application):
    def __init__(self):
        super().__init__(application_id='org.deckard.dragout.helper')
    def do_activate(self):
        win = Gtk.ApplicationWindow(application=self)
        win.set_title('Deckard Drag')
        win.set_decorated(False)
        win.set_resizable(False)
        win.set_default_size(220, 56)
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        box.set_margin_top(10); box.set_margin_bottom(10); box.set_margin_start(12); box.set_margin_end(12)
        lbl = Gtk.Label(label='Drag to file manager')
        lbl2 = Gtk.Label(label=name)
        lbl2.set_ellipsize(3)
        box.append(lbl); box.append(lbl2)
        win.set_child(box)

        css = Gtk.CssProvider()
        css.load_from_data(b"window { background: #1a1a1a; color: white; border: 2px solid white; border-radius: 10px; } label { color: white; }")
        Gtk.StyleContext.add_provider_for_display(Gdk.Display.get_default(), css, Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION)

        drag = Gtk.DragSource()
        drag.set_actions(Gdk.DragAction.COPY)
        content = Gdk.ContentProvider.new_union([
            Gdk.ContentProvider.new_for_bytes('text/uri-list', GLib.Bytes.new(('\r\n'.join(uris)+'\r\n').encode('utf-8'))),
            Gdk.ContentProvider.new_for_bytes('text/plain;charset=utf-8', GLib.Bytes.new(('\n'.join(paths)).encode('utf-8'))),
        ])
        drag.set_content(content)
        def on_drag_end(source, drag_obj, delete_data):
            GLib.timeout_add(50, lambda: (win.destroy(), self.quit(), False)[2])
        drag.connect('drag-end', on_drag_end)
        box.add_controller(drag)

        win.present()
        # Auto-close if not used.
        GLib.timeout_add(15000, lambda: (win.destroy(), self.quit(), False)[2])

app = App()
app.run(None)
"#;
        let mut cmd = Command::new("python3");
        cmd.arg("-c").arg(py);
        cmd.args(files.iter().map(|p| p.as_os_str()));
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped());
        let mut child = cmd.spawn().map_err(|e| format!("python3 launch failed: {e}"))?;
        std::thread::sleep(std::time::Duration::from_millis(150));
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            let mut err = String::new();
            if let Some(mut stderr) = child.stderr.take() {
                use std::io::Read;
                let _ = stderr.read_to_string(&mut err);
            }
            let err = err.trim();
            if err.contains("no-gtk4") {
                return Err("Linux file drag needs python3-gi (GTK4)".into());
            }
            if !status.success() {
                return Err(if err.is_empty() { "GTK4 drag helper failed".into() } else { err.lines().next().unwrap_or(err).to_string() });
            }
        }
        std::mem::forget(child);
        Ok(())
    }

    fn start_xdnd(uris: &[String]) -> Result<(), String> {
        // Native XDND (X11/XWayland). Runs in a worker thread.
        let uri_text = uris.join("\r\n") + "\r\n";
        std::thread::spawn(move || {
            if let Err(e) = x11_xdnd::run(&uri_text) {
                eprintln!("[dragout] x11 xdnd: {e}");
            }
        });
        Ok(())
    }

    mod x11_xdnd {
        use x11rb::connection::Connection;
        use x11rb::protocol::Event;
        use x11rb::protocol::xproto::{self, AtomEnum, ConnectionExt as _, EventMask, PropMode, WindowClass};
        use x11rb::wrapper::ConnectionExt;

        pub fn run(uri_text: &str) -> Result<(), String> {
            let (conn, screen_num) = x11rb::connect(None).map_err(|e| format!("X11 connect failed: {e}"))?;
            let screen = &conn.setup().roots[screen_num];
            let root = screen.root;

            let win = conn.generate_id().map_err(|e| e.to_string())?;
            conn.create_window(
                x11rb::COPY_DEPTH_FROM_PARENT,
                win,
                root,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_OUTPUT,
                screen.root_visual,
                &xproto::CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )
            .map_err(|e| e.to_string())?;

            let atom = |name: &[u8]| -> Result<xproto::Atom, String> {
                conn.intern_atom(false, name).map_err(|e| e.to_string())?.reply().map(|r| r.atom).map_err(|e| e.to_string())
            };
            let xdnd_aware = atom(b"XdndAware")?;
            let xdnd_selection = atom(b"XdndSelection")?;
            let xdnd_enter = atom(b"XdndEnter")?;
            let xdnd_position = atom(b"XdndPosition")?;
            let xdnd_status = atom(b"XdndStatus")?;
            let xdnd_action_copy = atom(b"XdndActionCopy")?;
            let xdnd_drop = atom(b"XdndDrop")?;
            let xdnd_leave = atom(b"XdndLeave")?;
            let xdnd_finished = atom(b"XdndFinished")?;
            let xdnd_type_list = atom(b"XdndTypeList")?;
            let uri_list = atom(b"text/uri-list")?;
            let text_plain = atom(b"text/plain;charset=utf-8")?;
            let utf8_string = atom(b"UTF8_STRING")?;
            let targets = atom(b"TARGETS")?;

            conn.change_property32(PropMode::REPLACE, win, xdnd_aware, AtomEnum::ATOM, &[5]).map_err(|e| e.to_string())?;
            conn.change_property32(PropMode::REPLACE, win, xdnd_type_list, AtomEnum::ATOM, &[uri_list, text_plain, utf8_string])
                .map_err(|e| e.to_string())?;
            conn.set_selection_owner(win, xdnd_selection, x11rb::CURRENT_TIME).map_err(|e| e.to_string())?;
            conn.flush().map_err(|e| e.to_string())?;

            let mut target: Option<xproto::Window> = None;
            let mut last_target: Option<xproto::Window> = None;
            let mut accepted = false;
            let mut sent_enter = false;
            let mut saw_press = false;
            let start = std::time::Instant::now();

            // Poll pointer because the source app may still own the grab.
            loop {
                while let Some(ev) = conn.poll_for_event().map_err(|e| e.to_string())? {
                    match ev {
                        Event::ClientMessage(cm) => {
                            if cm.type_ == xdnd_status {
                                accepted = (cm.data.as_data32()[1] & 1) != 0;
                            } else if cm.type_ == xdnd_finished {
                                return Ok(());
                            }
                        }
                        Event::SelectionRequest(sr) => {
                            handle_selection(&conn, &sr, uri_text, targets, uri_list, text_plain, utf8_string)?;
                        }
                        _ => {}
                    }
                }

                let pointer = conn.query_pointer(root).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
                let button1 = pointer.mask.contains(xproto::KeyButMask::BUTTON1);
                let x = pointer.root_x;
                let y = pointer.root_y;
                if button1 {
                    saw_press = true;
                }

                // Give the user a moment to drag out/release; only treat release as drop after press was seen.
                if !button1 && (saw_press || start.elapsed() > std::time::Duration::from_millis(700)) {
                    if let Some(t) = target.or(last_target) {
                        if accepted {
                            let data = [win as u32, 0, x11rb::CURRENT_TIME, 0, 0];
                            send_client(&conn, t, xdnd_drop, data)?;
                            conn.flush().map_err(|e| e.to_string())?;
                            // Wait briefly for selection request / finished.
                            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
                            while std::time::Instant::now() < deadline {
                                if let Some(ev) = conn.poll_for_event().map_err(|e| e.to_string())? {
                                    match ev {
                                        Event::SelectionRequest(sr) => {
                                            handle_selection(&conn, &sr, uri_text, targets, uri_list, text_plain, utf8_string)?
                                        }
                                        Event::ClientMessage(cm) if cm.type_ == xdnd_finished => return Ok(()),
                                        _ => {}
                                    }
                                } else {
                                    std::thread::sleep(std::time::Duration::from_millis(10));
                                }
                            }
                            return Ok(());
                        } else {
                            let _ = send_client(&conn, t, xdnd_leave, [win as u32, 0, 0, 0, 0]);
                            let _ = conn.flush();
                            return Err("drop target did not accept file drag".into());
                        }
                    }
                    if start.elapsed() > std::time::Duration::from_secs(4) {
                        return Err(format!("no X11 drop target (last_target={:?} saw_press={saw_press} pos={x},{y})", last_target));
                    }
                }

                let t = find_xdnd_aware(&conn, root, x, y, xdnd_aware).unwrap_or(None);
                if t != target {
                    if let Some(prev) = target {
                        let _ = send_client(&conn, prev, xdnd_leave, [win as u32, 0, 0, 0, 0]);
                    }
                    if let Some(tt) = t {
                        eprintln!("[dragout] x11 xdnd: target window {tt}");
                    }
                    target = t;
                    sent_enter = false;
                    if let Some(t) = t {
                        last_target = Some(t);
                    }
                }
                if let Some(t) = target {
                    if !sent_enter {
                        let data = [win as u32, (5u32 << 24) | 1, uri_list, 0, 0];
                        send_client(&conn, t, xdnd_enter, data)?;
                        sent_enter = true;
                    }
                    let pos = ((x as u16 as u32) << 16) | (y as u16 as u32);
                    let data = [win as u32, 0, pos, x11rb::CURRENT_TIME, xdnd_action_copy];
                    send_client(&conn, t, xdnd_position, data)?;
                    conn.flush().map_err(|e| e.to_string())?;
                }

                std::thread::sleep(std::time::Duration::from_millis(16));
            }
        }

        fn handle_selection(
            conn: &impl Connection,
            sr: &xproto::SelectionRequestEvent,
            uri_text: &str,
            targets: xproto::Atom,
            uri_list: xproto::Atom,
            text_plain: xproto::Atom,
            utf8_string: xproto::Atom,
        ) -> Result<(), String> {
            let prop = if sr.property == 0 { sr.target } else { sr.property };
            let mut ok = false;
            if sr.target == targets {
                let atoms: [u32; 3] = [uri_list, text_plain, utf8_string];
                conn.change_property32(PropMode::REPLACE, sr.requestor, prop, AtomEnum::ATOM, &atoms).map_err(|e| e.to_string())?;
                ok = true;
            } else if sr.target == uri_list || sr.target == text_plain || sr.target == utf8_string {
                conn.change_property8(PropMode::REPLACE, sr.requestor, prop, sr.target, uri_text.as_bytes()).map_err(|e| e.to_string())?;
                ok = true;
            } else {
                let _ = conn.change_property8(PropMode::REPLACE, sr.requestor, prop, AtomEnum::NONE, &[] as &[u8]);
            }
            let notify = xproto::SelectionNotifyEvent {
                response_type: xproto::SELECTION_NOTIFY_EVENT,
                sequence: 0,
                time: sr.time,
                requestor: sr.requestor,
                selection: sr.selection,
                target: sr.target,
                property: if ok { prop } else { x11rb::NONE },
            };
            conn.send_event(false, sr.requestor, EventMask::NO_EVENT, notify).map_err(|e| e.to_string())?;
            conn.flush().map_err(|e| e.to_string())?;
            Ok(())
        }

        fn find_xdnd_aware(
            conn: &impl Connection,
            root: xproto::Window,
            x: i16,
            y: i16,
            xdnd_aware: xproto::Atom,
        ) -> Result<Option<xproto::Window>, String> {
            let mut win = root;
            let mut last_aware = None;
            let mut cur_x = x;
            let mut cur_y = y;
            loop {
                // Check current window
                let prop = conn
                    .get_property(false, win, xdnd_aware, AtomEnum::ATOM, 0, 1)
                    .map_err(|e| e.to_string())?
                    .reply()
                    .map_err(|e| e.to_string())?;
                if prop.value_len > 0 {
                    last_aware = Some(win);
                }
                let q = conn.query_pointer(win).map_err(|e| e.to_string())?.reply().map_err(|e| e.to_string())?;
                let child = q.child;
                cur_x = q.win_x;
                cur_y = q.win_y;
                if child == x11rb::NONE || child == win {
                    break;
                }
                win = child;
            }
            let _ = (cur_x, cur_y);
            Ok(last_aware)
        }

        fn send_client(conn: &impl Connection, window: xproto::Window, type_: xproto::Atom, data: [u32; 5]) -> Result<(), String> {
            let event = xproto::ClientMessageEvent {
                response_type: xproto::CLIENT_MESSAGE_EVENT,
                format: 32,
                sequence: 0,
                window,
                type_,
                data: xproto::ClientMessageData::from(data),
            };
            conn.send_event(false, window, EventMask::NO_EVENT, event).map_err(|e| e.to_string())?;
            Ok(())
        }
    }
}

#[cfg(test)]
#[path = "drag_out_tests.rs"]
mod drag_out_tests;

#[cfg(target_os = "macos")]
mod mac {
    use objc2::rc::Retained;
    use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{AnyThread as _, MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_app_kit::{
        NSApplication, NSDragOperation, NSDraggingContext, NSDraggingItem, NSDraggingSession, NSDraggingSource, NSEvent,
        NSEventModifierFlags, NSEventType, NSWorkspace,
    };
    use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString, NSURL};
    use std::cell::RefCell;
    use std::path::PathBuf;

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "DeckardDragSource"]
        struct Source;

        unsafe impl NSObjectProtocol for Source {}

        unsafe impl NSDraggingSource for Source {
            /// A copy, wherever it's dropped: the file stays where it is.
            #[unsafe(method(draggingSession:sourceOperationMaskForDraggingContext:))]
            fn mask(&self, _session: &NSDraggingSession, _context: NSDraggingContext) -> NSDragOperation {
                NSDragOperation::Copy
            }
        }
    );

    thread_local! {
        /// The drag's source: the session doesn't keep it.
        static SOURCE: RefCell<Option<Retained<Source>>> = const { RefCell::new(None) };
    }

    pub fn start(files: &[PathBuf]) -> Result<(), String> {
        let mtm = MainThreadMarker::new().ok_or("not on the main thread")?;
        let app = NSApplication::sharedApplication(mtm);
        let window =
            app.mainWindow().or_else(|| app.keyWindow()).or_else(|| app.windows().firstObject()).ok_or("no window to drag from")?;
        let view = window.contentView().ok_or("no view to drag from")?;
        let at = window.mouseLocationOutsideOfEventStream();
        // The press (or the move since) the drag begins from: the event being handled if
        // it's the mouse's, else one made where the pointer is.
        let mouse = |e: &Retained<NSEvent>| matches!(e.r#type(), NSEventType::LeftMouseDown | NSEventType::LeftMouseDragged);
        let event = match app.currentEvent().filter(mouse) {
            Some(e) => e,
            None => NSEvent::mouseEventWithType_location_modifierFlags_timestamp_windowNumber_context_eventNumber_clickCount_pressure(
                NSEventType::LeftMouseDragged,
                at,
                NSEventModifierFlags::empty(),
                objc2_foundation::NSProcessInfo::processInfo().systemUptime(),
                window.windowNumber(),
                None,
                0,
                1,
                1.0,
            )
            .ok_or("no mouse press to drag from")?,
        };
        let here = view.convertPoint_fromView(at, None);
        let workspace = NSWorkspace::sharedWorkspace();
        let items: Vec<Retained<NSDraggingItem>> = files
            .iter()
            .enumerate()
            .map(|(k, f)| {
                let path = NSString::from_str(&f.to_string_lossy());
                let url = NSURL::fileURLWithPath(&path);
                let item = NSDraggingItem::initWithPasteboardWriter(NSDraggingItem::alloc(), ProtocolObject::from_ref(&*url));
                // What's seen under the pointer: the file's icon (each a little off the last).
                let icon = workspace.iconForFile(&path);
                let off = 6.0 * k as f64;
                let frame = NSRect::new(NSPoint::new(here.x - 24.0 + off, here.y - 24.0 - off), NSSize::new(48.0, 48.0));
                // SAFETY: an image is contents a dragging item takes.
                unsafe { item.setDraggingFrame_contents(frame, Some(&icon)) };
                item
            })
            .collect();
        let source: Retained<Source> = unsafe { msg_send![Source::alloc(mtm), init] };
        view.beginDraggingSessionWithItems_event_source(&NSArray::from_retained_slice(&items), &event, ProtocolObject::from_ref(&*source));
        SOURCE.with(|s| *s.borrow_mut() = Some(source));
        Ok(())
    }
}

impl crate::App {
    pub(crate) fn flash_sound_target(&self, ctx: &eframe::egui::Context, g: usize, s: usize) {
        self.flash_sound_target_dur(ctx, g, s, 0.45);
    }

    pub(crate) fn flash_sound_target_fast(&self, ctx: &eframe::egui::Context, g: usize, s: usize) {
        self.flash_sound_target_dur(ctx, g, s, 0.22);
    }

    pub(crate) fn flash_sound_target_dur(&self, ctx: &eframe::egui::Context, g: usize, s: usize, dur: f32) {
        let t = ctx.input(|i| i.time);
        let color = self
            .doc
            .as_ref()
            .map(|d| {
                let pdoc = d.borrow();
                let pdoc = pdoc.project();
                if self.settings.group_sound_auto_color {
                    crate::layout::sound_colors::auto_color(s)
                } else {
                    crate::layout::sound_color(pdoc, g, s)
                }
            })
            .unwrap_or(eframe::egui::Color32::from_rgb(0xf2, 0xa2, 0x3c));
        ctx.data_mut(|d| d.insert_temp(eframe::egui::Id::new(("slice-drop-flash-pad", g, s)), (t, color, dur)));
        ctx.request_repaint();
    }

    pub(crate) fn flash_slice_drop_target(&self, ctx: &eframe::egui::Context, group: Option<usize>) {
        let t = ctx.input(|i| i.time);
        let color = self
            .doc
            .as_ref()
            .map(|d| {
                let pdoc = d.borrow();
                let pdoc = pdoc.project();
                match group {
                    Some(g) => crate::layout::group_color(pdoc, g),
                    None => {
                        if self.settings.group_sound_auto_color {
                            crate::layout::sound_colors::auto_color(self.sound)
                        } else {
                            crate::layout::sound_color(pdoc, self.group, self.sound)
                        }
                    }
                }
            })
            .unwrap_or(eframe::egui::Color32::from_rgb(0xf2, 0xa2, 0x3c));
        let id = match group {
            Some(g) => eframe::egui::Id::new(("slice-drop-flash-group", g)),
            None => eframe::egui::Id::new("slice-drop-flash-group-add"),
        };
        ctx.data_mut(|d| d.insert_temp(id, (t, color, 2.0f32)));
        ctx.request_repaint();
    }

    pub(crate) fn drag_out_dir_preference(&mut self, ui: &mut eframe::egui::Ui) {
        ui.label("Dragged samples");
        ui.vertical(|ui| {
            let shown =
                self.settings.drag_out_dir.as_ref().map_or("Project folder (Samples/Dragged)".to_string(), |p| p.display().to_string());
            ui.label(shown);
            ui.horizontal(|ui| {
                let needs_pick = self.settings.drag_out_dir.is_none();
                let pulse = if needs_pick { (ui.input(|i| i.time) * 3.5).sin() as f32 * 0.5 + 0.5 } else { 0.0 };
                let choose = if needs_pick {
                    let fill = eframe::egui::Color32::from_rgba_unmultiplied(242, 162, 60, (70.0 + pulse * 140.0) as u8);
                    let stroke = eframe::egui::Stroke::new(
                        1.5,
                        eframe::egui::Color32::from_rgba_unmultiplied(255, 220, 140, (140.0 + pulse * 115.0) as u8),
                    );
                    eframe::egui::Button::new(eframe::egui::RichText::new("Choose…").color(eframe::egui::Color32::WHITE).strong())
                        .fill(fill)
                        .stroke(stroke)
                } else {
                    eframe::egui::Button::new("Choose…")
                };
                let resp = ui.add(choose);
                if needs_pick {
                    let glow = eframe::egui::Color32::from_rgba_unmultiplied(255, 190, 90, (25.0 + pulse * 80.0) as u8);
                    ui.painter().rect_stroke(
                        resp.rect.expand(2.0 + pulse * 2.0),
                        4.0,
                        eframe::egui::Stroke::new(2.0, glow),
                        eframe::egui::StrokeKind::Outside,
                    );
                }
                if resp.clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_folder()
                {
                    self.settings.drag_out_dir = Some(p);
                }
                if ui.add_enabled(self.settings.drag_out_dir.is_some(), eframe::egui::Button::new("Clear")).clicked() {
                    self.settings.drag_out_dir = None;
                }
                if needs_pick {
                    ui.ctx().request_repaint();
                }
            });
            ui.add(
                eframe::egui::Label::new(eframe::egui::RichText::new("On Windows, FILE DROP exports the slice WAV to this folder.").weak())
                    .wrap(),
            );
        });
        ui.end_row();
        self.dma_latency_preference(ui);
    }
}
