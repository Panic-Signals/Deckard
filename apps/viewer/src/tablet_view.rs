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
    /// The QR code made last, as rows, and the address it's for.
    qr: std::cell::RefCell<(String, std::sync::Arc<Vec<String>>)>,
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
        View { server: None, error: None, mdns: None, degraded_ip: None, notice: None, qr: Default::default() }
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
    /// the LAN IP when the name was refused, or chosen (`by_ip`: the name doesn't open on
    /// every network). `None` only when neither exists.
    pub(crate) fn advertised_host(&self, by_ip: bool) -> Option<String> {
        if by_ip && let Some(ip) = lan_ip() {
            return Some(ip);
        }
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
        let bound = self.start_unnamed(port)?;
        // Both notices matter and the port one is the worse news: it outranks an mDNS degradation.
        let fell_back = self.notice.take();
        self.advertise(bound);
        if fell_back.is_some() {
            self.notice = fell_back;
        }
        Ok(bound)
    }

    /// [`Self::start_at`] without announcing it as `deckard.local`.
    pub fn start_unnamed(&mut self, port: Option<u16>) -> io::Result<u16> {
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
                            "{wanted} is in use by another app, so this session is on {}. Close the other \
                             app and press Start again to go back to {wanted}.",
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
        self.notice = fell_back;
        Ok(bound)
    }

    /// The URL the tablet opens: the mDNS name (or the LAN IP, `by_ip`), the bound port, the
    /// session token.
    pub fn url(&self, by_ip: bool) -> Option<String> {
        self.url_at(&self.advertised_host(by_ip)?)
    }

    /// The same, at `host`.
    pub(crate) fn url_at(&self, host: &str) -> Option<String> {
        let (server, port) = self.server.as_ref()?;
        Some(format!("http://{host}:{port}/?t={}", server.token()?))
    }

    /// [`qr_rows`] for `url`, made once per address.
    pub(crate) fn qr(&self, url: &str) -> std::sync::Arc<Vec<String>> {
        let mut made = self.qr.borrow_mut();
        if made.0 != url {
            *made = (url.to_string(), std::sync::Arc::new(qr_rows(url).unwrap_or_default()));
        }
        made.1.clone()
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

/// One device, drawn small. The shapes are the hardware's, not a generic pad grid: the Jam is an
/// 8×8 pad field with its eight touch strips beneath, a jog at the right and the d-pad at the left;
/// the MK3 is two screens on top, a row of eight knobs, a 4×4 pad field at the right and the jog at
/// the left. The pads keep their real row tints — that colour run is what says "Jam" or "MK3"
/// faster than any label.
fn panel_glyph(ui: &mut egui::Ui, panel: Panel, selected: bool, enabled: bool) -> egui::Response {
    let size = egui::vec2(84.0, 52.0);
    let sense = if enabled { egui::Sense::click() } else { egui::Sense::hover() };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    if ui.is_rect_visible(rect) {
        let edge = if selected { egui::Color32::from_gray(190) } else { egui::Color32::from_gray(58) };
        let housing = if selected { egui::Color32::from_gray(44) } else { egui::Color32::from_gray(26) };
        let painter = ui.painter();
        painter.rect_filled(rect, 6.0, edge);
        painter.rect_filled(rect.shrink(1.0), 5.0, housing);
        let dim = if selected { 1.0 } else { 0.5 };
        draw_panel_parts(painter, rect.shrink(6.0), panel, dim);
    }
    response
}

/// One glyph's hardware: `dim` fades the satin parts when the glyph is not the chosen one, while
/// the pads keep enough colour to stay identifiable.
fn draw_panel_parts(painter: &egui::Painter, rect: egui::Rect, panel: Panel, dim: f32) {
    let satin = egui::Color32::from_gray(150).gamma_multiply(dim);
    match panel {
        Panel::Both => {
            // One tablet showing both panels, not two devices squeezed side by side: a single screen
            // split down the middle, each half drawn reduced so it still reads at this width.
            let mid = rect.center().x;
            let left = egui::Rect::from_min_max(rect.min, egui::pos2(mid - 2.0, rect.bottom()));
            let right = egui::Rect::from_min_max(egui::pos2(mid + 2.0, rect.top()), rect.max);
            // The Jam's half: a 4×4 field and three strips beneath it.
            let field = egui::Rect::from_min_max(
                egui::pos2(left.left(), left.top() + left.height() * 0.06),
                egui::pos2(left.right() - left.width() * 0.04, left.top() + left.height() * 0.62),
            );
            pad_field(painter, field, 4, 4, jam_tints(), dim);
            let strips = egui::Rect::from_min_max(
                egui::pos2(field.left(), left.top() + left.height() * 0.72),
                egui::pos2(field.right(), left.bottom()),
            );
            let slot = strips.width() / 3.0;
            for i in 0..3 {
                let min = egui::pos2(strips.left() + i as f32 * slot, strips.top());
                let bar = egui::Rect::from_min_size(min, egui::vec2(slot * 0.60, strips.height()));
                painter.rect_filled(bar, 1.0, egui::Color32::from_gray(90).gamma_multiply(dim));
            }
            // The MK3's half: one screen bar, a 2×2 field, the jog.
            let screen = egui::Rect::from_min_max(
                egui::pos2(right.left() + right.width() * 0.04, right.top() + right.height() * 0.04),
                egui::pos2(right.right(), right.top() + right.height() * 0.24),
            );
            painter.rect_filled(screen, 1.5, egui::Color32::from_rgb(70, 92, 104).gamma_multiply(dim));
            let pads =
                egui::Rect::from_min_max(egui::pos2(right.left() + right.width() * 0.30, right.top() + right.height() * 0.34), right.max);
            pad_field(painter, pads, 2, 2, mk3_tints(), dim);
            let jog = egui::pos2(right.left() + right.width() * 0.13, right.top() + right.height() * 0.62);
            painter.circle_filled(jog, right.height() * 0.15, egui::Color32::from_gray(70).gamma_multiply(dim));
            painter.circle_stroke(jog, right.height() * 0.15, egui::Stroke::new(1.0, satin));
            // The split itself: one tablet, two halves.
            let seam = egui::Rect::from_center_size(egui::pos2(mid, rect.center().y), egui::vec2(1.5, rect.height() * 0.84));
            painter.rect_filled(seam, 0.0, egui::Color32::from_gray(80).gamma_multiply(dim));
        }
        Panel::Jam => {
            // The d-pad, then the 8×8 field with its strips beneath, then the jog.
            let pad_centre = egui::pos2(rect.left() + rect.width() * 0.055, rect.top() + rect.height() * 0.42);
            cross(painter, pad_centre, rect.height() * 0.16, satin);
            let field = egui::Rect::from_min_max(
                egui::pos2(rect.left() + rect.width() * 0.14, rect.top() + rect.height() * 0.04),
                egui::pos2(rect.left() + rect.width() * 0.72, rect.top() + rect.height() * 0.62),
            );
            pad_field(painter, field, 8, 8, jam_tints(), dim);
            // Eight touch strips under the field.
            let strips = egui::Rect::from_min_max(
                egui::pos2(field.left(), rect.top() + rect.height() * 0.70),
                egui::pos2(field.right(), rect.bottom()),
            );
            let slot = strips.width() / 8.0;
            for i in 0..8 {
                let min = egui::pos2(strips.left() + i as f32 * slot, strips.top());
                let bar = egui::Rect::from_min_size(min, egui::vec2(slot * 0.62, strips.height()));
                painter.rect_filled(bar, 1.0, egui::Color32::from_gray(90).gamma_multiply(dim));
            }
            // The jog, and the button column beside it.
            let jog = egui::pos2(rect.right() - rect.width() * 0.10, rect.top() + rect.height() * 0.30);
            painter.circle_filled(jog, rect.height() * 0.17, egui::Color32::from_gray(70).gamma_multiply(dim));
            painter.circle_stroke(jog, rect.height() * 0.17, egui::Stroke::new(1.0, satin));
            for i in 0..3 {
                let y = rect.top() + rect.height() * (0.58 + i as f32 * 0.12);
                let btn = egui::Rect::from_min_size(
                    egui::pos2(jog.x - rect.width() * 0.055, y),
                    egui::vec2(rect.width() * 0.11, rect.height() * 0.07),
                );
                painter.rect_filled(btn, 1.0, satin);
            }
        }
        Panel::Mk3 => {
            // Two screens along the top, eight knobs beneath them.
            let screens = egui::Rect::from_min_max(
                egui::pos2(rect.left() + rect.width() * 0.20, rect.top()),
                egui::pos2(rect.right(), rect.top() + rect.height() * 0.24),
            );
            let half = screens.width() / 2.0 - screens.height() * 0.18;
            let left_screen = egui::Rect::from_min_size(screens.min, egui::vec2(half, screens.height()));
            let right_screen =
                egui::Rect::from_min_size(egui::pos2(left_screen.right() + screens.height() * 0.36, screens.top()), left_screen.size());
            for screen in [left_screen, right_screen] {
                painter.rect_filled(screen, 1.5, egui::Color32::from_rgb(70, 92, 104).gamma_multiply(dim));
            }
            let knobs = egui::Rect::from_min_max(
                egui::pos2(screens.left(), screens.bottom() + rect.height() * 0.03),
                egui::pos2(screens.right(), screens.bottom() + rect.height() * 0.15),
            );
            let pitch = knobs.width() / 8.0;
            for i in 0..8 {
                let centre = egui::pos2(knobs.left() + pitch * (i as f32 + 0.5), knobs.center().y);
                painter.circle_filled(centre, knobs.height() * 0.42, satin);
            }
            // The 4×4 field at the right, the jog at the left, transport under it.
            let field = egui::Rect::from_min_max(
                egui::pos2(rect.left() + rect.width() * 0.52, rect.top() + rect.height() * 0.42),
                egui::pos2(rect.right(), rect.bottom()),
            );
            pad_field(painter, field, 4, 4, mk3_tints(), dim);
            let jog = egui::pos2(rect.left() + rect.width() * 0.14, rect.top() + rect.height() * 0.66);
            painter.circle_filled(jog, rect.height() * 0.16, egui::Color32::from_gray(70).gamma_multiply(dim));
            painter.circle_stroke(jog, rect.height() * 0.16, egui::Stroke::new(1.0, satin));
            for i in 0..2 {
                let x = rect.left() + rect.width() * (0.28 + i as f32 * 0.12);
                let btn = egui::Rect::from_min_size(
                    egui::pos2(x, rect.top() + rect.height() * 0.86),
                    egui::vec2(rect.width() * 0.08, rect.height() * 0.08),
                );
                painter.rect_filled(btn, 1.0, satin);
            }
        }
    }
}

/// A pad field: `cols` × `rows`, each row taking its own tint from `rows` (the last tint repeats if
/// there are more rows than tints).
fn pad_field(painter: &egui::Painter, area: egui::Rect, cols: usize, rows: usize, tints: Vec<egui::Color32>, dim: f32) {
    let cell = egui::vec2(area.width() / cols as f32, area.height() / rows as f32);
    let gap = (cell.x.min(cell.y) * 0.14).max(0.3);
    for row in 0..rows {
        let tint = tints[row.min(tints.len() - 1)].gamma_multiply(dim);
        for col in 0..cols {
            let min = area.min + egui::vec2(col as f32 * cell.x, row as f32 * cell.y);
            let pad = egui::Rect::from_min_size(min, cell).shrink(gap);
            painter.rect_filled(pad, 1.0, tint);
        }
    }
}

/// The Jam's pads, row by row: two creams, two greens, two cyans, a violet, a pink.
fn jam_tints() -> Vec<egui::Color32> {
    use egui::Color32;
    vec![
        Color32::from_rgb(236, 232, 214),
        Color32::from_rgb(226, 220, 198),
        Color32::from_rgb(132, 196, 128),
        Color32::from_rgb(116, 186, 126),
        Color32::from_rgb(104, 190, 196),
        Color32::from_rgb(96, 176, 200),
        Color32::from_rgb(150, 132, 200),
        Color32::from_rgb(206, 128, 196),
    ]
}

/// The MK3's pads run a diagonal wash: pinks and creams at the top left, greens and cyans through
/// the middle, violets at the bottom right.
fn mk3_tints() -> Vec<egui::Color32> {
    use egui::Color32;
    vec![
        Color32::from_rgb(228, 140, 168),
        Color32::from_rgb(226, 208, 132),
        Color32::from_rgb(126, 196, 132),
        Color32::from_rgb(120, 146, 214),
    ]
}

/// The Jam's d-pad: a small cross, the same shape the panel paints.
fn cross(painter: &egui::Painter, centre: egui::Pos2, arm: f32, ink: egui::Color32) {
    let thin = arm * 0.38;
    painter.rect_filled(egui::Rect::from_center_size(centre, egui::vec2(arm * 2.0, thin)), 1.0, ink);
    painter.rect_filled(egui::Rect::from_center_size(centre, egui::vec2(thin, arm * 2.0)), 1.0, ink);
}

/// Start what the choice asks for: the Jam's server, the MK3's, or both.
fn start_for(
    panel: Panel,
    jam: &mut View<crate::jam_server::Server>,
    mk3: &mut View<crate::mk3_server::Server>,
    jam_port: u16,
    mk3_port: u16,
) {
    // A failed start already carries its reason: the window shows it as the error line.
    let _ = match panel {
        Panel::Jam => jam.start_at(fixed_port(jam_port)).map(|_| ()),
        Panel::Mk3 => mk3.start_at(fixed_port(mk3_port)).map(|_| ()),
        Panel::Both => match jam.start_at(fixed_port(jam_port)) {
            Ok(_) => match mk3.start_at(fixed_port(mk3_port)) {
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

/// Take a click on a panel glyph. Returns whether the settings changed, so the window can save
/// them: a choice that is not marked dirty dies with the app, which happened once because the
/// assignment and the flag were separate statements.
pub fn panel_chosen(panel: &mut Panel, choice: Panel, live: bool) -> bool {
    if live || *panel == choice {
        return false;
    }
    *panel = choice;
    true
}

/// A panel's own number as the binder wants it: zero asks the system to choose.
pub fn fixed_port(port: u16) -> Option<u16> {
    (port != 0).then_some(port)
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
    jam_port: &mut u16,
    mk3_port: &mut u16,
    panel: &mut Panel,
    by_ip: &mut bool,
) -> bool {
    let mut changed = false;
    egui::Window::new("Tablet View").open(open).resizable(true).collapsible(false).default_width(430.0).show(ctx, |ui| {
        crate::layout::dialog_style(ui);
        let live = jam.is_live() || mk3.is_live();
        let connected = jam.connected_count() + mk3.connected_count();
        let pair_more_id = egui::Id::new("tablet-pair-more");
        let pair_more = live && ctx.data_mut(|data| data.get_temp::<bool>(pair_more_id).unwrap_or(false));

        ui.label(egui::RichText::new("Play on your tablet").strong());
        ui.label(egui::RichText::new("The same pads, knobs and screens, live over Wi-Fi.").weak());
        ui.add_space(10.0);
        // One number per panel: the same number twice cannot serve both.
        let clash = ports_clash(*jam_port, *mk3_port);

        // One choice, drawn as the devices, and the one button that acts on it.
        ui.horizontal(|ui| {
            for choice in Panel::ALL {
                ui.vertical(|ui| {
                    let glyph = panel_glyph(ui, choice, *panel == choice, !live);
                    if glyph.clicked() {
                        changed |= panel_chosen(panel, choice, live);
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
                let blocked = !live && clash && matches!(*panel, Panel::Both);
                if ui.add_enabled(!blocked, button).clicked() {
                    if live {
                        jam.stop();
                        mk3.stop();
                    } else {
                        start_for(*panel, jam, mk3, *jam_port, *mk3_port);
                    }
                }
                // Two panels can carry two tablets: say which is where, not just a total.
                let (jam_on, mk3_on) = (jam.connected_count(), mk3.connected_count());
                let status = if !live {
                    "Not sharing".to_owned()
                } else if connected == 0 {
                    "Waiting for a tablet…".to_owned()
                } else if jam.is_live() && mk3.is_live() {
                    format!("{jam_on} on Jam · {mk3_on} on MK3")
                } else {
                    format!("{connected} tablet{} connected", if connected == 1 { "" } else { "s" })
                };
                ui.label(egui::RichText::new(status).weak());
            });
        });

        if live && (connected == 0 || pair_more) {
            ui.add_space(6.0);
            ui.separator();
            changed |= address_choice(ui, by_ip);
            pairing_block(ctx, ui, link, jam, mk3, *by_ip);
        }
        if live && connected > 0 {
            if ui.link(if pair_more { "Hide the codes" } else { "Show the codes again" }).clicked() {
                ctx.data_mut(|data| data.insert_temp(pair_more_id, !pair_more));
            }
        }
        // The other panel is one press away. Pairing a second tablet for the other controller must
        // not mean stopping the first one — that would drop the tablet already on it.
        // Said once, wherever it applies: a disabled Start and a greyed "Also serve" otherwise look
        // like a bug rather than a number that needs changing.
        if clash {
            ui.colored_label(egui::Color32::from_rgb(226, 122, 110), "Both panels can't use the same number — change one under Advanced.");
        }
        if jam.is_live() && !mk3.is_live() {
            if ui.add_enabled(!clash, egui::Button::new("Also serve the MK3")).clicked() && mk3.start_at(fixed_port(*mk3_port)).is_ok() {
                // Both now serve, so the choice says so: otherwise Stop and Start would drop the
                // panel just added.
                *panel = Panel::Both;
                changed = true;
            }
        }
        if mk3.is_live() && !jam.is_live() {
            if ui.add_enabled(!clash, egui::Button::new("Also serve the Jam")).clicked() && jam.start_at(fixed_port(*jam_port)).is_ok() {
                *panel = Panel::Both;
                changed = true;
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
            ui.label(egui::RichText::new("Each panel is its own little server, so each has its own number.").small().weak());
            for (label, number, default, url) in [
                ("Jam", jam_port, crate::settings::DEFAULT_TABLET_PORT, jam.url(*by_ip)),
                ("MK3", mk3_port, crate::settings::DEFAULT_TABLET_MK3_PORT, mk3.url(*by_ip)),
            ] {
                ui.horizontal(|ui| {
                    ui.label(label);
                    // Dirty on a typed edit or at the end of a drag, never on every frame of one:
                    // otherwise the settings file is rewritten at frame rate while a number is dragged.
                    let edited = ui.add(egui::DragValue::new(number).range(0..=65_533).speed(1.0));
                    if edited.drag_stopped() || (edited.changed() && !edited.dragged()) {
                        changed = true;
                    }
                    if *number != default && ui.button("Reset").clicked() {
                        *number = default;
                        changed = true;
                    }
                    if let Some(url) = url {
                        ui.label(egui::RichText::new(&url).small().monospace().weak());
                        if ui.button("Copy").clicked() {
                            ui.output_mut(|out| out.commands.push(egui::OutputCommand::CopyText(url)));
                        }
                    }
                });
            }
            ui.label(
                egui::RichText::new(
                    "Each panel keeps its own number, and they have to differ — that is the only reason to \
                     change one, unless another app on this computer has taken it. A tablet finds Deckard \
                     at whichever number its panel uses. They stay the same between runs, so if you ever \
                     added Deckard to your tablet's Home Screen, that shortcut depends on them: change a \
                     number and the shortcut will need adding again.",
                )
                .small()
                .weak(),
            );
        });
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(build_stamp(env!("DECKARD_GIT_HASH"), env!("DECKARD_BUILD_MARK"), env!("DECKARD_BUILD_TIME")))
                .small()
                .weak(),
        );
    });
    changed
}

/// The window's footer: the commit, and only what the commit cannot say.
///
/// A clean tree prints the hash alone, so a released binary's footer stays quiet. The `+` and the
/// clock exist to tell apart builds a hash cannot — one tree rebuilt many times between commits —
/// and appear only for a dirty one. "?" is git having failed to answer, which must never read as
/// clean. What this knowingly gives up: two clean builds of the same commit with different
/// features, targets or toolchains are again indistinguishable. The mark answers "is this the
/// commit?", not "which binary is this?".
pub fn build_stamp(hash: &str, mark: &str, time: &str) -> String {
    match (mark, time) {
        ("", _) => format!("build {hash}"),
        // A dirty build with no clock (no `date` on this machine) still names itself.
        (mark, "") => format!("build {hash}{mark}"),
        (mark, time) => format!("build {hash}{mark} · {time}"),
    }
}

/// Whether both panels have been given the same number. Serving both then cannot honour both —
/// Start refuses rather than quietly letting one fall back to a system-chosen port, which would
/// break a saved tablet icon with only a passing notice as explanation. Zero means "let the system
/// choose" and never collides.
pub fn ports_clash(jam_port: u16, mk3_port: u16) -> bool {
    jam_port != 0 && jam_port == mk3_port
}

/// The pairing block: a door per panel that is actually serving, so adding a tablet follows what
/// is live rather than the mode chosen before the first one joined.
fn pairing_block(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    link: &mut Link,
    jam: &mut View<crate::jam_server::Server>,
    mk3: &mut View<crate::mk3_server::Server>,
    by_ip: bool,
) {
    match (jam.is_live(), mk3.is_live()) {
        (true, true) => {
            ui.label(egui::RichText::new("Add each tablet to the panel it should show").small().weak());
            ui.columns(2, |columns| {
                one_door(ctx, &mut columns[0], "Jam", jam.url(by_ip), jam.code());
                one_door(ctx, &mut columns[1], "MK3", mk3.url(by_ip), mk3.code());
            });
            // And the one-tablet-two-panels page, for whoever would rather have both on one screen.
            if let Some(linked) = link.ensure(jam, mk3) {
                if let Some(host) = jam.advertised_host(by_ip) {
                    if let (Some(own), Some(sib)) = (jam.port(), mk3.port()) {
                        let url = both_url(&host, own, sib, &linked);
                        ui.separator();
                        ui.label(egui::RichText::new("Or one tablet showing both").small().weak());
                        if ui.button("Copy that link").clicked() {
                            ui.output_mut(|out| out.commands.push(egui::OutputCommand::CopyText(url)));
                        }
                    }
                }
            }
        }
        (true, false) => one_door(ctx, ui, "Jam", jam.url(by_ip), jam.code()),
        (false, true) => one_door(ctx, ui, "MK3", mk3.url(by_ip), mk3.code()),
        (false, false) => {}
    }
}

/// How the address is given: this computer's name on the network or its number. Whether it
/// changed.
fn address_choice(ui: &mut egui::Ui, by_ip: &mut bool) -> bool {
    let Some(ip) = lan_ip() else { return false };
    let before = *by_ip;
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("Address").small().weak());
        ui.radio_value(by_ip, false, "Name (deckard.local)");
        ui.radio_value(by_ip, true, format!("IP address ({ip})"));
    });
    ui.label(egui::RichText::new("If the page doesn't open by name, use the IP address.").small().weak());
    *by_ip != before
}

/// One panel's door: the grid for a camera, the address for a tablet without one, and the code
/// either way. The address is shown, not hidden: without a camera it is the only way in.
fn one_door(ctx: &egui::Context, ui: &mut egui::Ui, label: &str, url: Option<String>, code: Option<String>) {
    ui.label(egui::RichText::new(label).strong());
    match url.as_deref().and_then(|address| qr_texture(ctx, label, address)) {
        Some(qr) => {
            ui.image((qr.id(), egui::Vec2::splat(120.0)));
        }
        None => {
            ui.label(egui::RichText::new("no address yet").weak());
        }
    }
    if let Some(url) = url {
        ui.label(egui::RichText::new("Camera: point it at the code.").small().weak());
        ui.label(egui::RichText::new("No camera: open this in the tablet's browser").small().weak());
        ui.label(egui::RichText::new(&url).small().monospace().strong());
        if ui.button("Copy address").clicked() {
            ui.output_mut(|out| out.commands.push(egui::OutputCommand::CopyText(url)));
        }
    }
    match code {
        Some(code) => {
            ui.label(egui::RichText::new("then type this code").small().weak());
            ui.label(egui::RichText::new(&code).size(21.0).monospace().strong());
            if ui.button("Copy code").clicked() {
                ui.output_mut(|out| out.commands.push(egui::OutputCommand::CopyText(code)));
            }
        }
        None => {
            ui.label(egui::RichText::new("pairing is starting…").weak());
        }
    }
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

/// [`qr_image`] as rows of '1' (black) and '0', for the controller's display.
pub(crate) fn qr_rows(url: &str) -> Option<Vec<String>> {
    let image = qr_image(url)?;
    let row = |r: &[egui::Color32]| r.iter().map(|p| if *p == egui::Color32::BLACK { '1' } else { '0' }).collect();
    Some(image.pixels.chunks(image.size[0]).map(row).collect())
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
pub(crate) fn lan_ip() -> Option<String> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    socket.local_addr().ok().map(|a| a.ip().to_string()).filter(|ip| !ip.starts_with("127."))
}
