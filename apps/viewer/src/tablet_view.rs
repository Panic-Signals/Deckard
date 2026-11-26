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
    /// The linked code, while the app has linked both panels: the combined tablet's
    /// credential. `None` when unlinked.
    fn linked_code(&self) -> Option<String>;
    /// Link this panel under the combined code.
    fn set_linked(&self, code: [u8; 6]);
    /// Clear the linked code: the combined credential dies.
    fn clear_linked(&self);
    /// Kill the session: every later upgrade is refused.
    fn burn(&self);
    /// Browsers on the page right now: what the live count reads.
    fn connected_count(&self) -> usize;
    /// The mDNS instance name: one service per panel, so each view starts and stops alone.
    fn service_label() -> &'static str;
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
    fn linked_code(&self) -> Option<String> {
        crate::jam_server::Server::linked_code(self)
    }
    fn set_linked(&self, code: [u8; 6]) {
        crate::jam_server::Server::set_linked(self, code);
    }
    fn clear_linked(&self) {
        crate::jam_server::Server::clear_linked(self);
    }
    fn burn(&self) {
        crate::jam_server::Server::burn(self);
    }
    fn connected_count(&self) -> usize {
        crate::jam_server::Server::connected_count(self)
    }
    fn service_label() -> &'static str {
        "Jam"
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
    fn linked_code(&self) -> Option<String> {
        crate::mk3_server::Server::linked_code(self)
    }
    fn set_linked(&self, code: [u8; 6]) {
        crate::mk3_server::Server::set_linked(self, code);
    }
    fn clear_linked(&self) {
        crate::mk3_server::Server::clear_linked(self);
    }
    fn burn(&self) {
        crate::mk3_server::Server::burn(self);
    }
    fn connected_count(&self) -> usize {
        crate::mk3_server::Server::connected_count(self)
    }
    fn service_label() -> &'static str {
        "MK3"
    }
}

/// One link for the run, app-owned: minted on first use, re-applied to every fresh
/// session pair, so a tablet that remembers its token rejoins across view restarts
/// with no retyping. Stopping still burns each session (sockets drop); the code
/// itself lives as long as the app.
#[derive(Default)]
pub struct Link {
    code: Option<[u8; 6]>,
}

impl Link {
    /// An unlinked run: the first link mints the code.
    pub fn new() -> Self {
        Self::default()
    }

