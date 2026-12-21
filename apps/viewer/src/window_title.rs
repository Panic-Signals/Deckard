//! The window's title: the project's name, then DECKARD's.

use eframe::egui;

impl crate::App {
    /// Name the window after the project, when that changed.
    pub(crate) fn title_window(&self, ctx: &egui::Context) {
        let title = if self.doc.is_some() { format!("{} — DECKARD", self.project_name()) } else { "DECKARD".to_string() };
        let id = egui::Id::new("window-title");
        if ctx.data(|d| d.get_temp::<String>(id)).as_ref() != Some(&title) {
            ctx.data_mut(|d| d.insert_temp(id, title.clone()));
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
        }
    }
}
