//! Files exported from the window for use in another application (a sampler plug-in,
//! a track, or the Finder). macOS uses the system drag session; Windows and Linux
//! export the file to the configured dragged-samples folder.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

static DRAG_OUT_DIR_PICK_REQUESTED: AtomicBool = AtomicBool::new(false);

pub(crate) fn clear_drag_out_dir_pick_request() {
    DRAG_OUT_DIR_PICK_REQUESTED.store(false, Ordering::Relaxed);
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
    /// Recognize a scene-level slice drop before the body paints.
    ///
    /// The group rectangles are the rectangles saved by the previous body paint. That
    /// lets release handling consume the payload and queue the mutation before this
    /// frame's paint. The group renderer then sees the new flash state and paints it
    /// over the target's normal highlight. The actual document mutation is applied by
    /// `apply_pending_slice_drop` after `layout::body` returns, so the first visible
    /// frame still shows the pre-drop target.
    ///
    /// This is entirely event-loop driven: it stores a timestamp/sentinel, requests a
    /// repaint, and returns. It never sleeps or waits for the animation to finish.
    pub(crate) fn queue_scene_slice_drop(&mut self, ctx: &eframe::egui::Context) {
        if !ctx.input(|i| i.pointer.any_released())
            || !eframe::egui::DragAndDrop::has_payload_of_type::<crate::layout::sampling::DraggedSlices>(ctx)
        {
            return;
        }
        let Some(p) = ctx.input(|i| i.pointer.hover_pos().or_else(|| i.pointer.latest_pos())) else { return };
        let add = ctx.data(|d| d.get_temp::<eframe::egui::Rect>(eframe::egui::Id::new("deckard-group-add")));
        let count = self.doc.as_ref().map_or(0, |d| d.borrow().project().groups.len());
        let group = (0..count).find(|g| {
            ctx.data(|d| d.get_temp::<eframe::egui::Rect>(eframe::egui::Id::new(("deckard-group-tile", *g)))).is_some_and(|r| r.contains(p))
        });
        if add.is_some_and(|r| r.contains(p)) || group.is_some() {
            let _ = eframe::egui::DragAndDrop::take_payload::<crate::layout::sampling::DraggedSlices>(ctx);
            let target = if add.is_some_and(|r| r.contains(p)) { None } else { group };
            self.flash_slice_drop_target(ctx, target);
            self.sampling.pending_slice_drop = Some((self.scene, target));
        }
    }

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
            Err(e) => {
                if e.contains("exported —") || e.contains("slice exported —") {
                    self.status = e;
                } else {
                    self.status = format!("can't drag it out: {e}");
                }
            }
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
                        d.insert_temp(eframe::egui::Id::new("slice-dropout-flash"), (t, color, 0.225f32));
                    });
                    ctx.request_repaint();
                    self.drag_out_slice(ctx, dragged.start, dragged.end);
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
                    ctx.data_mut(|d| d.insert_temp(eframe::egui::Id::new(("slice-drop-flash-pad", g, s)), (t, color, 0.225f32)));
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
                self.drag_out_slice(ctx, drag.start, drag.end);
            }
        } else {
            ctx.data_mut(|d| d.remove::<bool>(id));
        }
    }

    /// Start external drag for a slice range.
    pub(crate) fn drag_out_slice(&mut self, ctx: &eframe::egui::Context, start_frame: usize, end_frame: usize) {
        let Some(sample) = self.sampling.sample.clone() else {
            self.status = "no sample to drag".into();
            return;
        };
        let file = self.sampling.sample_key.as_ref().map(|k| k.3.clone()).unwrap_or_default();
        let exported = self.drag_file_for_sample(&sample, &file, start_frame, end_frame, false);
        #[cfg(any(target_os = "windows", target_os = "linux"))]
        {
            match exported {
                Ok(f) => {
                    if self.settings.drag_out_dir.is_none() {
                        self.status = format!("Saved {} (set Dragged samples folder in Preferences ▸ General)", f.display());
                        DRAG_OUT_DIR_PICK_REQUESTED.store(true, Ordering::Relaxed);
                        self.prefs = Some(7);
                    } else {
                        self.status = format!("Saved {}", f.display());
                    }
                }
                Err(e) => self.status = format!("can't export slice: {e}"),
            }
            return;
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux")))]
        match exported.and_then(|f| start(std::slice::from_ref(&f)).map(|()| f)) {
            Ok(f) => {
                self.status = format!("Dragging {}", f.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned()));
                self.drag_release = true;
            }
            Err(e) => {
                if e.contains("copied file URI") || e.contains("exported —") {
                    self.status = e;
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
    let Some(file) = files.first() else {
        return Err("nothing to drag".into());
    };
    let name = file.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    Err(format!("exported — {name} is in the Dragged samples folder"))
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
        self.flash_sound_target_dur(ctx, g, s, 0.225);
    }

    pub(crate) fn flash_sound_target_fast(&self, ctx: &eframe::egui::Context, g: usize, s: usize) {
        self.flash_sound_target_dur(ctx, g, s, 0.11);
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
        // Group tiles initialize this sentinel when they first paint the flash. That
        // keeps release-to-paint work from consuming the beginning of the animation.
        let t = -1.0;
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
        ctx.data_mut(|d| d.insert_temp(id, (t, color)));
        ctx.request_repaint();
    }

    pub(crate) fn drag_out_dir_preference(&mut self, ui: &mut eframe::egui::Ui) {
        ui.label("Dragged samples");
        ui.vertical(|ui| {
            let shown =
                self.settings.drag_out_dir.as_ref().map_or("Project folder (Samples/Dragged)".to_string(), |p| p.display().to_string());
            ui.label(shown);
            ui.horizontal(|ui| {
                let requested = DRAG_OUT_DIR_PICK_REQUESTED.load(Ordering::Relaxed);
                let needs_pick = requested && self.settings.drag_out_dir.is_none();
                if requested && !needs_pick {
                    DRAG_OUT_DIR_PICK_REQUESTED.store(false, Ordering::Relaxed);
                }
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
                    ui.ctx().request_repaint();
                }
                if resp.clicked()
                    && let Some(p) = rfd::FileDialog::new().pick_folder()
                {
                    self.settings.drag_out_dir = Some(p);
                    DRAG_OUT_DIR_PICK_REQUESTED.store(false, Ordering::Relaxed);
                }
                if ui.add_enabled(self.settings.drag_out_dir.is_some(), eframe::egui::Button::new("Clear")).clicked() {
                    self.settings.drag_out_dir = None;
                }
            });
            ui.add(
                eframe::egui::Label::new(
                    eframe::egui::RichText::new(
                        "FILE DROP exports sliced samples to this folder. If unset, Deckard uses the project Samples/Dragged folder.",
                    )
                    .weak(),
                )
                .wrap(),
            );
        });
        ui.end_row();
        self.dma_latency_preference(ui);
    }
}