    /// Link two live views under the run's code and report the display form.
    /// Idempotent — re-asking while both stay live keeps the same code, so the
    /// laptop's display never churns and tablets' tokens never burn. A restart
    /// takes the same code onto its fresh session, while each panel's own
    /// secrets rotate. Anything short of two live views clears both sessions and
    /// reports `None`, so the link dies the moment either view stops.
    pub fn ensure<A: ViewServer, B: ViewServer>(&mut self, a: &mut View<A>, b: &mut View<B>) -> Option<String> {
        if !a.is_live() || !b.is_live() {
            if let Some(server) = a.server_mut() {
                server.clear_linked();
            }
            if let Some(server) = b.server_mut() {
                server.clear_linked();
            }
            return None;
        }
        let code = *self.code.get_or_insert_with(crate::serve_pairing::fresh_code);
        if let Some(server) = a.server_mut() {
            server.set_linked(code);
        }
        if let Some(server) = b.server_mut() {
            server.set_linked(code);
        }
        a.linked_code()
    }
}
/// One panel's view: closed, or serving with a live session and a cached QR.
pub struct View<S: ViewServer> {
    server: Option<(S, u16)>,
    qr: Option<egui::TextureHandle>,
    error: Option<String>,
    mdns: Option<MdnsAd>,
    /// The LAN IP shown when the mDNS name was refused: degradation, never silence.
    degraded_ip: Option<String>,
    /// Why the live view degrades (mDNS down), if it does. A failed start uses `error`.
    notice: Option<String>,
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
        View { server: None, qr: None, error: None, mdns: None, degraded_ip: None, notice: None }
    }

    /// Serve: bind an ephemeral LAN port with a fresh session. Starting a live view
    /// stops it first, so every start mints fresh secrets.
    pub fn start(&mut self) -> io::Result<u16> {
        self.stop();
        self.error = None;
        self.notice = None;
        match S::start_paired(None) {
            Ok((server, port)) => {
                self.server = Some((server, port));
                self.advertise(port);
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
        if let Some(ad) = self.mdns.take() {
            let _ = ad.daemon.unregister(&ad.fullname);
            let _ = ad.daemon.shutdown();
        }
        self.degraded_ip = None;
        self.notice = None;
    }

    /// Whether anything is serving right now.
    pub fn is_live(&self) -> bool {
        self.server.is_some()
    }

    /// The live server, to feed frames and drain input: `None` when closed.
    /// The app fans every frame out to it beside the settings server, so a
    /// tablet on the view sees the same state — a view nobody feeds renders
    /// perfectly and stays dark.
    pub fn server_mut(&mut self) -> Option<&mut S> {
        self.server.as_mut().map(|(server, _)| server)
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

    /// The linked code, while the app has linked this view: the combined tablet's
    /// credential in display form. `None` when unlinked or closed.
    pub fn linked_code(&self) -> Option<String> {
        self.server.as_ref().and_then(|(server, _)| server.linked_code())
    }
    /// Tablets on the page right now: zero when closed.
    pub fn connected_count(&self) -> usize {
        self.server.as_ref().map_or(0, |(server, _)| server.connected_count())
    }

    /// Why the last start failed, if it did.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }
    /// What the panel states when the view degrades but serves, if it does.
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_deref()
    }

    /// What the panel shows and the QR encodes: the mDNS name while registered,
    /// the LAN IP when the name was refused. `None` only when neither exists.
    fn advertised_host(&self) -> Option<String> {
        if self.mdns.is_some() { Some("deckard.local".to_string()) } else { self.degraded_ip.clone() }
    }

    /// Announce the bound port over mDNS: one `_deckard` service per live panel. A refused
    /// registration degrades to the LAN IP, never to silence.
    fn advertise(&mut self, port: u16) {
        match register_service(S::service_label(), port) {
            Ok(ad) => {
                self.mdns = Some(ad);
            }
            Err(_) => {
                self.degraded_ip = lan_ip();
                self.notice = Some(if self.degraded_ip.is_some() {
                    "mDNS unavailable — join by the IP below.".to_string()
                } else {
                    "mDNS unavailable and no LAN address found.".to_string()
                });
            }
        }
    }
    /// The URL the tablet opens: the mDNS name, the bound port, the session token.
    pub fn url(&self) -> Option<String> {
        let (server, port) = self.server.as_ref()?;
        Some(format!("http://{}:{port}/?t={}", self.advertised_host()?, server.token()?))
    }

    /// The panel's section, one card: start/stop, then the QR beside the address,
    /// code and live count. Narrow enough for a small window. `name` is the
    /// panel ("Jam", "MK3").
    pub fn show(&mut self, ctx: &egui::Context, ui: &mut egui::Ui, name: &str) {
        egui::Frame::group(ui.style()).show(ui, |ui| {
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
            if let Some(notice) = self.notice() {
                ui.label(notice.to_string());
            }
            let Some(url) = self.url() else { return };
            let port = self.port().unwrap_or(0);
            if self.qr.is_none() {
                if let Some(image) = qr_image(&url) {
                    self.qr = Some(ctx.load_texture(format!("tablet-qr-{name}"), image, egui::TextureOptions::LINEAR));
                }
            }
            ui.horizontal_top(|ui| {
                if let Some(qr) = &self.qr {
                    ui.image((qr.id(), egui::Vec2::splat(150.0)));
                }
                ui.vertical(|ui| {
                    if let Some(host) = self.advertised_host() {
                        ui.label(egui::RichText::new(format!("{host}:{port}")).size(14.0).monospace());
                    }
                    if let Some(code) = self.code() {
                        ui.label(egui::RichText::new(format!("code {code}")).size(20.0).monospace());
                    }
                    let count = self.connected_count();
                    ui.label(if count == 1 { "1 tablet connected".to_string() } else { format!("{count} tablets connected") });
                });
            });
        });
    }
}

/// The combined page's address for the QR: this server's `/both` with the linked
/// code (spaceless — a bare query needs no percent-encoding) and the sibling's
/// port, so the page frames the panel it was not served from.
pub fn both_url(host: &str, own_port: u16, sib_port: u16, linked: &str) -> String {
    format!("http://{host}:{own_port}/both?t={}&sib={sib_port}", linked.replace(' ', ""))
}

/// The combined entry: while both views are live (and therefore linked — see
/// `Link::ensure`), the laptop shows the one code and QR that join the tablet
/// to both panels at once. The QR texture follows the link: a fresh code mints
/// a fresh grid, and the entry vanishes with the link.
fn show_both(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    link: &mut Link,
    jam: &mut View<crate::jam_server::Server>,
    mk3: &mut View<crate::mk3_server::Server>,
) {
    let clear_qr = || ctx.data_mut(|data| data.remove::<(String, egui::TextureHandle)>(egui::Id::new("tablet-both-qr")));
    let Some(linked) = link.ensure(jam, mk3) else {
        clear_qr();
        return;
    };
    let (Some(host), Some(jam_port), Some(mk3_port)) = (jam.advertised_host(), jam.port(), mk3.port()) else {
        clear_qr();
        return;
    };
    let qr_id = egui::Id::new("tablet-both-qr");
    let key = linked.replace(' ', "");
    let cached: Option<(String, egui::TextureHandle)> = ctx.data_mut(|data| data.get_temp(qr_id));
    let qr = match cached {
        Some((code, handle)) if code == key => Some(handle),
        _ => {
            let url = both_url(&host, jam_port, mk3_port, &linked);
            qr_image(&url).map(|image| {
                let handle = ctx.load_texture("tablet-both-qr", image, egui::TextureOptions::LINEAR);
                ctx.data_mut(|data| data.insert_temp(qr_id, (key.clone(), handle.clone())));
                handle
            })
        }
    };
    egui::Frame::group(ui.style()).show(ui, |ui| {
        ui.heading("Both panels on a tablet");
        ui.horizontal_top(|ui| {
            if let Some(qr) = &qr {
                ui.image((qr.id(), egui::Vec2::splat(150.0)));
            }
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(format!("code {linked}")).size(20.0).monospace());
                ui.label("one code joins both panels");
                if ui.button("Copy link").clicked() {
                    ui.output_mut(|o| o.commands.push(egui::OutputCommand::CopyText(both_url(&host, jam_port, mk3_port, &linked))));
                }
                if ui.button("Open in browser").clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(both_url(&host, jam_port, mk3_port, &linked)));
                }
            });
        });
    });
}

