use super::panel;
use crate::App;
use crate::browser::BrowseAct;
use deckard_library::{Item, Kind, Library};
use eframe::egui::{self, Modifiers, accesskit::Toggled};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};

fn browser() -> (tempfile::TempDir, Harness<'static, App>) {
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("index.db3");
    let mut library = Library::new(None, &index).unwrap();
    for (name, kind, extension, types, character) in [
        ("A-Mono", Kind::Instrument, "nksf", &["Bass", "Mono"][..], "Analog"),
        ("D-Poly", Kind::Instrument, "nksf", &["Bass", "Poly"][..], "Digital"),
        ("G-FM", Kind::Instrument, "nksf", &["Bass", "FM"][..], "Gritty"),
        ("P-Piano", Kind::Instrument, "nksf", &["Keys"][..], "Acoustic"),
        ("S-Solo", Kind::Instrument, "nksf", &["Lead"][..], "Bright"),
        ("V-Strings", Kind::Instrument, "nksf", &["Strings"][..], "Soft"),
        ("Deep Electric", Kind::Sound, "mxsnd", &["Bass", "Mono", "Electric"][..], ""),
        ("Deep Upright", Kind::Sound, "mxsnd", &["Bass", "Mono", "Upright"][..], ""),
    ] {
        let bank = match name {
            "A-Mono" => vec!["Synth", "Factory Bank", "Mono Sub-bank"],
            "V-Strings" => vec!["Synth", "Expansion Bank"],
            _ if kind == Kind::Sound => Vec::new(),
            _ => vec!["Synth", "Factory Bank"],
        };
        library.add_entry(Item {
            kind,
            name: name.into(),
            path: dir.path().join(format!("{name}.{extension}")),
            product: Some("Synth".into()),
            bank: bank.into_iter().map(str::to_owned).collect(),
            types: vec![types.iter().map(|value| (*value).to_owned()).collect()],
            characters: (!character.is_empty()).then(|| character.to_owned()).into_iter().collect(),
            ..Default::default()
        });
    }
    drop(library);
    let mut app = App::default();
    app.browser.start(None, index, Vec::new());
    app.browser.open = true;
    app.browse(BrowseAct::Kind(Kind::Instrument));
    app.browser.wait();
    let h = Harness::builder().with_size(egui::vec2(460.0, 850.0)).build_ui_state(|ui, app: &mut App| panel(app, ui), app);
    (dir, h)
}

fn click(h: &mut Harness<'static, App>, label: &str, modifiers: Modifiers) {
    let node = h.query_by_label(label).unwrap_or_else(|| panic!("expected a filter chip named {label:?}"));
    let pos = node.rect().center();
    h.hover_at(pos);
    h.step();
    for pressed in [true, false] {
        h.event(egui::Event::ModifiersChanged(modifiers));
        h.event(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers });
        h.step();
    }
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    h.state_mut().browser.wait();
    h.run_steps(2);
}

fn selected(h: &Harness<'static, App>, label: &str) -> bool {
    h.query_by_label(label).unwrap().accesskit_node().toggled() == Some(Toggled::True)
}

fn assert_results(h: &Harness<'static, App>, expected: &[&str]) {
    let names = h.state().browser.results.items.iter().map(|item| item.name.as_str()).collect::<Vec<_>>();
    assert_eq!(names, expected);
}

#[test]
fn desktop_type_clicks_replace_toggle_and_extend_only_the_clicked_row() {
    let (_dir, mut h) = browser();
    click(&mut h, "Bass 3", Modifiers::NONE);
    click(&mut h, "Lead 1", Modifiers::SHIFT);
    assert_results(&h, &["A-Mono", "D-Poly", "G-FM", "P-Piano", "S-Solo"]);
    assert!(selected(&h, "Bass 3") && selected(&h, "Keys 1") && selected(&h, "Lead 1"));
    assert!(!selected(&h, "Strings 1"));

    click(&mut h, "Keys 1", Modifiers::CTRL);
    assert_results(&h, &["A-Mono", "D-Poly", "G-FM", "S-Solo"]);
    click(&mut h, "Mono 1", Modifiers::SHIFT);
    assert_results(&h, &["A-Mono", "S-Solo"]);
    assert!(selected(&h, "Bass 3") && selected(&h, "Mono 1"));

    click(&mut h, "Lead 1", Modifiers::NONE);
    assert_results(&h, &["A-Mono"]);
    click(&mut h, "Strings 1", Modifiers::NONE);
    assert_results(&h, &["V-Strings"]);
    click(&mut h, "All Types", Modifiers::NONE);
    assert_results(&h, &["A-Mono", "D-Poly", "G-FM", "P-Piano", "S-Solo", "V-Strings"]);
}

