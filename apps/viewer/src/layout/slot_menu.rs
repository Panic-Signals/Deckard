//! A chain slot's menu: the ▾ at the end of its row opens it, as a right-click on the
//! row does, the way Maschine's plug-in slots work.

use super::{Act, App, change_menu, menu_style, note_rect, plugin_clipboard_menu, white};
use deckard_model::SlotInfo;
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Ui, Vec2};

/// The ▾ button at the right end of slot `i`'s row `r` (shown inside `clip`): a click
/// opens the slot's menu. Call it after the row's own `interact`, so it's on top.
pub(super) fn arrow(
    ui: &mut Ui,
    app: &App,
    r: Rect,
    clip: Rect,
    slot: &SlotInfo,
    i: usize,
    first_free: usize,
    slots: usize,
    acts: &mut Vec<Act>,
) {
    let ar = Rect::from_center_size(Pos2::new(r.right() - 10.0, r.center().y), Vec2::new(16.0, r.height()));
    if cfg!(test) {
        note_rect(ui, &format!("chain slot menu {i}"), ar);
    }
    let resp = ui.interact(ar.intersect(clip), ui.id().with(("chain-slot-menu", i)), Sense::click());
    let open = egui::Popup::is_id_open(ui.ctx(), egui::Popup::default_response_id(&resp));
    let ink = if resp.hovered() || open {
        white(255)
    } else if slot.active {
        white(170)
    } else {
        white(70)
    };
    down_triangle(&ui.painter().with_clip_rect(clip), ar.center(), 3.5, ink);
    egui::Popup::menu(&resp).style(menu_style).show(|ui| menu(ui, app, slot, i, first_free, slots, acts));
}

fn down_triangle(p: &egui::Painter, c: Pos2, r: f32, color: Color32) {
    p.add(egui::Shape::convex_polygon(
        vec![Pos2::new(c.x - r, c.y - r * 0.6), Pos2::new(c.x + r, c.y - r * 0.6), Pos2::new(c.x, c.y + r * 0.6)],
        color,
        egui::Stroke::NONE,
    ));
}

/// The items of slot `i`'s menu. `slots` is the chain's length and `first_free` the
/// first place an effect can move to (after an instrument).
pub(super) fn menu(ui: &mut Ui, app: &App, slot: &SlotInfo, i: usize, first_free: usize, slots: usize, acts: &mut Vec<Act>) {
    let plugin = slot.plugin.is_some();
    let active = slot.active;
    let movable = !slot.is_instrument();
    plugin_clipboard_menu(ui, app, app.chain(), i, slot.is_instrument(), acts);
    if plugin && ui.button("Open Plug-in Window").clicked() {
        acts.push(Act::OpenSlotEditor(i));
        ui.close();
    }
    if ui.add_enabled(movable && i > first_free, egui::Button::new("Move Up")).clicked() {
        acts.push(Act::MoveSlot(i, i - 1));
        ui.close();
    }
    if ui.add_enabled(movable && i + 1 < slots, egui::Button::new("Move Down")).clicked() {
        acts.push(Act::MoveSlot(i, i + 1));
        ui.close();
    }
    if ui.button(if active { "Bypass" } else { "Enable" }).clicked() {
        acts.push(Act::SlotActive(i, !active));
        ui.close();
    }
    change_menu(ui, app, app.chain(), i, !movable, acts);
    // The Sampler and the Audio plug-in become a New Sampler, and back.
    if i == 0 && matches!(app.chain(), deckard_doc::Chain::Sound(..)) {
        let new_sampler = slot.name == "Sampler Preview";
        if new_sampler {
            if ui
                .button("Convert to Sampler")
                .on_hover_text("A plain Sampler, as Maschine has it: Sync, Keys and the analysis go")
                .clicked()
            {
                acts.push(Act::ConvertInstrument(false));
                ui.close();
            }
        } else if (slot.module == "Sampler" || slot.module == "AudioModule")
            && ui
                .button("Convert to Sampler Preview")
                .on_hover_text("Keep its samples, in DECKARD's Sampler Preview (loops in Sync)")
                .clicked()
        {
            acts.push(Act::ConvertInstrument(true));
            ui.close();
        }
    }
    if ui.button("Remove").clicked() {
        acts.push(Act::RemoveSlot(i));
        ui.close();
    }
    ui.separator();
    if ui.button("Save Preset...").clicked() {
        acts.push(Act::SaveItem(deckard_doc::FileItem::Slot(app.group, app.sound, i), crate::SaveMode::SaveAs));
        ui.close();
    }
    if ui.button("Load Preset...").clicked() {
        acts.push(Act::OpenItem(deckard_doc::FileItem::Slot(app.group, app.sound, i)));
        ui.close();
    }
}
