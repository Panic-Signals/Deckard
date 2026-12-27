//! The browser panel, left of the arranger (the LIBRARY button, F4): the LIBRARY tab
//! (sections, Factory/User, favourites, product, Types, Characters, search, results,
//! prehear) and the FILES tab (a plain folder browser). As the approved mockup
//! (docs/superpowers/specs/2026-10-22-browser-design.md). The LIBRARY tab starts with
//! a Splice button (DECKARD's referral link, see `splice`).

use super::{Act, ContextMenu, apply, font, s00, s01, s02, s03, white};
use crate::App;
use crate::browser::{BrowseAct, FilterEdit, Tab};
use deckard_library::{BrowserContext, BrowserProjection, BrowserRows, FacetChoice, Kind, TypeFacet};
use eframe::egui::{self, Align2, Color32, ColorImage, Id, Rect, RichText, Sense, TextureHandle, TextureOptions, Ui, Vec2};

#[cfg(test)]
#[path = "browser_desktop_tests.rs"]
mod browser_desktop_tests;

/// Draws the browser header icon (three equidistant shelf lines on the left and a magnifying glass on the right).
pub(super) fn draw_browser_icon(p: &egui::Painter, r: Rect, c: Color32) {
    let x0 = (r.center().x - 9.0).floor() + 0.5;
    for i in 0..3 {
        let x = x0 + i as f32 * 3.0;
        p.vline(x, (r.center().y - 6.0)..=(r.center().y + 6.0), egui::Stroke::new(1.0, c));
    }
    p.circle_stroke(r.center() + Vec2::new(5.5, -1.0), 3.5, egui::Stroke::new(1.2, c));
    p.line_segment([r.center() + Vec2::new(8.0, 1.5), r.center() + Vec2::new(10.0, 4.5)], egui::Stroke::new(1.5, c));
}

pub const WIDTH: f32 = 300.0;
const ACCENT: Color32 = Color32::from_rgb(0xF3, 0x9C, 0x12);
const RESULT_ROW: f32 = 20.0;
/// A favorite's heart in the results.
const FAVORITE: Color32 = Color32::from_rgb(0xE8, 0x5A, 0x6E);
const CHIPS_MAX_HEIGHT: f32 = 88.0;
const TYPE_ROWS_MAX_HEIGHT: f32 = 132.0;
/// Splice's lockup (symbol and wordmark), black on transparent, 944 × 288.
const SPLICE_LOGO: &[u8] = include_bytes!("../../assets/splice-logo.png");
const SPLICE_BUTTON_HEIGHT: f32 = 36.0;
const SPLICE_LOGO_HEIGHT: f32 = 20.0;

/// What dragging a result carries: its index in the results.
#[derive(Clone, Copy)]
pub struct Dragged(pub usize);

/// What dragging a file in FILES carries.
#[derive(Clone)]
pub struct DraggedFile(pub std::path::PathBuf);

const KINDS: [(Kind, &str); 7] = [
    (Kind::Project, "Projects"),
    (Kind::Group, "Groups"),
    (Kind::Sound, "Sounds"),
    (Kind::Instrument, "Instruments"),
    (Kind::Effect, "Effects"),
    (Kind::Loop, "Loops"),
    (Kind::OneShot, "One-shots"),
];

