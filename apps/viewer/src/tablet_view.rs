//! The tablet view: one serving session per panel, started and stopped from the app.
//!
//! A view is closed, or serving on an ephemeral LAN port with a live session: the page joins
//! with the long token (the QR) or the six-digit code (typed). Stopping burns both and drops
//! the server, so the URL dies with the view. No sockets here — binding, checking and burning
//! are the servers' API; this module is the state machine and the panel contents.

use eframe::egui;

use std::io;

/// What a panel's server gives the view: start paired, report the session, burn it.
pub trait ViewServer: Sized {
    /// Bind all interfaces with a fresh session; the port is ephemeral, the bound one returns.
    fn start_paired(port: Option<u16>) -> io::Result<(Self, u16)>;
    /// The session token, while live: what the QR encodes.
    fn token(&self) -> Option<String>;
    /// The session code, while live: what the laptop shows, large.
    fn code(&self) -> Option<String>;
    /// Kill the session: every later upgrade is refused.
    fn burn(&self);
    /// Browsers on the page right now: what the live count reads.
    fn connected_count(&self) -> usize;
}

impl ViewServer for crate::jam_server::Server {
    fn start_paired(port: Option<u16>) -> io::Result<(Self, u16)> {
        crate::jam_server::Server::start_paired(port)
    }
    fn token(&self) -> Option<String> {
        crate::jam_server::Server::token(self)
    }
    fn code(&self) -> Option<String> {
        crate::jam_server::Server::code(self)
    }
    fn burn(&self) {
        crate::jam_server::Server::burn(self);
    }
    fn connected_count(&self) -> usize {
        crate::jam_server::Server::connected_count(self)
    }
}

impl ViewServer for crate::mk3_server::Server {
    fn start_paired(port: Option<u16>) -> io::Result<(Self, u16)> {
        crate::mk3_server::Server::start_paired(port)
    }
    fn token(&self) -> Option<String> {
        crate::mk3_server::Server::token(self)
    }
    fn code(&self) -> Option<String> {
        crate::mk3_server::Server::code(self)
    }
    fn burn(&self) {
        crate::mk3_server::Server::burn(self);
    }
    fn connected_count(&self) -> usize {
        crate::mk3_server::Server::connected_count(self)
    }
}

/// One panel's view: closed, or serving with a live session and a cached QR.
pub struct View<S: ViewServer> {
    server: Option<(S, u16)>,
    qr: Option<egui::TextureHandle>,
    error: Option<String>,
}

/// A closed view is the default: the menu opens the window, not the airwaves.
impl<S: ViewServer> Default for View<S> {
    fn default() -> Self {
        Self::closed()
    }
}

impl<S: ViewServer> View<S> {
    /// A view that serves nothing yet.
    pub fn closed() -> Self {
        View { server: None, qr: None, error: None }
    }

    /// Serve: bind an ephemeral LAN port with a fresh session. Starting a live view
    /// stops it first, so every start mints fresh secrets.
    pub fn start(&mut self) -> io::Result<u16> {
        self.stop();
        self.error = None;
        match S::start_paired(None) {
            Ok((server, port)) => {
                self.server = Some((server, port));
                Ok(port)
            }
            Err(e) => {
                self.error = Some(format!("can't start the view: {e}"));
                Err(e)
            }
        }
    }

    /// Stop serving: the session burns, the sockets drop, the QR goes with them.
    pub fn stop(&mut self) {
        if let Some((server, _)) = self.server.take() {
            server.burn();
        }
        self.qr = None;
    }

    /// Whether anything is serving right now.
    pub fn is_live(&self) -> bool {
        self.server.is_some()
    }

    /// The bound port, while live.
    pub fn port(&self) -> Option<u16> {
        self.server.as_ref().map(|(_, port)| *port)
    }

    /// The session token, while live.
    pub fn token(&self) -> Option<String> {
        self.server.as_ref().and_then(|(server, _)| server.token())
    }

    /// The session code, while live, in display form.
    pub fn code(&self) -> Option<String> {
        self.server.as_ref().and_then(|(server, _)| server.code())
    }

    /// Tablets on the page right now: zero when closed.
    pub fn connected_count(&self) -> usize {
        self.server.as_ref().map_or(0, |(server, _)| server.connected_count())
    }

    /// Why the last start failed, if it did.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    /// The URL the tablet opens: the mDNS name, the bound port, the session token.
    pub fn url(&self) -> Option<String> {
        let (server, port) = self.server.as_ref()?;
        Some(format!("http://deckard.local:{port}/?t={}", server.token()?))
    }

    /// The panel's section: start/stop, the QR, the large-type address and code,
    /// the live count. `name` is the panel ("Jam", "MK3").
    pub fn show(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, name: &str) {
        ui.heading(format!("{name} on a tablet"));
        if self.is_live() {
            if ui.button(format!("Stop the {name} view")).clicked() {
                self.stop();
            }
        } else if ui.button(format!("Start the {name} view")).clicked() {
            let _ = self.start();
        }
        if let Some(error) = self.error() {
            ui.colored_label(egui::Color32::RED, error.to_string());
        }
        let Some(url) = self.url() else { return };
        let port = self.port().unwrap_or(0);
        if self.qr.is_none() {
            if let Some(image) = qr_image(&url) {
                self.qr = Some(ctx.load_texture(format!("tablet-qr-{name}"), image, egui::TextureOptions::LINEAR));
            }
        }
        if let Some(qr) = &self.qr {
            ui.image((qr.id(), egui::Vec2::splat(196.0)));
        }
        ui.label(egui::RichText::new(format!("deckard.local:{port}")).size(28.0).monospace());
        if let Some(code) = self.code() {
            ui.label(egui::RichText::new(format!("code {code}")).size(28.0).monospace());
        }
        let count = self.connected_count();
        ui.label(if count == 1 { "1 tablet connected".to_string() } else { format!("{count} tablets connected") });
    }
}

/// The Tablet View window: a section per panel. Mirrors `midi_monitor::window`'s shape:
/// the flag owns the chrome, each view owns its section.
pub fn window(ctx: &egui::Context, open: &mut bool, jam: &mut View<crate::jam_server::Server>, mk3: &mut View<crate::mk3_server::Server>) {
    egui::Window::new("Tablet View").open(open).resizable(true).collapsible(false).show(ctx, |ui| {
        crate::layout::dialog_style(ui);
        ui.horizontal_top(|ui| {
            jam.show(ctx, ui, "Jam");
            ui.separator();
            mk3.show(ctx, ui, "MK3");
        });
    });
}
/// The QR for a URL, black on white with the required quiet zone: one image pixel
/// per module, so the panel scales it without touching the pattern.
fn qr_image(url: &str) -> Option<egui::ColorImage> {
    use qrcode::Color;
    let code = qrcode::QrCode::new(url.as_bytes()).ok()?;
    let width = code.width();
    let quiet = 4;
    let side = width + quiet * 2;
    let colors = code.to_colors();
    let mut pixels = Vec::with_capacity(side * side);
    for y in 0..side {
        for x in 0..side {
            let dark = x >= quiet
                && x < width + quiet
                && y >= quiet
                && y < width + quiet
                && matches!(colors[(y - quiet) * width + (x - quiet)], Color::Dark);
            pixels.push(if dark { egui::Color32::BLACK } else { egui::Color32::WHITE });
        }
    }
    Some(egui::ColorImage { size: [side, side], source_size: egui::Vec2::splat(side as f32), pixels })
}
