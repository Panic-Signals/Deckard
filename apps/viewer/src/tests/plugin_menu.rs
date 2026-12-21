use super::*;

/// A catalog with `n` VST3 plug-ins from one vendor, so the vendor submenu is long
/// enough to reach past the 520 px box the plug-in menus used to scroll in.
fn one_vendor(app: &mut App, n: usize) {
    app.catalog.entries = (0..n)
        .map(|i| deckard_plugins::scan::Entry {
            kind: deckard_plugins::scan::Kind::Vst3,
            vendor: "Acme".into(),
            name: format!("Plug-in {i:03}"),
            instrument: true,
            location: String::new(),
            cid: format!("{i:032X}"),
        })
        .collect();
    app.settings.use_vst3 = true;
}

/// A long vendor submenu stays inside the window without the small-screen option,
/// starts clipped, and can be scrolled to its last entry without showing a scrollbar.
#[test]
fn a_long_vendor_menu_shows_and_picks_its_last_entry() {
    let mut h = blank_harness(false);
    one_vendor(h.state_mut(), 24);
    h.run_steps(3);
    h.get_by_label("Add plug-in").click();
    h.run_steps(3);
    h.get_by_label("VST3 ⏵").hover();
    h.run_steps(3);
    h.get_by_label("Acme ⏵").hover();
    h.run_steps(3);

    let last = h.get_by_label("Plug-in 023");
    let window = h.ctx.content_rect();
    assert!(last.rect().top() > window.bottom(), "the long submenu starts clipped: {:?} in {window:?}", last.rect());
    h.hover_at(h.get_by_label("Plug-in 000").rect().center());
    for _ in 0..20 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -120.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(3);
    let last = h.get_by_label("Plug-in 023");
    assert!(last.rect().bottom() <= window.bottom(), "the last entry scrolls into the window: {:?} in {window:?}", last.rect());
    last.click();
    h.run_steps(3);
    let slot = project_of(&h).groups[0].sounds[0].slots.first().cloned().expect("the plug-in went in");
    assert_eq!(slot.plugin.as_ref().map(|p| p.id.clone()), Some(format!("Acme:VST3:INSTR:{:032X}", 23)));
}

/// The Internal menu lists DECKARD's modules at full height and puts one in a slot.
#[test]
fn the_internal_menu_adds_a_module() {
    let mut h = blank_harness(false);
    h.run_steps(3);
    h.get_by_label("Add plug-in").click();
    h.run_steps(3);
    h.get_by_label("Internal ⏵").hover();
    h.run_steps(3);
    let name = deckard_model::module_label(deckard_model::INTERNAL_INSTRUMENTS[0]);
    h.get_by_label(name).click();
    h.run_steps(3);
    assert_eq!(project_of(&h).groups[0].sounds[0].slots.len(), 1, "the module went into the sound's chain");
}

/// A list that fits in the window ends on its last row, with no blank band under it.
#[test]
fn a_menu_that_fits_ends_on_its_last_row() {
    let mut h = blank_harness(false);
    h.set_size(egui::vec2(1500.0 + layout::CONTROLLER_WIDTH, 2200.0));
    h.run_steps(3);
    h.get_by_label("Add plug-in").click();
    h.run_steps(3);
    h.get_by_label("Internal ⏵").hover();
    h.run_steps(6);
    let last = h.get_by_label("Saturator");
    let item_bottom = last.rect().bottom();
    assert!(item_bottom < 2200.0, "Saturator is on screen: {item_bottom}");
    let menu_bottom = popup_bottom(&last, 2200.0);
    let gap = menu_bottom - item_bottom;
    assert!(gap < 24.0, "blank space under the last row: {gap} (item {item_bottom}, menu {menu_bottom})");
}

/// The popup that holds `item`, stopping before the window itself.
fn popup_bottom(item: &egui_kittest::Node<'_>, window_h: f32) -> f32 {
    use egui_kittest::kittest::NodeT;
    let mut bottom = item.rect().bottom();
    let mut node = item.clone();
    while let Some(parent) = node.parent() {
        if parent.accesskit_node().bounding_box().is_none() {
            node = parent;
            continue;
        }
        let rect = parent.rect();
        if rect.top() <= 1.0 && rect.height() > window_h - 8.0 {
            break;
        }
        bottom = bottom.max(rect.bottom());
        node = parent;
    }
    bottom
}