#[test]
fn desktop_characters_toggle_and_type_highlights_return_after_navigation() {
    let (_dir, mut h) = browser();
    click(&mut h, "Bass 3", Modifiers::NONE);
    click(&mut h, "Analog 1", Modifiers::NONE);
    click(&mut h, "Digital 1", Modifiers::MAC_CMD);
    assert_results(&h, &["A-Mono", "D-Poly"]);
    assert!(selected(&h, "Analog 1") && selected(&h, "Digital 1"));

    h.state_mut().browse(BrowseAct::Kind(Kind::Sound));
    h.run_steps(2);
    assert!(h.state().browser.waiting());
    assert!(h.query_by_label("Analog 1").is_none());
    assert!(h.query_by_label("Add to Favorites").is_none());
    h.state_mut().browser.wait();
    h.run_steps(2);
    assert_results(&h, &["Deep Electric", "Deep Upright"]);
    click(&mut h, "Mono 2", Modifiers::NONE);
    click(&mut h, "Electric 1", Modifiers::NONE);
    assert!(selected(&h, "Bass 2") && selected(&h, "Mono 2") && selected(&h, "Electric 1"));
    assert_results(&h, &["Deep Electric"]);

    click(&mut h, "Instruments", Modifiers::NONE);
    assert_results(&h, &["A-Mono"]);
    assert!(selected(&h, "Analog 1"));
    click(&mut h, "All Characters", Modifiers::NONE);
    click(&mut h, "Sounds", Modifiers::NONE);
    assert_results(&h, &["Deep Electric"]);
    assert!(selected(&h, "Electric 1"));
}

#[test]
fn desktop_bank_controls_follow_product_and_context_capabilities() {
    let (_dir, mut h) = browser();
    assert!(h.query_by_value("All Banks").is_none());
    h.get_by_value("All libraries").click();
    h.run_steps(2);
    click(&mut h, "Synth", Modifiers::NONE);
    assert!(h.query_by_value("All Banks").is_some());
    assert!(h.query_by_value("All Sub-banks").is_none());

    h.get_by_value("All Banks").click();
    h.run_steps(2);
    click(&mut h, "Factory Bank", Modifiers::NONE);
    assert_results(&h, &["A-Mono", "D-Poly", "G-FM", "P-Piano", "S-Solo"]);
    assert!(h.query_by_value("All Sub-banks").is_some());
    h.get_by_value("All Sub-banks").click();
    h.run_steps(2);
    click(&mut h, "Mono Sub-bank", Modifiers::NONE);
    assert_results(&h, &["A-Mono"]);

    click(&mut h, "Sounds", Modifiers::NONE);
    assert!(h.query_by_value("Synth").is_some());
    assert!(h.query_by_value("All Banks").is_none());
    assert!(h.query_by_value("Factory Bank").is_none());
    assert_results(&h, &["Deep Electric", "Deep Upright"]);

    click(&mut h, "Instruments", Modifiers::NONE);
    assert!(h.query_by_value("Factory Bank").is_some());
    assert!(h.query_by_value("Mono Sub-bank").is_some());
    assert_results(&h, &["A-Mono"]);
    h.get_by_value("Factory Bank").click();
    h.run_steps(2);
    click(&mut h, "All Banks", Modifiers::NONE);
    assert!(h.query_by_value("All Banks").is_some());
    assert!(h.query_by_value("Mono Sub-bank").is_none());
    assert_results(&h, &["A-Mono", "D-Poly", "G-FM", "P-Piano", "S-Solo", "V-Strings"]);
}

#[test]
fn desktop_vendor_chooses_products_and_result_count_from_the_shared_projection() {
    let dir = tempfile::tempdir().unwrap();
    let index = dir.path().join("vendor.db3");
    let mut library = Library::new(None, &index).unwrap();
    for (name, vendor, product) in
        [("A preset", "Acme", "Acme Synth"), ("B preset", "Baker", "Baker Synth"), ("Hidden maker", "", "Unknown")]
    {
        library.add_entry(Item {
            kind: Kind::Instrument,
            name: name.into(),
            path: dir.path().join(name),
            vendor: vendor.into(),
            product: Some(product.into()),
            ..Default::default()
        });
    }
    drop(library);
    let mut app = App::default();
    app.browser.start(None, index, Vec::new());
    app.browser.open = true;
    app.browse(BrowseAct::Kind(Kind::Instrument));
    app.browser.wait();
    let mut h = Harness::builder().with_size(egui::vec2(460.0, 850.0)).build_ui_state(|ui, app: &mut App| panel(app, ui), app);
    assert_results(&h, &["A preset", "B preset", "Hidden maker"]);

    h.get_by_value("All Vendors").click();
    h.run_steps(2);
    click(&mut h, "Baker", Modifiers::NONE);
    assert!(h.query_by_value("Baker").is_some());
    assert!(h.query_by_label("1 results").is_some());
    assert_results(&h, &["B preset"]);

    let controller = h.state().browser.view();
    assert_eq!(controller.vendors[controller.vendor.unwrap()], "Baker");
    assert_eq!(controller.products, ["Baker Synth"]);
    assert_eq!(controller.results.len(), 1);
}
