//! winit 0.30 delivers desktop files on X11 but not on Wayland. Listen for
//! text/uri-list on the main window's own display, leaving socket reads to winit.
use eframe::egui::{Context, Pos2};
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};
use std::io::{ErrorKind, Read};
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{
    wl_data_device::{self, WlDataDevice},
    wl_data_device_manager::{DndAction, WlDataDeviceManager},
    wl_data_offer::{self, WlDataOffer},
    wl_registry::{self, WlRegistry},
    wl_seat::WlSeat,
};
use wayland_client::{Connection, Dispatch, EventQueue, Proxy, QueueHandle, delegate_noop, event_created_child};

const URI_LIST: &str = "text/uri-list";

pub(super) struct Receiver {
    queue: EventQueue<State>,
    device: WlDataDevice,
    state: State,
}

struct State {
    surface: usize,
    hover: Option<(WlDataOffer, Pos2)>,
    transfer: Option<Transfer>,
}

impl Receiver {
    pub(super) fn new(cc: &eframe::CreationContext<'_>) -> Option<Self> {
        let RawDisplayHandle::Wayland(display) = cc.display_handle().ok()?.as_raw() else { return None };
        let RawWindowHandle::Wayland(window) = cc.window_handle().ok()?.as_raw() else { return None };
        // SAFETY: eframe owns the display throughout the app's lifetime. on_exit
        // releases this queue before window teardown. No proxies leave the app.
        let backend = unsafe { wayland_client::backend::Backend::from_foreign_display(display.display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, queue) = registry_queue_init::<State>(&conn).ok()?;
        let qh = queue.handle();
        let manager: WlDataDeviceManager = globals.bind(&qh, 3..=3, ()).ok()?;
        let seat: WlSeat = globals.bind(&qh, 1..=5, ()).ok()?;
        let device = manager.get_data_device(&seat, &qh, ());
        let state = State { surface: window.surface.as_ptr() as usize, hover: None, transfer: None };
        Some(Self { queue, device, state })
    }

    pub(super) fn poll(&mut self, ctx: &Context) -> Option<(Option<Pos2>, Vec<PathBuf>)> {
        self.queue.dispatch_pending(&mut self.state).ok()?;
        self.queue.flush().ok()?;
        // A drag enters without ordinary pointer input. Keep polling when idle.
        let active = self.state.hover.is_some() || self.state.transfer.is_some();
        ctx.request_repaint_after(Duration::from_millis(if active { 16 } else { 100 }));
        let point = |p: Pos2| Some((p.to_vec2() / ctx.zoom_factor()).to_pos2());
        if let Some(transfer) = &mut self.state.transfer {
            let at = point(transfer.at);
            if let Some(files) = transfer.read() {
                self.state.transfer = None;
                return Some((at, files));
            }
            return Some((at, Vec::new()));
        }
        self.state.hover.as_ref().map(|(_, at)| (point(*at), Vec::new()))
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        self.state.leave();
        self.state.transfer = None;
        self.device.release();
        let _ = self.queue.flush();
    }
}

impl State {
    fn leave(&mut self) {
        if let Some((offer, _)) = self.hover.take() {
            offer.destroy();
        }
    }
}

delegate_noop!(State: ignore WlSeat);
delegate_noop!(State: WlDataDeviceManager);
impl Dispatch<WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlDataOffer, AtomicBool> for State {
    fn event(_: &mut Self, _: &WlDataOffer, event: wl_data_offer::Event, files: &AtomicBool, _: &Connection, _: &QueueHandle<Self>) {
        if matches!(event, wl_data_offer::Event::Offer { mime_type } if mime_type == URI_LIST) {
            files.store(true, Ordering::Relaxed);
        }
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    event_created_child!(State, WlDataDevice, [0 => (WlDataOffer, AtomicBool::new(false))]);

    fn event(state: &mut Self, _: &WlDataDevice, event: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        use wl_data_device::Event;
        match event {
            Event::Enter { serial, surface, x, y, id: Some(offer) } => {
                state.leave();
                if surface.id().as_ptr() as usize == state.surface
                    && offer.data::<AtomicBool>().is_some_and(|files| files.load(Ordering::Relaxed))
                {
                    offer.set_actions(DndAction::Copy, DndAction::Copy);
                    offer.accept(serial, Some(URI_LIST.into()));
                    state.hover = Some((offer, Pos2::new(x as f32, y as f32)));
                } else {
                    offer.destroy();
                }
            }
            Event::Motion { x, y, .. } => {
                if let Some((_, at)) = &mut state.hover {
                    *at = Pos2::new(x as f32, y as f32);
                }
            }
            Event::Leave => state.leave(),
            Event::Drop => {
                if let Some((offer, at)) = state.hover.take() {
                    state.transfer = Transfer::start(offer, at);
                }
            }
            // Clipboard offers belong to egui's own data device.
            Event::Selection { id: Some(offer) } => offer.destroy(),
            _ => {}
        }
    }
}

/// Read only after drop. Keep the release position while the source writes,
/// even if the pointer has already left the window.
struct Transfer {
    offer: WlDataOffer,
    at: Pos2,
    input: UnixStream,
    bytes: Vec<u8>,
    started: Instant,
}

impl Transfer {
    fn start(offer: WlDataOffer, at: Pos2) -> Option<Self> {
        let Ok((input, writer)) = UnixStream::pair().and_then(|(r, w)| r.set_nonblocking(true).map(|()| (r, w))) else {
            offer.destroy();
            return None;
        };
        offer.receive(URI_LIST.into(), writer.as_fd());
        Some(Self { offer, at, input, bytes: Vec::new(), started: Instant::now() })
    }

    fn read(&mut self) -> Option<Vec<PathBuf>> {
        let mut buf = [0; 8192];
        while self.bytes.len() < 1024 * 1024 && self.started.elapsed() < Duration::from_secs(10) {
            match self.input.read(&mut buf) {
                Ok(0) => {
                    self.offer.finish();
                    return Some(paths(&self.bytes));
                }
                Ok(n) => self.bytes.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == ErrorKind::WouldBlock => return None,
                Err(_) => break,
            }
        }
        Some(Vec::new())
    }
}

impl Drop for Transfer {
    fn drop(&mut self) {
        self.offer.destroy();
    }
}

fn paths(bytes: &[u8]) -> Vec<PathBuf> {
    String::from_utf8_lossy(bytes)
        .lines()
        .filter_map(|line| url::Url::parse(line).ok())
        .filter(|u| u.scheme() == "file")
        .filter_map(|u| u.to_file_path().ok())
        .collect()
}

#[cfg(test)]
#[path = "wayland_tests.rs"]
mod tests;
