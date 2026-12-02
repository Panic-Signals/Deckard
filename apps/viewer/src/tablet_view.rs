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
        View { server: None, error: None, mdns: None, degraded_ip: None, notice: None }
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

    /// Serve on `port` — the tablet's, from the app's settings — or a free one when it is taken.
    ///
    /// The port is fixed on purpose: a tablet's home-screen icon saves host, port and token
    /// together, so an ephemeral port buries the icon on every restart. When the fixed port is
    /// busy the view still serves — the saved address is what pays for it, and `notice` says so.
    pub fn start_at(&mut self, port: Option<u16>) -> io::Result<u16> {
        self.stop();
        self.error = None;
        self.notice = None;
        let mut fell_back = None;
        let (server, bound) = match S::start_paired(port) {
            Ok(started) => started,
            Err(e) if port.is_some() && e.kind() == io::ErrorKind::AddrInUse => {
                let wanted = port.unwrap_or_default();
                match S::start_paired(None) {
                    Ok(started) => {
                        fell_back = Some(format!(
                            "port {wanted} is in use, so this view is on {} — a saved tablet address will not reach it",
                            started.1
                        ));
                        started
                    }
                    Err(fallback) => {
                        self.error = Some(format!("can't start the view: {fallback}"));
                        return Err(fallback);
                    }
                }
            }
            Err(e) => {
                self.error = Some(format!("can't start the view: {e}"));
                return Err(e);
            }
        };
        self.server = Some((server, bound));
        self.advertise(bound);
        // Both notices matter and the port one is the worse news: it outranks an mDNS degradation.
        if fell_back.is_some() {
            self.notice = fell_back;
        }
        Ok(bound)
    }

    /// The URL the tablet opens: the mDNS name, the bound port, the session token.
    pub fn url(&self) -> Option<String> {
        let (server, port) = self.server.as_ref()?;
        Some(format!("http://{}:{port}/?t={}", self.advertised_host()?, server.token()?))
    }
}

/// The combined page's address for the QR: this server's `/both` with the linked
/// code (spaceless — a bare query needs no percent-encoding) and the sibling's
/// port, so the page frames the panel it was not served from.
pub fn both_url(host: &str, own_port: u16, sib_port: u16, linked: &str) -> String {
    format!("http://{host}:{own_port}/both?t={}&sib={sib_port}", linked.replace(' ', ""))
}

/// What the tablet shows. One control, drawn as the devices themselves: three words would read
/// like three settings, and the window already had three cards to make that mistake.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Panel {
    #[default]
    Jam,
    Mk3,
    Both,
}

impl Panel {
    /// The three choices, in the order the window draws them.
    pub const ALL: [Panel; 3] = [Panel::Jam, Panel::Mk3, Panel::Both];

    /// The setting's spelling.
    pub fn key(self) -> &'static str {
        match self {
            Panel::Jam => "jam",
            Panel::Mk3 => "mk3",
            Panel::Both => "both",
        }
    }

    /// The setting read back; an unknown word is no choice at all.
    pub fn from_key(value: &str) -> Option<Panel> {
        Panel::ALL.into_iter().find(|panel| panel.key() == value)
    }

    /// What the status line calls it.
    pub fn label(self) -> &'static str {
        match self {
            Panel::Jam => "Jam",
            Panel::Mk3 => "MK3",
            Panel::Both => "Both",
        }
    }
}

/// A QR texture, loaded once per address: the grid changes only when the address does, and a
/// stopped view has no address to draw.
fn qr_texture(ctx: &egui::Context, key: &str, url: &str) -> Option<egui::TextureHandle> {
    // Keyed by panel, not by address: every start mints a new token, so an address key would
    // strand one texture per session for the life of the app.
    let id = egui::Id::new(("tablet-qr", key));
    if let Some((cached, handle)) = ctx.data_mut(|data| data.get_temp::<(String, egui::TextureHandle)>(id)) {
        if cached == url {
            return Some(handle);
        }
    }
    let image = qr_image(url)?;
    let handle = ctx.load_texture(format!("tablet-qr-{key}"), image, egui::TextureOptions::LINEAR);
    ctx.data_mut(|data| data.insert_temp(id, (url.to_string(), handle.clone())));
    Some(handle)
}

/// One device, drawn small: the Jam is pads and a strip, the MK3 pads, screens and the wheel.
/// A picture says "this is the thing that appears on the tablet" faster than any label.
fn panel_glyph(ui: &mut egui::Ui, panel: Panel, selected: bool, enabled: bool) -> egui::Response {
    let size = egui::vec2(64.0, 44.0);
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        let edge = if selected { egui::Color32::from_gray(190) } else { egui::Color32::from_gray(60) };
        let housing = if selected { egui::Color32::from_gray(46) } else { egui::Color32::from_gray(28) };
        let ink = if selected { egui::Color32::from_gray(205) } else { egui::Color32::from_gray(120) };
        let painter = ui.painter();
        painter.rect_filled(rect, 6.0, edge);
        painter.rect_filled(rect.shrink(1.0), 5.0, housing);
        draw_panel_parts(painter, rect.shrink(7.0), panel, ink);
    }
    response
}