pub fn panel(app: &mut App, ui: &mut Ui) {
    let mut acts = Vec::new();
    egui::Panel::left("browser")
        .exact_size(WIDTH)
        .resizable(false)
        .frame(egui::Frame::new().fill(s00()).inner_margin(egui::Margin { left: 6, right: 6, top: 9, bottom: 6 }))
        .show(ui, |ui| {
            let panel_rect = ui.max_rect().expand2(Vec2::new(6.0, 0.0));
            ui.painter().rect_filled(
                Rect::from_min_max(
                    egui::pos2(panel_rect.left(), panel_rect.top() - 9.0),
                    egui::pos2(panel_rect.right(), panel_rect.top() - 6.0),
                ),
                0.0,
                Color32::BLACK,
            );
            ui.spacing_mut().item_spacing = Vec2::new(4.0, 4.0);
            ui.horizontal(|ui| {
                for (tab, label) in [(Tab::Library, "LIBRARY"), (Tab::Files, "FILES")] {
                    if chip(ui, label, app.browser.tab == tab, 12.0).clicked() {
                        acts.push(Act::Browse(BrowseAct::Tab(tab)));
                    }
                }
            });
            ui.add_space(2.0);
            if app.browser.rack_import_failure.is_some() {
                ui.label(RichText::new("Direct Rack import is unavailable.").color(ui.visuals().error_fg_color));
                ui.label("To open the Rack manually, use File → Open in Reaktor.");
            }
            match app.browser.tab {
                Tab::Library => library(app, ui, &mut acts),
                Tab::Files => files(app, ui, &mut acts),
            }
        });
    keyboard(app, ui, &mut acts);
    apply(app, acts);
}

fn keyboard(app: &App, ui: &Ui, acts: &mut Vec<Act>) {
    if ui.ctx().egui_wants_keyboard_input() {
        return;
    }
    let (up, down, left, right) = ui.input_mut(|input| {
        (
            input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp),
            input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown),
            input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft),
            input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight),
        )
    });
    if !up && !down && !left && !right {
        return;
    }

    match app.browser.tab {
        Tab::Library => {
            let Some(projection) = &app.browser.projection else { return };
            let Some(selected) = app.browser.selected else {
                if !projection.results.items.is_empty() {
                    acts.push(Act::Browse(BrowseAct::Select(0)));
                }
                return;
            };
            if up || down {
                let last = projection.results.items.len().saturating_sub(1);
                let next = if up { selected.saturating_sub(1) } else { (selected + 1).min(last) };
                acts.push(Act::Browse(BrowseAct::Select(next)));
            } else if right {
                acts.push(Act::Browse(BrowseAct::Prehear(selected)));
            } else if left {
                acts.push(Act::Browse(BrowseAct::StopPrehear));
            }
        }
        Tab::Files => {
            if app.browser.files.is_empty() {
                if left {
                    acts.push(Act::Browse(BrowseAct::Up));
                }
                return;
            }
            let selected =
                app.browser.file_selected.as_ref().and_then(|path| app.browser.files.iter().position(|entry| &entry.path == path));
            if up || down {
                let next = match selected {
                    Some(i) if up => i.saturating_sub(1),
                    Some(i) => (i + 1).min(app.browser.files.len() - 1),
                    None => 0,
                };
                let entry = &app.browser.files[next];
                acts.push(Act::Browse(BrowseAct::SelectFile(entry.path.clone())));
            } else if let Some(path) = app.browser.file_selected.clone() {
                let is_dir = app.browser.files.iter().any(|entry| entry.path == path && entry.dir);
                if right {
                    if is_dir {
                        acts.push(Act::Browse(BrowseAct::Folder(path)));
                    } else {
                        acts.push(Act::Browse(BrowseAct::PrehearFile(path)));
                    }
                } else if left {
                    if is_dir {
                        acts.push(Act::Browse(BrowseAct::Up));
                    } else {
                        acts.push(Act::Browse(BrowseAct::StopPrehear));
                    }
                }
            } else if left {
                acts.push(Act::Browse(BrowseAct::Up));
            }
        }
    }
}

