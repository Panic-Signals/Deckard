//! SETTINGS ▸ VIRTUAL JAM on the controller: the Tablet View's Jam page (src/tablet_view.rs)
//! started and stopped without a window, and joined with the QR code on the display.

use std::sync::Arc;

use deckard_surface::JamShareView;

use crate::tablet_view::{fixed_port, lan_ip};

impl crate::App {
    /// Share the Jam's page, or stop.
    pub(crate) fn jam_share_set(&mut self, on: bool) {
        if !on {
            self.tablet_jam.stop();
            return;
        }
        if self.tablet_jam.is_live() {
            return;
        }
        // (Its switch in Preferences off, the page would stay dark.)
        if !self.settings.jam_enabled {
            self.settings.jam_enabled = true;
            self.settings.save();
        }
        let port = fixed_port(self.settings.tablet_port);
        // (What went wrong, the view keeps: it's shown.)
        let _ = if self.wifi.available() { self.tablet_jam.start_unnamed(port) } else { self.tablet_jam.start_at(port) };
    }

    /// Where a tablet finds it. The Maschine+ goes by its address: a computer on the same
    /// network may already be `deckard.local`.
    fn jam_share_host(&self) -> Option<String> {
        if !self.wifi.available() {
            return self.tablet_jam.advertised_host(self.settings.tablet_by_ip);
        }
        // (With no Wi-Fi address, an Ethernet adapter's.)
        Some(self.wifi.address().to_string()).filter(|a| !a.is_empty()).or_else(lan_ip)
    }

    /// The tab, as the controller shows it.
    pub(crate) fn jam_share_view(&self) -> JamShareView {
        let t = &self.tablet_jam;
        let Some(port) = t.port() else {
            return JamShareView { note: t.error().unwrap_or_default().into(), ..Default::default() };
        };
        let on = JamShareView { on: true, code: t.code().unwrap_or_default(), connected: t.connected_count(), ..Default::default() };
        let Some(host) = self.jam_share_host() else {
            return JamShareView { note: "No network: join one, or make one, on the WI-FI tab".into(), ..on };
        };
        let qr = t.url_at(&host).map(|url| t.qr(&url)).unwrap_or_else(|| Arc::new(Vec::new()));
        JamShareView { address: format!("{host}:{port}"), qr, ..on }
    }
}