/// One glyph's controls: pads, then whatever makes that panel itself.
fn draw_panel_parts(painter: &egui::Painter, rect: egui::Rect, panel: Panel, ink: egui::Color32) {
    match panel {
        Panel::Both => {
            let half = rect.width() / 2.0 - 2.0;
            let left = egui::Rect::from_min_size(rect.min, egui::vec2(half, rect.height()));
            let right = egui::Rect::from_min_size(egui::pos2(left.right() + 4.0, rect.top()), left.size());
            draw_panel_parts(painter, left, Panel::Jam, ink);
            draw_panel_parts(painter, right, Panel::Mk3, ink);
        }
        Panel::Jam => {
            let pads = egui::Rect::from_min_max(rect.min, egui::pos2(rect.left() + rect.width() * 0.62, rect.bottom()));
            pads_of(painter, pads, ink);
            let strip = egui::Rect::from_min_max(egui::pos2(rect.left() + rect.width() * 0.72, rect.top()), rect.max);
            painter.rect_filled(strip, 1.0, ink);
        }
        Panel::Mk3 => {
            let pads = egui::Rect::from_min_max(rect.min, egui::pos2(rect.left() + rect.width() * 0.54, rect.bottom()));
            pads_of(painter, pads, ink);
            let screens = egui::Rect::from_min_max(
                egui::pos2(rect.left() + rect.width() * 0.62, rect.top()),
                egui::pos2(rect.right(), rect.top() + rect.height() * 0.30),
            );
            painter.rect_filled(screens, 1.5, ink);
            let wheel = egui::pos2(rect.left() + rect.width() * 0.76, rect.top() + rect.height() * 0.70);
            painter.circle_filled(wheel, rect.height() * 0.16, ink);
        }
    }
}

/// Six pads in two rows: enough to read as a pad grid at 64 px, and no more.
fn pads_of(painter: &egui::Painter, area: egui::Rect, ink: egui::Color32) {
    let (cols, rows) = (3.0, 2.0);
    let cell = egui::vec2(area.width() / cols, area.height() / rows);
    for row in 0..2 {
        for col in 0..3 {
            let min = area.min + egui::vec2(col as f32 * cell.x, row as f32 * cell.y);
            let pad = egui::Rect::from_min_size(min, cell).shrink2(cell * 0.14);
            painter.rect_filled(pad, 1.0, ink);
        }
    }
}

/// Start what the choice asks for: the Jam's server, the MK3's, or both.
fn start_for(panel: Panel, jam: &mut View<crate::jam_server::Server>, mk3: &mut View<crate::mk3_server::Server>, base: u16) {
    let (jam_port, mk3_port) = tablet_ports(base);
    // A failed start already carries its reason: the window shows it as the error line.
    let _ = match panel {
        Panel::Jam => jam.start_at(jam_port).map(|_| ()),
        Panel::Mk3 => mk3.start_at(mk3_port).map(|_| ()),
        Panel::Both => match jam.start_at(jam_port) {
            Ok(_) => match mk3.start_at(mk3_port) {
                Ok(_) => Ok(()),
                Err(e) => {
                    jam.stop();
                    Err(e)
                }
            },
            Err(e) => Err(e),
        },
    };
}

/// The address and code a tablet joins with, for the choice on screen.
fn pairing_for(
    panel: Panel,
    link: &mut Link,
    jam: &mut View<crate::jam_server::Server>,
    mk3: &mut View<crate::mk3_server::Server>,
) -> (Option<String>, Option<String>) {
    match panel {
        Panel::Jam => (jam.url(), jam.code()),
        Panel::Mk3 => (mk3.url(), mk3.code()),
        Panel::Both => {
            let linked = link.ensure(jam, mk3);
            let url = linked.as_ref().and_then(|code| {
                let host = jam.advertised_host()?;
                Some(both_url(&host, jam.port()?, mk3.port()?, code))
            });
            (url, linked)
        }
    }
}

/// The two panels' ports from the one setting: the Jam on `base`, the MK3 on the one above it.
/// Zero asks the system for free ports, and a base with no room above it leaves the MK3 free too.
pub fn tablet_ports(base: u16) -> (Option<u16>, Option<u16>) {
    if base == 0 {
        return (None, None);
    }
    (Some(base), base.checked_add(1))
}