fn library(app: &App, ui: &mut Ui, acts: &mut Vec<Act>) {
    let b = &app.browser;
    let q = &b.query;
    splice_button(ui);
    ui.horizontal_wrapped(|ui| {
        for (k, label) in KINDS {
            if chip(ui, label, q.kind == k, 11.0).clicked() {
                acts.push(Act::Browse(BrowseAct::Kind(k)));
            }
        }
    });
    ui.horizontal(|ui| {
        for (user, label) in [(false, "Factory"), (true, "User")] {
            if chip(ui, label, q.user == user, 11.0).clicked() {
                acts.push(Act::Browse(BrowseAct::User(user)));
            }
        }
        ui.add_space(8.0);
        if chip(ui, if q.favorites { "♥ Favorites" } else { "♡ Favorites" }, q.favorites, 11.0).clicked() {
            acts.push(Act::Browse(BrowseAct::Favorites(!q.favorites)));
        }
    });
    let items = if let Some(projection) = &b.projection {
        filters(ui, projection, BrowserContext { kind: q.kind, user: q.user }, acts);
        &projection.results.items
    } else {
        &b.results.items
    };
    let mut text = q.text.clone();
    let edit = ui.add(egui::TextEdit::singleline(&mut text).hint_text("🔍 search").desired_width(ui.available_width()));
    if edit.changed() {
        acts.push(Act::Browse(BrowseAct::Text(text)));
    }
    let n = items.len();
    let status = if let Some(e) = &b.error {
        format!("Library: {e}")
    } else if b.waiting() {
        "Loading…".to_string()
    } else {
        format!("{n} results")
    };
    ui.horizontal(|ui| {
        ui.label(RichText::new(status).size(10.0).color(white(142)));
        if ui.button("Refresh").on_hover_text("Scan the library again, including expansions installed since DECKARD opened").clicked() {
            acts.push(Act::Browse(BrowseAct::Rescan));
        }
    });
    // Nothing matched: offer Splice, searched for the same words.
    if n == 0 && !b.waiting() && !q.text.trim().is_empty() {
        splice_line(ui, &format!("Nothing here for \"{}\". Find it on Splice ↗", q.text.trim()), Some(&q.text));
    }
    results(app, items, ui, acts);
}

fn filters(ui: &mut Ui, projection: &BrowserProjection, context: BrowserContext, acts: &mut Vec<Act>) {
    let id = Id::new(("browser-filters", context.kind, context.user));
    let effective = &projection.effective;
    if context.has_vendor_filter() {
        ui.add_enabled_ui(!projection.vendors.is_empty(), |ui| {
            filter_combo(ui, id.with("vendor"), "All Vendors", effective.vendor.as_deref(), &projection.vendors, |key| {
                acts.push(Act::Browse(BrowseAct::VendorKey(key)));
            });
        });
    }
    if !projection.products.is_empty() {
        filter_combo(ui, id.with("product"), "All libraries", effective.product.as_deref(), &projection.products, |key| {
            acts.push(Act::Browse(BrowseAct::ProductKey(key)));
        });
    }
    for (level, all) in ["All Banks", "All Sub-banks"].into_iter().enumerate() {
        let parent = effective.bank.get(..level).unwrap_or_default();
        let id = id.with(("bank", level, &effective.product, parent));
        if let Some(product) = &effective.product
            && !projection.banks[level].is_empty()
        {
            filter_combo(ui, id, all, effective.bank.get(level).map(String::as_str), &projection.banks[level], |key| {
                acts.push(Act::Browse(BrowseAct::BankKey { level, key, product: product.clone(), parent: parent.to_vec() }));
            });
        }
    }
    if projection.types.iter().any(|row| !row.choices.is_empty()) {
        label(ui, "TYPES");
        egui::ScrollArea::vertical().id_salt(id.with("types")).max_height(TYPE_ROWS_MAX_HEIGHT).auto_shrink([false, true]).show(ui, |ui| {
            for row in projection.types.iter().filter(|row| !row.choices.is_empty()) {
                if !row.parent.is_empty() {
                    label(ui, &type_parent_label(&projection.types, &row.parent));
                }
                let selected = |key: &String| {
                    effective.types.iter().any(|path| path.starts_with(&row.parent) && path.get(row.parent.len()) == Some(key))
                };
                let all = if row.parent.is_empty() { "All Types" } else { "All" };
                filter_chips(ui, id.with(("type", &row.parent)), all, &row.choices, selected, |keys, edit| {
                    acts.push(Act::Browse(BrowseAct::TypeKeys { parent: row.parent.clone(), keys, edit }));
                });
            }
        });
    }
    if !projection.characters.is_empty() {
        label(ui, "CHARACTERS");
        let id = id.with("characters");
        egui::ScrollArea::vertical().id_salt(id).max_height(CHIPS_MAX_HEIGHT).auto_shrink([false, true]).show(ui, |ui| {
            filter_chips(
                ui,
                id,
                "All Characters",
                &projection.characters,
                |key| effective.characters.contains(key),
                |keys, edit| {
                    acts.push(Act::Browse(BrowseAct::CharacterKeys { keys, edit }));
                },
            );
        });
    }
}

