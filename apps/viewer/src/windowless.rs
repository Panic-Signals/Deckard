//! The Maschine+ has no window: what a dialog would ask on the desktop is done with what's
//! sensible, and what a dialog or the status line would say shows on the controller.

use crate::App;
use deckard_doc::FileItem;
use std::path::Path;
use std::time::Instant;

impl App {
    /// Whether DECKARD runs with no window (on the Maschine+, the only one with Wi-Fi to set).
    pub(crate) fn windowless(&self) -> bool {
        self.wifi.available()
    }

    /// The first save of a group or a sound, as the Save dialog would begin: under its own
    /// name in the user folder, numbered if that's taken.
    pub(crate) fn save_unasked(&mut self) {
        let Some(d) = &mut self.save_dialog else { return };
        // (Rendering a preview would hold up what's playing.)
        d.preview = false;
        // (One with no name of its own is called as the displays show it.)
        let name = match d.what {
            _ if !d.name.trim().is_empty() => d.name.clone(),
            FileItem::Group(g) => format!("Group {}{}", (b'A' + (g % 8) as u8) as char, g / 8 + 1),
            FileItem::Sound(_, n) | FileItem::Slot(_, n, _) => format!("Sound {}", n + 1),
        };
        for n in 1..1000 {
            let Some(dialog) = &mut self.save_dialog else { break };
            dialog.name = if n == 1 { name.clone() } else { format!("{name} ({n})") };
            self.confirm_save();
            match &mut self.save_dialog {
                Some(d) if d.confirm_overwrite => d.confirm_overwrite = false,
                _ => break,
            }
        }
        let saved = self.save_dialog.take().is_none();
        self.say_item_saved(saved);
    }

    /// Whether a group or a sound was saved (the status line has the file, or why not).
    pub(crate) fn say_item_saved(&mut self, saved: bool) {
        if !self.windowless() {
            return;
        }
        let file = Path::new(&self.status).file_stem().map(|n| n.to_string_lossy().into_owned());
        let says = match file.filter(|_| saved) {
            Some(name) => format!("Saved {name}"),
            None => format!("Not saved: {}", self.status),
        };
        self.notice.show(says, Instant::now());
    }

    /// File ▸ Export Audio…: its window, or the export at once, as its window would begin,
    /// into the user folder's Exports.
    pub(crate) fn export_audio(&mut self) {
        if !self.windowless() {
            self.export.open = true;
            return;
        }
        if self.export.running.is_some() {
            return;
        }
        self.export.settings.folder = Some(self.user_dir().join("Exports"));
        self.start_export();
        let says = if self.export.running.is_some() { "Exporting audio…".into() } else { format!("Not exported: {}", self.status) };
        self.notice.show(says, Instant::now());
    }

    /// Each frame with no window: an export's end and a save that failed.
    pub(crate) fn say_without_a_window(&mut self) {
        let exporting = self.export.running.is_some();
        self.poll_export();
        if exporting && self.export.running.is_none() {
            self.notice.show(self.status.clone(), Instant::now());
        }
        if let Some(failed) = self.saving.failed.take() {
            self.notice.show(format!("Not saved: {}", failed.error), Instant::now());
        }
    }
}
