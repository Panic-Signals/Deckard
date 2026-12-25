//! Where the pointer is while files are dragged over the window, in the window's
//! points. The windowing layer (winit 0.30) says files are hovering or dropped but not
//! where on macOS and Windows, and the window gets no pointer moves meanwhile, so the
//! system is asked. X11 uses egui's pointer. Wayland provides its own surface coordinates.

use eframe::egui::{self, Context, Pos2};
use std::path::PathBuf;

#[cfg(target_os = "linux")]
mod wayland;

#[derive(Default)]
pub(crate) struct Desktop {
    pub samples: Vec<PathBuf>,
    #[cfg(target_os = "linux")]
    wayland: Option<wayland::Receiver>,
}

impl Desktop {
    pub fn new(_cc: &eframe::CreationContext<'_>) -> Self {
        Self {
            #[cfg(target_os = "linux")]
            wayland: wayland::Receiver::new(_cc),
            ..Default::default()
        }
    }

    fn files(&mut self, ctx: &Context) -> (Option<Pos2>, Vec<PathBuf>) {
        #[cfg(target_os = "linux")]
        if let Some(receiver) = &mut self.wayland
            && let Some(drop) = receiver.poll(ctx)
        {
            return drop;
        }
        let (hovering, dropped) = ctx.input(|i| {
            let dropped: Vec<PathBuf> =
                i.raw.dropped_files.iter().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()).collect();
            (i.raw.hovered_files.iter().any(|f| f.path.as_deref().is_some_and(crate::is_sample_file)), dropped)
        });
        if hovering {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        let at = if hovering || !dropped.is_empty() { pointer(ctx) } else { None };
        (at, dropped)
    }
}

impl crate::App {
    /// Samples go to the row or pad under the pointer once the layout has drawn it.
    pub(crate) fn desktop_files(&mut self, ctx: &Context) {
        let (at, dropped) = self.desktop.files(ctx);
        self.file_drag = at;
        ctx.data_mut(|d| d.remove::<Vec<(egui::Rect, (usize, usize))>>(egui::Id::new(crate::layout::DROP_ROWS)));
        ctx.data_mut(|d| d.remove::<Vec<egui::Rect>>(egui::Id::new(crate::layout::sampling::layers::LANE_RECTS)));
        let (samples, other): (Vec<_>, Vec<_>) = dropped.into_iter().partition(|p| crate::is_sample_file(p));
        self.desktop.samples = samples;
        if let Some(path) = other.into_iter().next() {
            self.open_file(path);
        }
    }
}

pub fn pointer(ctx: &Context) -> Option<Pos2> {
    system(ctx).or_else(|| ctx.input(|i| i.pointer.latest_pos()))
}

/// AppKit: the main window's own idea of the pointer (its content's bottom-left origin).
#[cfg(target_os = "macos")]
fn system(_ctx: &Context) -> Option<Pos2> {
    use objc2::MainThreadMarker;
    use objc2_app_kit::NSApplication;
    let mtm = MainThreadMarker::new()?;
    let app = NSApplication::sharedApplication(mtm);
    let window = app.mainWindow().or_else(|| app.windows().firstObject())?;
    let at = window.mouseLocationOutsideOfEventStream();
    let height = window.contentView()?.frame().size.height;
    Some(Pos2::new(at.x as f32, (height - at.y) as f32))
}

/// Win32: the cursor on the screen (pixels), from the window's inner corner.
#[cfg(windows)]
fn system(ctx: &Context) -> Option<Pos2> {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut p = POINT { x: 0, y: 0 };
    // SAFETY: GetCursorPos only writes the point it's given.
    if unsafe { GetCursorPos(&mut p) } == 0 {
        return None;
    }
    let inner = ctx.input(|i| i.viewport().inner_rect)?;
    let ppp = ctx.pixels_per_point();
    Some(Pos2::new(p.x as f32 / ppp - inner.min.x, p.y as f32 / ppp - inner.min.y))
}

#[cfg(not(any(target_os = "macos", windows)))]
fn system(_ctx: &Context) -> Option<Pos2> {
    None
}