fn type_parent_label(rows: &[TypeFacet], parent: &[String]) -> String {
    parent
        .iter()
        .enumerate()
        .filter_map(|(level, key)| {
            let row = rows.iter().find(|row| row.parent == parent[..level])?;
            row.choices.iter().find(|choice| &choice.key == key).map(|choice| choice.label.as_str())
        })
        .collect::<Vec<_>>()
        .join(" › ")
}

fn filter_combo(ui: &mut Ui, id: Id, all: &str, selected: Option<&str>, choices: &[FacetChoice], mut choose: impl FnMut(Option<String>)) {
    let chosen = choices.iter().find(|choice| Some(choice.key.as_str()) == selected);
    let title = chosen.map_or(all, |choice| choice.label.as_str());
    crate::layout::combo(id).width(ui.available_width()).selected_text(title).show_ui(ui, |ui| {
        if ui.selectable_label(chosen.is_none(), all).clicked() {
            choose(None);
        }
        for choice in choices {
            if ui.selectable_label(selected == Some(&choice.key), &choice.label).clicked() {
                choose(Some(choice.key.clone()));
            }
        }
    });
}

fn filter_chips(
    ui: &mut Ui,
    id: Id,
    all: &str,
    choices: &[FacetChoice],
    selected: impl Fn(&String) -> bool,
    mut choose: impl FnMut(Vec<String>, FilterEdit),
) {
    let anchor_id = id.with("range-anchor");
    ui.horizontal_wrapped(|ui| {
        let any_selected = choices.iter().any(|choice| selected(&choice.key));
        if chip_with_id(ui, all, !any_selected, 11.0, Some(id.with("clear"))).clicked() {
            ui.ctx().data_mut(|data| data.remove::<String>(anchor_id));
            choose(Vec::new(), FilterEdit::Clear);
        }
        for (index, choice) in choices.iter().enumerate() {
            let on = selected(&choice.key);
            let text = format!("{} {}", choice.label, choice.count);
            if !chip_with_id(ui, &text, on, 11.0, Some(id.with(("choice", &choice.key)))).clicked() {
                continue;
            }
            let modifiers = ui.input(|input| input.modifiers);
            if modifiers.shift {
                let anchor: Option<String> = ui.ctx().data(|data| data.get_temp(anchor_id));
                if let Some(from) = choices.iter().position(|choice| Some(&choice.key) == anchor.as_ref()) {
                    let range = from.min(index)..=from.max(index);
                    choose(choices[range].iter().map(|choice| choice.key.clone()).collect(), FilterEdit::Add);
                    continue;
                }
            }
            ui.ctx().data_mut(|data| data.insert_temp(anchor_id, choice.key.clone()));
            let edit = if modifiers.shift {
                FilterEdit::Add
            } else if on {
                FilterEdit::Remove
            } else if modifiers.ctrl || modifiers.command || modifiers.mac_cmd {
                FilterEdit::Add
            } else {
                FilterEdit::Replace
            };
            choose(vec![choice.key.clone()], edit);
        }
    });
}