/// The Tablet View window: what the tablet shows, one start/stop, one pairing block, and the
/// plumbing behind a disclosure. Mirrors `midi_monitor::window`'s shape: the flag owns the chrome,
/// the views own their sessions.
pub fn window(
    ctx: &egui::Context,
    open: &mut bool,
    link: &mut Link,
    jam: &mut View<crate::jam_server::Server>,
    mk3: &mut View<crate::mk3_server::Server>,
    port: &mut u16,
    panel: &mut Panel,
) -> bool {
    let mut changed = false;
    egui::Window::new("Tablet View").open(open).resizable(true).collapsible(false).default_width(430.0).show(ctx, |ui| {
        crate::layout::dialog_style(ui);
        let live = jam.is_live() || mk3.is_live();
        let connected = jam.connected_count() + mk3.connected_count();
        let pair_more_id = egui::Id::new("tablet-pair-more");
        let pair_more = live && ctx.data_mut(|data| data.get_temp::<bool>(pair_more_id).unwrap_or(false));

        ui.label(egui::RichText::new("Use your tablet as a second screen").strong());
        ui.label(egui::RichText::new("The same panel, live, over your Wi-Fi.").weak());
        ui.add_space(10.0);

        // One choice, drawn as the devices, and the one button that acts on it.
        ui.horizontal(|ui| {
            for choice in Panel::ALL {
                ui.vertical(|ui| {
                    let glyph = panel_glyph(ui, choice, *panel == choice, !live);
                    if glyph.clicked() && !live {
                        *panel = choice;
                    }
                    if live {
                        glyph.on_hover_text("Stop to change what the tablet shows");
                    }
                    let text = egui::RichText::new(choice.label());
                    ui.label(if *panel == choice { text.strong() } else { text.weak() });
                });
            }
            ui.add_space(6.0);
            ui.separator();
            ui.vertical(|ui| {
                ui.add_space(8.0);
                let label = if live { "Stop" } else { "Start" };
                let button = egui::Button::new(egui::RichText::new(label).size(15.0)).min_size(egui::vec2(92.0, 34.0));
                if ui.add(button).clicked() {
                    if live {
                        jam.stop();
                        mk3.stop();
                    } else {
                        start_for(*panel, jam, mk3, *port);
                    }
                }
                let status = if !live {
                    "Not sharing".to_owned()
                } else if connected == 0 {
                    "Waiting for a tablet…".to_owned()
                } else {
                    format!("{connected} tablet{} connected", if connected == 1 { "" } else { "s" })
                };
                ui.label(egui::RichText::new(status).weak());
            });
        });

        if live && (connected == 0 || pair_more) {
            ui.add_space(6.0);
            ui.separator();
            pairing_block(ctx, ui, *panel, link, jam, mk3);
        }
        if live && connected > 0 {
            if ui.link(if pair_more { "Hide the code" } else { "Pair another tablet" }).clicked() {
                ctx.data_mut(|data| data.insert_temp(pair_more_id, !pair_more));
            }
        }

        for line in [jam.error(), mk3.error()].into_iter().flatten() {
            ui.colored_label(egui::Color32::from_rgb(226, 122, 110), line);
        }
        for line in [jam.notice(), mk3.notice()].into_iter().flatten() {
            ui.label(egui::RichText::new(line).small().weak());
        }

        ui.add_space(6.0);
        ui.separator();
        egui::CollapsingHeader::new("Advanced").default_open(false).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label("Network port");
                ui.add(egui::DragValue::new(port).range(0..=65_533).speed(1.0));
            });
            ui.label(
                egui::RichText::new(
                    "The Jam takes this port and the MK3 the one above. It stays the same between runs, \
                         so a tablet's Home Screen icon keeps working. Zero lets the system choose, and no \
                         saved icon survives that.",
                )
                .small()
                .weak(),
            );
            if let Some(address) = jam.url().or_else(|| mk3.url()) {
                ui.label(egui::RichText::new(&address).small().monospace().weak());
                if ui.button("Copy address").clicked() {
                    ui.output_mut(|out| out.commands.push(egui::OutputCommand::CopyText(address)));
                }
            }
        });
        ui.add_space(4.0);
        ui.label(egui::RichText::new(format!("build {}", env!("DECKARD_GIT_HASH"))).small().weak());
    });
    changed
}

/// The pairing block: one grid and one code for whichever panel is chosen.
fn pairing_block(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    panel: Panel,
    link: &mut Link,
    jam: &mut View<crate::jam_server::Server>,
    mk3: &mut View<crate::mk3_server::Server>,
) {
    let (url, code) = pairing_for(panel, link, jam, mk3);
    ui.horizontal_top(|ui| {
        match url.as_deref().and_then(|address| qr_texture(ctx, panel.key(), address)) {
            Some(qr) => {
                ui.image((qr.id(), egui::Vec2::splat(148.0)));
            }
            None => {
                ui.label(egui::RichText::new("no address yet").weak());
            }
        }
        ui.vertical(|ui| {
            ui.label("Point your tablet's camera at this");
            ui.label(egui::RichText::new("or, without a camera, type this code on the tablet").small().weak());
            match &code {
                Some(code) => {
                    ui.label(egui::RichText::new(code).size(26.0).monospace().strong());
                    if ui.button("Copy code").clicked() {
                        ui.output_mut(|out| out.commands.push(egui::OutputCommand::CopyText(code.clone())));
                    }
                }
                None => {
                    ui.label(egui::RichText::new("pairing is starting…").weak());
                }
            }
        });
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