/// The Tablet View window: one card per panel, stacked so a small window never
/// crops the codes. Mirrors `midi_monitor::window`'s shape: the flag owns the
/// chrome, each view owns its section.
pub fn window(
    ctx: &egui::Context,
    open: &mut bool,
    link: &mut Link,
    jam: &mut View<crate::jam_server::Server>,
    mk3: &mut View<crate::mk3_server::Server>,
) {
    egui::Window::new("Tablet View")
        .open(open)
        .resizable(true)
        .collapsible(false)
        // Wide enough that the headings, buttons and QR rows never wrap at first open:
        // a narrow window clips the buttons and wraps the headings.
        .default_width(380.0)
        .show(ctx, |ui| {
            crate::layout::dialog_style(ui);
            ui.separator();
            jam.show(ctx, ui, "Jam");
            mk3.show(ctx, ui, "MK3");
            show_both(ctx, ui, link, jam, mk3);
            ui.separator();
            ui.label(egui::RichText::new(format!("build {}", env!("DECKARD_GIT_HASH"))).small().weak());
        });
}
/// The QR for a URL, black on white with the required quiet zone: one image pixel
/// per module, so the panel scales it without touching the pattern.
/// Exposed for the mapping test: the panel trusts this grid, so the grid is pinned.
pub(crate) fn qr_image(url: &str) -> Option<egui::ColorImage> {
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

/// The service type both panels advertise under: one type, one instance per panel
/// (`Jam`, `MK3`), so each view registers and withdraws alone.
const SERVICE_TYPE: &str = "_deckard._tcp.local.";

/// A live advertisement: the daemon that answers for it and the name to withdraw.
struct MdnsAd {
    daemon: mdns_sd::ServiceDaemon,
    fullname: String,
}

/// Register this panel's instance under the `deckard` hostname with interface addresses
/// filled in by the library. One service per panel — the brief leaves the shape to the
/// builder, and independent start/stop wants independent records.
fn register_service(label: &str, port: u16) -> mdns_sd::Result<MdnsAd> {
    let daemon = mdns_sd::ServiceDaemon::new()?;
    let info =
        mdns_sd::ServiceInfo::new(SERVICE_TYPE, label, "deckard.local.", (), port, None::<std::collections::HashMap<String, String>>)?
            .enable_addr_auto();
    let fullname = info.get_fullname().to_string();
    daemon.register(info)?;
    Ok(MdnsAd { daemon, fullname })
}

/// The machine's LAN address, without sending a packet: connecting a UDP socket only binds
/// the route, and TEST-NET-1 is unroutable on purpose. `None` off-LAN or unrouted.
fn lan_ip() -> Option<String> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    socket.local_addr().ok().map(|a| a.ip().to_string()).filter(|ip| !ip.starts_with("127."))
}