/// The Splice button: the same dark grey as the filter chips, the width of the
/// panel, Splice's logo in white on it. Opens Splice's front page through DECKARD's
/// referral link, saying so on hover.
fn splice_button(ui: &mut Ui) {
    // Decoded once per run; kept in the context's data. (Loading the texture must
    // happen outside `data_mut`: both take the context's lock.)
    let id = Id::new("splice-logo");
    let logo: TextureHandle = match ui.ctx().data(|d| d.get_temp(id)) {
        Some(t) => t,
        None => {
            let img = image::load_from_memory(SPLICE_LOGO).expect("the Splice logo is a PNG").to_rgba8();
            // The file is black on transparent. Flip the ink to white; the edges' alpha stays.
            let (w, h) = (img.width() as usize, img.height() as usize);
            let mut raw = img.into_raw();
            for px in raw.chunks_exact_mut(4) {
                px[0] = 255 - px[0];
                px[1] = 255 - px[1];
                px[2] = 255 - px[2];
            }
            let ci = ColorImage::from_rgba_unmultiplied([w, h], &raw);
            let t = ui.ctx().load_texture("splice-logo", ci, TextureOptions::LINEAR);
            ui.ctx().data_mut(|d| d.insert_temp(id, t.clone()));
            t
        }
    };
    let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), SPLICE_BUTTON_HEIGHT), Sense::click());
    let resp = resp.on_hover_text(crate::splice::DISCLOSURE);
    // Same greys as the Projects / Groups / Sounds chips: S02 at rest, S03 under the pointer.
    let fill = if resp.is_pointer_button_down_on() {
        s01()
    } else if resp.hovered() {
        s03()
    } else {
        s02()
    };
    ui.painter().rect_filled(r, 6.0, fill);
    let [w, h] = logo.size();
    let size = Vec2::new(SPLICE_LOGO_HEIGHT * w as f32 / h as f32, SPLICE_LOGO_HEIGHT);
    let logo_rect = Rect::from_center_size(r.center(), size);
    ui.painter().image(logo.id(), logo_rect, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), crate::layout::ink());
    if resp.clicked() {
        crate::splice::open(ui.ctx(), None);
    }
}

/// A line that opens Splice (through DECKARD's referral link), saying so on hover.
fn splice_line(ui: &mut Ui, text: &str, search: Option<&str>) {
    let link =
        ui.add(egui::Button::new(RichText::new(text).size(10.0).color(white(170))).frame(false)).on_hover_text(crate::splice::DISCLOSURE);
    if link.clicked() {
        crate::splice::open(ui.ctx(), search);
    }
}

/// A list a controller steps through ([`scroll_to_selected`]): its scroll bar always shows.
/// A floating one faded in and out at each step, and the window drew as fast as it could
/// while it did (about half the frames of a 2 ms-a-frame step, `browser_tests`).
pub(crate) fn selection_list() -> egui::ScrollArea {
    egui::ScrollArea::vertical().scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible)
}

/// Centre a list on its selected row once for each selection (when the row is laid out),
/// not every frame. A row near either end can't be centred, and asking again every frame
/// kept egui's scroll animating, and repainting at once, for as long as it was shown
/// (hundreds of frames a second, 2026-12-07). It jumps there rather than glides: stepping
/// through a list from a controller started a new glide each step, and the window drew
/// as fast as it could for as long as that went on (150-300 frames a second for seconds,
/// the spin watchdog, 2026-12-07).
pub(crate) fn scroll_to_selected(ui: &mut Ui, list: Id, selection: impl std::hash::Hash, r: Rect) {
    let id = list.with("scrolled-to");
    let mut h = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(&selection, &mut h);
    let key = std::hash::Hasher::finish(&h);
    if ui.ctx().data(|d| d.get_temp::<u64>(id)) != Some(key) {
        ui.ctx().data_mut(|d| d.insert_temp(id, key));
        ui.scroll_to_rect_animation(r, Some(egui::Align::Center), egui::style::ScrollAnimation::none());
    }
}

fn results(app: &App, items: &BrowserRows, ui: &mut Ui, acts: &mut Vec<Act>) {
    let b = &app.browser;
    let footer = if b.query.kind == Kind::Group { 58.0 } else { 34.0 };
    let height = (ui.available_height() - footer).max(60.0);
    let row_step = RESULT_ROW + ui.spacing().item_spacing.y;
    let out = selection_list().id_salt("browser-results").max_height(height).auto_shrink([false, false]).show_rows(
        ui,
        RESULT_ROW,
        items.len(),
        |ui, rows| {
            for i in rows {
                let item = &items[i];
                let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), RESULT_ROW), Sense::click_and_drag());
                let selected = b.selected == Some(i);
                if selected {
                    scroll_to_selected(ui, Id::new("browser-results"), (i, items.len(), &item.path), r);
                }
                let fill = if selected {
                    Color32::from_rgb(0x33, 0x40, 0x5A)
                } else if resp.hovered() {
                    s02()
                } else if i % 2 == 0 {
                    s01()
                } else {
                    s00()
                };
                ui.painter().rect_filled(r, 0.0, fill);
                // The heart: a click adds or removes the favorite (as the right-click menu does).
                let heart = Rect::from_center_size(r.left_center() + Vec2::new(12.0, 0.0), Vec2::splat(RESULT_ROW));
                let tip = if item.favorite { "Remove from Favorites" } else { "Add to Favorites" };
                let hr = ui.interact(heart, Id::new(("browser-favorite", &item.path, &item.uuid)), Sense::click()).on_hover_text(tip);
                hr.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, tip));
                let (glyph, color) = match (item.favorite, hr.hovered(), resp.hovered()) {
                    (true, _, _) => ("♥", FAVORITE),
                    (false, true, _) => ("♡", white(220)),
                    (false, false, true) => ("♡", white(110)),
                    (false, false, false) => ("♡", white(45)),
                };
                ui.painter().text(heart.center(), Align2::CENTER_CENTER, glyph, font(11.0), color);
                if hr.clicked() {
                    acts.push(Act::Browse(BrowseAct::Favorite(i, !item.favorite)));
                }
                let detail = match (item.tempo, &item.product) {
                    (Some(t), _) if matches!(item.kind, Kind::Loop) => format!("{t:.0} BPM"),
                    (_, Some(p)) => p.clone(),
                    _ => String::new(),
                };
                let name_right = if detail.is_empty() {
                    r.right() - 6.0
                } else {
                    let dr =
                        ui.painter().text(r.right_center() - Vec2::new(10.0, 0.0), Align2::RIGHT_CENTER, detail, font(10.0), white(120));
                    (dr.left() - 6.0).max(r.left() + 24.0)
                };
                let name_clip = Rect::from_min_max(r.min, egui::pos2(name_right, r.bottom()));
                ui.painter().with_clip_rect(name_clip).text(
                    r.left_center() + Vec2::new(24.0, 0.0),
                    Align2::LEFT_CENTER,
                    &item.name,
                    font(11.0),
                    white(230),
                );
                if resp.double_clicked() {
                    acts.push(Act::Browse(BrowseAct::Load(i, None)));
                } else if resp.clicked() {
                    acts.push(Act::Browse(BrowseAct::Select(i)));
                }
                if resp.drag_started() {
                    resp.dnd_set_drag_payload(Dragged(i));
                }
                resp.menu_on_right_click(|ui| {
                    let label = if item.favorite { "Remove from Favorites" } else { "Add to Favorites" };
                    if ui.button(label).clicked() {
                        acts.push(Act::Browse(BrowseAct::Favorite(i, !item.favorite)));
                        ui.close();
                    }
                    if !item.path.as_os_str().is_empty() && ui.button("Open File Location").clicked() {
                        acts.push(Act::Browse(BrowseAct::RevealFile(item.path.clone())));
                        ui.close();
                    }
                });
            }
        },
    );
    let last_id = Id::new("browser-results-last-selected");
    let prev: Option<usize> = ui.ctx().data(|d| d.get_temp(last_id)).flatten();
    if prev != b.selected {
        ui.ctx().data_mut(|d| d.insert_temp(last_id, b.selected));
        if let Some(sel) = b.selected {
            let vp_h = out.inner_rect.height();
            let top = sel as f32 * row_step;
            let bottom = top + RESULT_ROW;
            let mut offset = out.state.offset.y;
            if top < offset {
                offset = top;
            } else if bottom > offset + vp_h {
                offset = (bottom - vp_h).max(0.0);
            }
            if (offset - out.state.offset.y).abs() > 0.5 {
                let mut state = out.state;
                state.offset.y = offset;
                state.store(ui.ctx(), out.id);
                ui.ctx().request_repaint();
            }
        }
    }
    if b.query.kind == Kind::Group {
        group_load_row(app, ui, acts);
    }
    prehear_row(app, ui, acts);
}

/// The FILES tab: pinned folders, the folder shown (up, pin), what's in it.
fn files(app: &App, ui: &mut Ui, acts: &mut Vec<Act>) {
    let b = &app.browser;
    let pins = &app.settings.favorite_folders;
    if !pins.is_empty() {
        label(ui, "FAVORITE FOLDERS");
        for d in pins {
            let name = d.file_name().map_or_else(|| d.display().to_string(), |n| n.to_string_lossy().into_owned());
            let resp = ui
                .add(egui::Button::new(RichText::new(format!("★ {name}")).size(11.0)).frame(false))
                .on_hover_text(d.display().to_string());
            if resp.clicked() {
                acts.push(Act::Browse(BrowseAct::Folder(d.clone())));
            }
            resp.menu_on_right_click(|ui| {
                if ui.button("Open File Location").clicked() {
                    acts.push(Act::Browse(BrowseAct::RevealFile(d.clone())));
                    ui.close();
                }
                if ui.button("Remove from Favorites").clicked() {
                    acts.push(Act::Browse(BrowseAct::PinFolder(d.clone(), false)));
                    ui.close();
                }
            });
        }
        ui.separator();
    }
    ui.horizontal(|ui| {
        if ui.button("↑").on_hover_text("The folder above").clicked() {
            acts.push(Act::Browse(BrowseAct::Up));
        }
        let pinned = pins.contains(&b.files_dir);
        if ui.button(if pinned { "★" } else { "☆" }).on_hover_text("Pin this folder").clicked() {
            acts.push(Act::Browse(BrowseAct::PinFolder(b.files_dir.clone(), !pinned)));
        }
        ui.add(
            egui::Label::new(RichText::new(format!("📁 {}", b.files_dir.display())).size(10.0).color(white(180)))
                .truncate()
                .sense(Sense::click()),
        )
        .menu_on_right_click(|ui| {
            if ui.button("Open File Location").clicked() {
                acts.push(Act::Browse(BrowseAct::RevealFile(b.files_dir.clone())));
                ui.close();
            }
        });
    });
    // Type or paste a path, then Enter. Clicking a folder clears whatever was typed.
    let path_id = Id::new("files-path");
    let mut draft = ui.ctx().data(|d| d.get_temp::<String>(path_id)).unwrap_or_else(|| b.files_dir.display().to_string());
    let edit = ui.add(
        egui::TextEdit::singleline(&mut draft).id(path_id).desired_width(ui.available_width()).hint_text("Paste a folder path, then Enter"),
    );
    if edit.changed() {
        let typed = draft.clone();
        ui.ctx().data_mut(|d| d.insert_temp(path_id, typed));
    }
    if !edit.has_focus() {
        ui.ctx().data_mut(|d| d.remove::<String>(path_id));
    }
    if edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
        let path = std::path::PathBuf::from(draft.trim());
        if !path.as_os_str().is_empty() {
            acts.push(Act::Browse(BrowseAct::Folder(path)));
        }
    }
    let height = (ui.available_height() - 34.0).max(60.0);
    selection_list().max_height(height).auto_shrink([false, false]).show_rows(ui, RESULT_ROW, b.files.len(), |ui, rows| {
        for i in rows {
            let e = &b.files[i];
            let (r, resp) = ui.allocate_exact_size(Vec2::new(ui.available_width(), RESULT_ROW), Sense::click_and_drag());
            let selected = b.file_selected.as_ref() == Some(&e.path);
            if selected {
                scroll_to_selected(ui, Id::new("browser-files"), (i, b.files.len(), &e.path), r);
            }
            let fill = if selected {
                Color32::from_rgb(0x33, 0x40, 0x5A)
            } else if resp.hovered() {
                s02()
            } else if i % 2 == 0 {
                s01()
            } else {
                s00()
            };
            ui.painter().rect_filled(r, 0.0, fill);
            let name = e.path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let text = if e.dir { format!("📁 {name}") } else { name };
            ui.painter().text(r.left_center() + Vec2::new(6.0, 0.0), Align2::LEFT_CENTER, text, font(11.0), white(230));
            if e.dir {
                if resp.clicked() {
                    acts.push(Act::Browse(BrowseAct::Folder(e.path.clone())));
                }
            } else if resp.double_clicked() {
                acts.push(Act::Browse(BrowseAct::LoadFile(e.path.clone(), None)));
            } else if resp.clicked() {
                acts.push(Act::Browse(BrowseAct::SelectFile(e.path.clone())));
            }
            if !e.dir && resp.drag_started() {
                resp.dnd_set_drag_payload(DraggedFile(e.path.clone()));
            }
            resp.menu_on_right_click(|ui| {
                if ui.button("Open File Location").clicked() {
                    acts.push(Act::Browse(BrowseAct::RevealFile(e.path.clone())));
                    ui.close();
                }
            });
        }
    });
    group_load_row(app, ui, acts);
}

/// `+ ROUTING` and `+ PATTERNS`: whether loading a group loads its routing and patterns.
fn group_load_row(app: &App, ui: &mut Ui, acts: &mut Vec<Act>) {
    let b = &app.browser;
    ui.horizontal(|ui| {
        if chip(ui, "+ ROUTING", b.routing, 10.0).on_hover_text("Load the group's sound and group routing").clicked() {
            acts.push(Act::Browse(BrowseAct::Routing(!b.routing)));
        }
        if chip(ui, "+ PATTERNS", b.patterns, 10.0).on_hover_text("Load the group's patterns").clicked() {
            acts.push(Act::Browse(BrowseAct::Patterns(!b.patterns)));
        }
    });
}

/// ▶, auto-prehear and its level.
pub(super) fn prehear_row(app: &App, ui: &mut Ui, acts: &mut Vec<Act>) {
    let b = &app.browser;
    ui.horizontal(|ui| {
        let can = b.can_prehear_selected();
        if ui.add_enabled(can, egui::Button::new("▶ Prehear")).clicked()
            && let Some(i) = b.selected
        {
            acts.push(Act::Browse(BrowseAct::Prehear(i)));
        }
        let mut auto = b.prehear_auto;
        if ui.checkbox(&mut auto, "auto").changed() {
            acts.push(Act::Browse(BrowseAct::PrehearAuto(auto)));
        }
        let mut gain = b.prehear_gain;
        if ui.add(egui::Slider::new(&mut gain, 0.0..=1.0).show_value(false)).changed() {
            acts.push(Act::Browse(BrowseAct::Gain(gain)));
        }
    });
}

/// A small rounded toggle with `text`, lit when `on`.
pub(super) fn chip(ui: &mut Ui, text: &str, on: bool, size: f32) -> egui::Response {
    chip_with_id(ui, text, on, size, None)
}

fn chip_with_id(ui: &mut Ui, text: &str, on: bool, size: f32, id: Option<Id>) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(text.to_string(), font(size), if on { Color32::BLACK } else { white(200) });
    let size = galley.size() + Vec2::new(12.0, 6.0);
    let (r, resp) = if let Some(id) = id {
        let (_, rect) = ui.allocate_space(size);
        (rect, ui.interact(rect, id, Sense::click()))
    } else {
        ui.allocate_exact_size(size, Sense::click())
    };
    resp.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, on, text));
    let fill = if on {
        ACCENT
    } else if resp.hovered() {
        s03()
    } else {
        s02()
    };
    ui.painter().rect_filled(r, 9.0, fill);
    ui.painter().galley(r.center() - galley.size() / 2.0, galley, crate::layout::ink());
    resp
}

fn label(ui: &mut Ui, text: &str) {
    ui.label(RichText::new(text).size(9.0).color(white(120)));
}
