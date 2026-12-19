use crate::{App, browser::BrowseAct};
use deckard_library::{Item, Kind, Library};
use std::path::Path;

fn fixture(path: &Path) -> App {
    let mut lib = Library::new(None, path).unwrap();
    for (kind, name, types) in [
        (Kind::Sound, "Sound bass", &["Bass", "Analog Bass"][..]),
        (Kind::Sound, "Sound drum", &["Drums", "Clap"]),
        (Kind::Loop, "Loop bass", &["Bass", "Analog Bass"]),
        (Kind::Loop, "Loop drum", &["Drums", "Clap"]),
    ] {
        lib.add_entry(Item {
            kind,
            name: name.into(),
            path: path.with_file_name(name),
            types: vec![types.iter().map(|s| s.to_string()).collect()],
            ..Default::default()
        });
    }
    drop(lib);
    let mut app = App::default();
    app.browser.start(None, path.to_path_buf(), vec![]);
    app.browser.wait();
    app
}

fn action(app: &mut App, act: BrowseAct) {
    app.browse(act);
    app.browser.wait();
}

fn names(app: &App) -> Vec<&str> {
    app.browser.results.items.iter().map(|item| item.name.as_str()).collect()
}

#[test]
fn a_later_type_choice_carries_over_the_destination_history() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = fixture(&dir.path().join("library.db3"));
    action(&mut app, BrowseAct::Kind(Kind::Loop));
    action(&mut app, BrowseAct::Types(vec!["Drums".into(), "Clap".into()]));
    assert_eq!(names(&app), ["Loop drum"]);
    action(&mut app, BrowseAct::Kind(Kind::Sound));
    action(&mut app, BrowseAct::Types(vec!["Bass".into(), "Analog Bass".into()]));
    assert_eq!(names(&app), ["Sound bass"]);
    action(&mut app, BrowseAct::Kind(Kind::Loop));
    assert_eq!(app.browser.query.types, ["Bass", "Analog Bass"]);
    assert_eq!(names(&app), ["Loop bass"]);
}

use crate::browser::FilterEdit;
use deckard_lua_host::state::BrowseCall;

fn choose_type(app: &mut App, parent: &[&str], key: &str, edit: FilterEdit) {
    action(app, BrowseAct::TypeKeys { parent: strings(parent), keys: vec![key.into()], edit });
}

fn choose_characters(app: &mut App, keys: &[&str], edit: FilterEdit) {
    action(app, BrowseAct::CharacterKeys { keys: strings(keys), edit });
}

fn strings(words: &[&str]) -> Vec<String> {
    words.iter().map(|word| (*word).to_owned()).collect()
}

fn add_row(
    library: &mut Library,
    dir: &Path,
    context: (Kind, bool),
    name: &str,
    product_and_bank: &[&str],
    types: &[&str],
    characters: &[&str],
) {
    library.add_entry(Item {
        name: name.into(),
        path: dir.join(name),
        kind: context.0,
        user: context.1,
        product: product_and_bank.first().map(|s| (*s).into()),
        bank: strings(product_and_bank),
        types: if types.is_empty() { Vec::new() } else { vec![strings(types)] },
        characters: strings(characters),
        ..Default::default()
    });
}

fn with_library(path: &Path) -> App {
    let mut app = App::default();
    app.browser.start(None, path.to_path_buf(), vec![]);
    app.browser.wait();
    app
}

#[test]
fn a_clear_from_the_other_tab_removes_the_child_but_keeps_its_parent() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = fixture(&dir.path().join("library.db3"));
    action(&mut app, BrowseAct::Kind(Kind::Sound));
    action(&mut app, BrowseAct::Types(strings(&["Bass", "Analog Bass"])));
    action(&mut app, BrowseAct::Kind(Kind::Loop));
    choose_type(&mut app, &["Bass"], "Analog Bass", FilterEdit::Remove);
    action(&mut app, BrowseAct::Kind(Kind::Sound));
    assert_eq!(app.browser.query.types, ["Bass"]);
    assert_eq!(names(&app), ["Sound bass"]);
}

#[test]
fn partial_character_carry_and_an_explicit_type_edit_have_different_lifetimes() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db3");
    let mut lib = Library::new(None, &path).unwrap();
    for (kind, name, ty, tags) in [
        (Kind::Instrument, "Analog Bass", &["Bass", "Synth"][..], &["Analog"][..]),
        (Kind::Instrument, "Digital Bass", &["Bass", "Synth"], &["Digital"]),
        (Kind::Instrument, "Digital Lead", &["Lead"], &["Digital"]),
        (Kind::Loop, "Digital Loop", &["Bass", "Synth"], &["Digital"]),
        (Kind::Loop, "Untagged Loop", &["Bass", "Synth"], &[]),
    ] {
        add_row(&mut lib, dir.path(), (kind, false), name, &[], ty, tags);
    }
    drop(lib);
    let mut app = with_library(&path);
    action(&mut app, BrowseAct::Kind(Kind::Instrument));
    action(&mut app, BrowseAct::Types(strings(&["Bass", "Synth"])));
    choose_characters(&mut app, &["Analog", "Digital"], FilterEdit::Replace);
    assert_eq!(names(&app), ["Analog Bass", "Digital Bass"]);
    action(&mut app, BrowseAct::Kind(Kind::Loop));
    assert_eq!(app.browser.query.characters, ["Digital"]);
    assert_eq!(names(&app), ["Digital Loop"]);
    action(&mut app, BrowseAct::Kind(Kind::Instrument));
    assert_eq!(app.browser.query.characters, ["Analog", "Digital"]);
    choose_type(&mut app, &[], "Lead", FilterEdit::Replace);
    assert_eq!(names(&app), ["Digital Lead"]);
    choose_type(&mut app, &[], "Bass", FilterEdit::Replace);
    assert_eq!(app.browser.query.types, ["Bass", "Synth"]);
    assert_eq!(app.browser.query.characters, ["Digital"]);
    assert_eq!(names(&app), ["Digital Bass"]);
}

#[test]
fn a_type_edit_on_another_tab_preserves_choices_that_were_already_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db3");
    let mut lib = Library::new(None, &path).unwrap();
    add_row(
        &mut lib,
        dir.path(),
        (Kind::Instrument, false),
        "Analog Bass",
        &["MASSIVE", "Massive Factory"],
        &["Bass", "Synth"],
        &["Analog"],
    );
    add_row(&mut lib, dir.path(), (Kind::Instrument, false), "Digital Bass", &["MASSIVE", "Massive Factory"], &["Bass"], &["Digital"]);
    add_row(&mut lib, dir.path(), (Kind::Effect, false), "Delay", &[], &["Delay"], &["Guitar"]);
    drop(lib);
    let mut app = with_library(&path);
    action(&mut app, BrowseAct::Kind(Kind::Instrument));
    action(&mut app, BrowseAct::Product(Some("MASSIVE".into())));
    action(&mut app, BrowseAct::Bank(0, Some("Massive Factory".into())));
    action(&mut app, BrowseAct::Types(strings(&["Bass", "Synth"])));
    choose_characters(&mut app, &["Analog"], FilterEdit::Replace);
    action(&mut app, BrowseAct::Kind(Kind::Effect));
    assert!(app.browser.query.product.is_none());
    assert!(app.browser.query.characters.is_empty());
    assert!(app.browser.view().banks[0].0.is_empty());
    choose_type(&mut app, &[], "Delay", FilterEdit::Replace);
    action(&mut app, BrowseAct::Kind(Kind::Instrument));
    assert_eq!(app.browser.query.product.as_deref(), Some("MASSIVE"));
    assert_eq!(app.browser.query.browser_bank, ["Massive Factory"]);
    assert!(app.browser.query.types.is_empty());
    assert_eq!(app.browser.query.characters, ["Analog"]);
    assert_eq!(names(&app), ["Analog Bass"]);
}

#[test]
fn third_type_knob_and_bank_clear_share_the_navigation_session() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db3");
    let mut lib = Library::new(None, &path).unwrap();
    for (kind, name, bank, types) in [
        (Kind::Sound, "Electric", "Maschine 2.0 Library", &["Instruments", "Bass", "Electric"][..]),
        (Kind::Sound, "Acoustic", "Maschine 2.0 Library", &["Instruments", "Bass", "Acoustic"]),
        (Kind::Sound, "Keys", "Another Bank", &["Keys"]),
        (Kind::Loop, "Conga", "Maschine 2.0 Library", &["Percussion"]),
        (Kind::Loop, "Studio", "Another Bank", &["Percussion"]),
    ] {
        add_row(&mut lib, dir.path(), (kind, false), name, &["Maschine", bank], types, &[]);
    }
    drop(lib);
    let mut app = with_library(&path);
    action(&mut app, BrowseAct::Kind(Kind::Sound));
    action(&mut app, BrowseAct::Product(Some("Maschine".into())));
    action(&mut app, BrowseAct::Bank(0, Some("Maschine 2.0 Library".into())));
    action(&mut app, BrowseAct::Types(strings(&["Instruments", "Bass"])));
    assert_eq!(app.browser.view().attributes[2].0, ["Acoustic", "Electric"]);
    let turn = app.browser.from_controller(BrowseCall::Attribute(2, Some(1))).unwrap();
    action(&mut app, turn);
    assert_eq!(names(&app), ["Electric"]);
    action(&mut app, BrowseAct::Kind(Kind::Loop));
    assert!(app.browser.query.types.is_empty());
    assert_eq!(names(&app), ["Conga"]);
    action(&mut app, BrowseAct::Kind(Kind::Sound));
    assert_eq!(app.browser.query.types, ["Instruments", "Bass", "Electric"]);
    action(&mut app, BrowseAct::Kind(Kind::Loop));
    let clear = app.browser.from_controller(BrowseCall::Bank(0, None)).unwrap();
    action(&mut app, clear);
    assert_eq!(names(&app), ["Conga", "Studio"]);
    action(&mut app, BrowseAct::Kind(Kind::Sound));
    assert!(app.browser.query.browser_bank.is_empty());
    assert_eq!(app.browser.query.types, ["Instruments", "Bass", "Electric"]);
    assert_eq!(names(&app), ["Electric"]);
    choose_type(&mut app, &["Instruments"], "Bass", FilterEdit::Remove);
    choose_type(&mut app, &["Instruments"], "Bass", FilterEdit::Replace);
    assert_eq!(app.browser.query.types, ["Instruments", "Bass"]);
    assert_eq!(names(&app), ["Acoustic", "Electric"]);
}

#[test]
fn all_navigation_routes_project_the_same_session_independently_of_order() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db3");
    let mut lib = Library::new(None, &path).unwrap();
    let contexts: Vec<_> = [false, true].into_iter().flat_map(|user| Kind::ALL.map(|kind| (kind, user))).collect();
    let offers_bass = |(kind, user): (Kind, bool)| !user || matches!(kind, Kind::OneShot | Kind::Loop);
    for context in contexts.iter().copied() {
        let title = format!("{:?} {}", context.0, context.1);
        if offers_bass(context) {
            add_row(&mut lib, dir.path(), context, &format!("{title} Bass"), &[], &["Bass", "Analog Bass"], &[]);
        }
        add_row(&mut lib, dir.path(), context, &format!("{title} Drum"), &[], &["Drums"], &[]);
    }
    drop(lib);
    let mut app = with_library(&path);
    action(&mut app, BrowseAct::Types(strings(&["Bass", "Analog Bass"])));
    let go = |app: &mut App, (kind, user), side_first| {
        let tab = BrowseAct::Kind(kind);
        let side = BrowseAct::User(user);
        for step in if side_first { [side, tab] } else { [tab, side] } {
            app.browse(step);
        }
        app.browser.wait();
        if offers_bass((kind, user)) {
            assert_eq!(app.browser.query.types, ["Bass", "Analog Bass"], "{kind:?} {user}");
        } else {
            assert!(app.browser.query.types.is_empty(), "{kind:?} {user}");
        }
        let name = format!("{kind:?} {user} {}", if offers_bass((kind, user)) { "Bass" } else { "Drum" });
        assert_eq!(names(app), [name.as_str()]);
    };
    let mut routes = 0;
    for from in contexts.iter().copied() {
        for to in contexts.iter().copied().filter(|to| *to != from) {
            go(&mut app, from, false);
            go(&mut app, to, false);
            routes += 1;
            if from.0 != to.0 && from.1 != to.1 {
                go(&mut app, from, true);
                go(&mut app, to, true);
                routes += 1;
            }
            go(&mut app, from, false);
        }
    }
    assert_eq!(routes, 266);
}

#[test]
fn edits_queued_before_navigation_are_kept_and_stale_knob_indices_are_ignored() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = fixture(&dir.path().join("library.db3"));
    action(&mut app, BrowseAct::Kind(Kind::Sound));
    app.browse(BrowseAct::TypeKeys { parent: Vec::new(), keys: strings(&["Bass"]), edit: FilterEdit::Replace });
    app.browse(BrowseAct::TypeKeys { parent: strings(&["Bass"]), keys: strings(&["Analog Bass"]), edit: FilterEdit::Replace });
    app.browse(BrowseAct::Kind(Kind::Loop));
    assert!(app.browser.from_controller(BrowseCall::Attribute(0, Some(0))).is_none());
    app.browser.wait();
    assert_eq!(names(&app), ["Loop bass"]);
    assert_eq!(app.browser.query.types, ["Bass", "Analog Bass"]);
    assert!(app.browser.from_controller(BrowseCall::Attribute(0, Some(200))).is_none());
}

#[test]
fn a_bank_keeps_its_owner_and_returns_after_a_catalog_refresh() {
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    let path = dir.join("library.db3");
    let mut lib = Library::new(None, &path).unwrap();
    let context = (Kind::Instrument, false);
    let factory_dir = dir.join("factory-source");
    add_row(&mut lib, &factory_dir, context, "Factory", &["MASSIVE", "Factory"], &[], &[]);
    add_row(&mut lib, dir, context, "Expansion", &["MASSIVE", "Expansion"], &[], &[]);
    add_row(&mut lib, dir, context, "Other", &["Another Synth", "Factory"], &[], &[]);
    drop(lib);
    let mut app = with_library(&path);
    action(&mut app, BrowseAct::Kind(Kind::Instrument));
    action(&mut app, BrowseAct::Product(Some("Massive".into())));
    action(&mut app, BrowseAct::Bank(0, Some("Factory".into())));
    action(&mut app, BrowseAct::Product(Some("Another Synth".into())));
    assert!(app.browser.query.browser_bank.is_empty());
    action(&mut app, BrowseAct::Product(Some("MASSIVE".into())));
    assert_eq!(names(&app), ["Factory"]);

    app.browser.forget(&factory_dir);
    app.browser.rescan(vec![]);
    let wait_for_scan = |app: &mut App| {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while app.browser.scanning || app.browser.waiting() {
            app.browser.poll();
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        // Request IDs belong to explicit queries. Wait for the worker reply that
        // followed the completed scan before making assertions.
        app.browser.refresh();
        app.browser.wait();
    };
    wait_for_scan(&mut app);
    assert!(app.browser.query.browser_bank.is_empty());
    assert_eq!(app.browser.view().banks[0], (strings(&["Expansion"]), None));
    assert_eq!(names(&app), ["Expansion"]);
    let mut lib = Library::new(None, &path).unwrap();
    add_row(&mut lib, &factory_dir, context, "Factory", &["MASSIVE", "Factory"], &[], &[]);
    app.browser.rescan(vec![]);
    wait_for_scan(&mut app);
    assert_eq!(app.browser.query.browser_bank, ["Factory"]);
    assert_eq!(names(&app), ["Factory"]);
    action(&mut app, BrowseAct::Product(None));
    action(&mut app, BrowseAct::Product(Some("MASSIVE".into())));
    assert!(app.browser.query.browser_bank.is_empty());
    assert_eq!(names(&app), ["Expansion", "Factory"]);
}

#[test]
fn session_choices_survive_project_and_browser_lifecycle_but_are_not_saved_to_disk() {
    let scratch = tempfile::tempdir().unwrap();
    let path = scratch.path().join("library.db3");
    let mut app = fixture(&path);
    action(&mut app, BrowseAct::Kind(Kind::Loop));
    action(&mut app, BrowseAct::Types(strings(&["Bass", "Analog Bass"])));
    let item = app.browser.results.items[0].clone();
    app.browser.remember_item(&item);
    action(&mut app, BrowseAct::Toggle);
    action(&mut app, BrowseAct::Tab(crate::browser::Tab::Files));
    action(&mut app, BrowseAct::Toggle);
    app.new_project();
    assert!(app.doc.is_some());
    let project = scratch.path().join("Other Project.mxprj");
    deckard_doc::Document::new_project().unwrap().save_as(&project).unwrap();
    app.open(&project);
    assert!(app.error.is_none());
    action(&mut app, BrowseAct::Tab(crate::browser::Tab::Library));
    assert_eq!(names(&app), ["Loop bass"]);
    drop(app);

    let mut reopened = with_library(&path);
    action(&mut reopened, BrowseAct::Kind(Kind::Loop));
    assert!(reopened.browser.query.types.is_empty());
    assert_eq!(names(&reopened), ["Loop bass", "Loop drum"]);
    reopened.browser.locate_item(Kind::Loop, "Loop bass".into());
    reopened.browser.wait();
    assert_eq!(reopened.browser.query.types, ["Bass", "Analog Bass"]);
    assert_eq!(reopened.browser.selected_item().unwrap().name, "Loop bass");
}

#[test]
fn recalled_search_preserves_multiple_type_branches_and_any_selected_character() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db3");
    let mut lib = Library::new(None, &path).unwrap();
    for (name, ty, character) in [("Analog Bass", "Bass", "Analog"), ("Digital Lead", "Lead", "Digital"), ("Gritty Lead", "Lead", "Gritty")]
    {
        add_row(&mut lib, dir.path(), (Kind::Instrument, false), name, &[], &[ty], &[character]);
    }
    drop(lib);
    let mut app = with_library(&path);
    action(&mut app, BrowseAct::Kind(Kind::Instrument));
    choose_type(&mut app, &[], "Bass", FilterEdit::Replace);
    choose_type(&mut app, &[], "Lead", FilterEdit::Add);
    choose_characters(&mut app, &["Analog", "Digital"], FilterEdit::Replace);
    let item = app.browser.results.items[1].clone();
    app.browser.remember_item(&item);
    drop(app);
    let mut reopened = with_library(&path);
    reopened.browser.locate_item(Kind::Instrument, "Digital Lead".into());
    reopened.browser.wait();
    assert_eq!(reopened.browser.query.characters, ["Analog", "Digital"]);
    assert_eq!(reopened.browser.view().attribute_selected[0], [0, 1]);
    assert_eq!(names(&reopened), ["Analog Bass", "Digital Lead"]);
    assert_eq!(reopened.browser.selected_item().unwrap().name, "Digital Lead");
}

#[test]
fn a_clear_from_an_old_product_row_cannot_clear_the_new_product_bank() {
    let scratch = tempfile::tempdir().unwrap();
    let dir = scratch.path();
    let path = dir.join("library.db3");
    let mut lib = Library::new(None, &path).unwrap();
    for (name, product, bank) in [("One A", "One", "Factory"), ("Two A", "Two", "Factory"), ("Two B", "Two", "Expansion")] {
        add_row(&mut lib, dir, (Kind::Instrument, false), name, &[product, bank], &[], &[]);
    }
    drop(lib);
    let mut app = with_library(&path);
    action(&mut app, BrowseAct::Kind(Kind::Instrument));
    action(&mut app, BrowseAct::Product(Some("Two".into())));
    action(&mut app, BrowseAct::Bank(0, Some("Factory".into())));
    action(&mut app, BrowseAct::Product(Some("One".into())));
    let clear = app.browser.from_controller(BrowseCall::Bank(0, None)).unwrap();
    app.browse(BrowseAct::Product(Some("Two".into())));
    app.browse(clear);
    app.browser.wait();
    assert_eq!(names(&app), ["Two A"]);
    assert_eq!(app.browser.query.browser_bank, ["Factory"]);
}

#[test]
fn tagged_surface_events_resolve_the_displayed_revision() {
    use deckard_surface::{Action, Browse};
    let dir = tempfile::tempdir().unwrap();
    let mut app = fixture(&dir.path().join("library.db3"));
    action(&mut app, BrowseAct::Kind(Kind::Sound));
    let old = app.browser.view().filter_revision;
    action(&mut app, BrowseAct::Kind(Kind::Loop));
    app.surface_act(Action::BrowseAt(Browse::Attribute(0, Some(0)), old));
    app.browser.wait();
    assert_eq!(names(&app), ["Loop bass", "Loop drum"]);
    let live = app.browser.view().filter_revision;
    app.surface_act(Action::BrowseAt(Browse::Attribute(0, Some(0)), live));
    app.surface_act(Action::BrowseAt(Browse::Attribute(0, Some(1)), live));
    app.browser.wait();
    assert_eq!(names(&app), ["Loop drum"]);
}

#[test]
fn desktop_and_worker_projection_share_the_published_result_rows() {
    use deckard_library::Query;
    let tmp = tempfile::tempdir().unwrap();
    let mut browser = crate::browser::Browser::default();
    browser.start(Some(deckard_library::testing::fixture(tmp.path())), tmp.path().join("catalog.db"), Vec::new());
    browser.set_query(Query { kind: Kind::Loop, ..Default::default() });
    browser.wait();
    let projection = browser.projection.as_ref().unwrap();
    assert!(!projection.results.items.is_empty());
    assert!(std::sync::Arc::ptr_eq(&browser.results, &projection.results), "publication copied the worker's rows");
}

#[test]
fn edit_validation_reuses_only_the_matching_generation_selection_and_scope() {
    use crate::browser_filters::{BrowserFilters, CatalogSnapshot, FilterChange, context};
    use deckard_library::Query;
    use std::sync::Arc;
    let tmp = tempfile::tempdir().unwrap();
    let mut lib = Library::new(None, &tmp.path().join("catalog.db")).unwrap();
    let q = Query { kind: Kind::Loop, ..Default::default() };
    let get = |lib: &mut Library| CatalogSnapshot {
        generation: lib.browser_generation(),
        context: context(&q),
        catalog: lib.browser_snapshot(context(&q)),
        error: None,
    };
    add_row(&mut lib, tmp.path(), (Kind::Loop, false), "A loop", &["A"], &[], &[]);
    add_row(&mut lib, tmp.path(), (Kind::Loop, false), "B loop", &["B"], &[], &[]);
    let catalog = get(&mut lib);
    let mut filters = BrowserFilters::default();
    let all = filters.project(&catalog, &q);
    let stale = || FilterChange::Type(vec!["missing parent".into()], vec![], FilterEdit::Clear);
    let stale_answer = filters.apply(&catalog, &q, stale());
    assert!(Arc::ptr_eq(&stale_answer.results, &all.results));
    let a = filters.apply(&catalog, &q, FilterChange::Product(Some("A".into())));
    assert_eq!(a.results.items.len(), 1);
    let display = crate::browser_filters::labels(&q, &a);
    assert!(Arc::ptr_eq(&filters.apply(&catalog, &display, stale()).results, &a.results));
    let hidden = Query { text: "B loop".into(), ..display.clone() };
    assert!(filters.apply(&catalog, &hidden, stale()).results.items.is_empty());
    let scope = Query { products: vec!["B".into()], ..q.clone() };
    assert_eq!(filters.apply(&catalog, &scope, stale()).results.items[0].name, "B loop");
    lib.forget(tmp.path());
    assert!(filters.apply(&get(&mut lib), &q, stale()).results.items.is_empty());
}

#[test]
fn vendor_choices_are_remembered_per_context_and_use_revision_bound_surface_actions() {
    use deckard_surface::{Action, Browse};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vendor.db3");
    let mut lib = Library::new(None, &path).unwrap();
    let kinds = [Kind::Instrument, Kind::Effect, Kind::Loop, Kind::OneShot];
    for kind in kinds.into_iter().chain([Kind::Project, Kind::Group, Kind::Sound]) {
        for user in [false, true] {
            for vendor in ["Acme", "Baker"] {
                let name = format!("{kind:?} {user} {vendor}");
                lib.add_entry(Item {
                    path: dir.path().join(&name),
                    name,
                    kind,
                    user,
                    vendor: vendor.into(),
                    product: Some(format!("{vendor} Product")),
                    ..Default::default()
                });
            }
        }
    }
    drop(lib);
    let mut app = with_library(&path);
    for kind in kinds {
        action(&mut app, BrowseAct::Kind(kind));
        for user in [false, true] {
            let previous_revision = app.browser.view().filter_revision;
            action(&mut app, BrowseAct::User(user));
            let view = app.browser.view();
            assert_eq!(view.vendors, ["Acme", "Baker"]);
            if view.filter_revision != previous_revision {
                app.surface_act(Action::BrowseAt(Browse::Vendor(Some(0)), previous_revision));
                assert!(!app.browser.waiting());
                assert_eq!(app.browser.view().vendor, None);
            }
            let chosen = usize::from(user);
            let vendor = ["Acme", "Baker"][chosen];
            app.surface_act(Action::BrowseAt(Browse::Vendor(Some(chosen)), view.filter_revision));
            app.browser.wait();
            assert_eq!(app.browser.view().vendor, Some(chosen));
            assert_eq!(app.browser.view().products, [format!("{vendor} Product")]);
            assert_eq!(names(&app), [format!("{kind:?} {user} {vendor}")]);
        }
    }
    for kind in [Kind::Project, Kind::Group, Kind::Sound] {
        action(&mut app, BrowseAct::Kind(kind));
        assert!(app.browser.view().vendors.is_empty());
        assert!(app.browser.from_controller(BrowseCall::Vendor(None)).is_none());
        assert_eq!(names(&app).len(), 2);
    }
    action(&mut app, BrowseAct::Kind(Kind::Instrument));
    assert_eq!(names(&app), ["Instrument true Baker"]);
    action(&mut app, BrowseAct::User(false));
    assert_eq!(names(&app), ["Instrument false Acme"]);
    let revision = app.browser.view().filter_revision;
    app.surface_act(Action::BrowseAt(Browse::Vendor(None), revision));
    app.browser.wait();
    assert_eq!(names(&app), ["Instrument false Acme", "Instrument false Baker"]);
}

#[test]
fn quick_browse_recovers_after_the_library_write_lock_times_out() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("library.db3");
    let mut lib = Library::new(None, &path).unwrap();
    for (name, vendor, character) in
        [("Analog preset", "Acme", "Analog"), ("Digital preset", "Acme", "Digital"), ("Other preset", "Other", "Analog")]
    {
        lib.add_entry(Item {
            kind: Kind::Instrument,
            path: dir.path().join(name),
            name: name.into(),
            vendor: vendor.into(),
            characters: vec![character.into()],
            ..Default::default()
        });
    }
    lib.prepare_browser_catalogs().unwrap();
    drop(lib);
    let mut app = with_library(&path);
    action(&mut app, BrowseAct::Kind(Kind::Instrument));
    action(&mut app, BrowseAct::VendorKey(Some("acme".into())));
    choose_characters(&mut app, &["Analog"], FilterEdit::Replace);
    assert_eq!(names(&app), ["Analog preset"]);
    app.browser.remember_item(&app.browser.results.items[0].clone());
    drop(app);

    let mut writer = rusqlite::Connection::open(&path).unwrap();
    let lock = writer.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate).unwrap();
    let mut reopened = App::default();
    reopened.browser.start_with_initial_busy_timeout(None, path.clone(), vec![], Some(std::time::Duration::ZERO));
    reopened.browser.wait();
    assert!(!reopened.browser.waiting(), "the failed open should answer the initial request");
    let error = reopened.browser.error.as_deref().expect("expected the initial open to report the writer lock");
    assert!(error.contains("database is locked"), "unexpected open error: {error}");
    lock.commit().unwrap();

    reopened.browser.locate_item(Kind::Instrument, "Analog preset".into());
    reopened.browser.wait();
    assert!(reopened.browser.error.is_none(), "Quick Browse should reopen the library: {:?}", reopened.browser.error);
    assert_eq!(reopened.browser.query.characters, ["Analog"]);
    assert_eq!(names(&reopened), ["Analog preset"]);
    assert_eq!(reopened.browser.view().vendor, Some(0));
    assert_eq!(reopened.browser.selected_item().unwrap().name, "Analog preset");
}

#[test]
fn quick_browse_recalls_vendor_keys_and_keeps_old_searches_readable() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("vendor.db3");
    let mut lib = Library::new(None, &path).unwrap();
    for (name, vendor) in [("A preset", "Native Instruments GmbH"), ("B preset", "Acme"), ("C preset", "")] {
        lib.add_entry(Item {
            kind: Kind::Instrument,
            path: dir.path().join(name),
            name: name.into(),
            vendor: vendor.into(),
            ..Default::default()
        });
    }
    drop(lib);
    let mut app = with_library(&path);
    action(&mut app, BrowseAct::Kind(Kind::Instrument));
    action(&mut app, BrowseAct::VendorKey(Some("native instruments".into())));
    app.browser.remember_item(&app.browser.results.items[0].clone());
    drop(app);
    let search_file = dir.path().join("quick_browse.json");
    let mut records: Vec<serde_json::Value> = serde_json::from_slice(&std::fs::read(&search_file).unwrap()).unwrap();
    assert_eq!(records[0]["filters"]["vendor"], "native instruments");
    records.extend([
        serde_json::json!({"name": "b preset", "query": {"kind": 3}, "filters": {"bank": [], "types": [], "characters": []}}),
        serde_json::json!({"name": "c preset", "query": {"kind": 3, "text": "C preset"}}),
    ]);
    std::fs::write(&search_file, serde_json::to_vec(&records).unwrap()).unwrap();

    let mut reopened = with_library(&path);
    reopened.browser.locate_item(Kind::Instrument, "A preset".into());
    reopened.browser.wait();
    assert_eq!(reopened.browser.view().vendor, Some(1));
    assert_eq!(names(&reopened), ["A preset"]);
    reopened.browser.locate_item(Kind::Instrument, "B preset".into());
    reopened.browser.wait();
    assert_eq!(reopened.browser.view().vendor, None);
    assert_eq!(names(&reopened), ["A preset", "B preset", "C preset"]);
    reopened.browser.locate_item(Kind::Instrument, "C preset".into());
    reopened.browser.wait();
    assert_eq!(names(&reopened), ["C preset"]);

    records[0]["filters"]["vendor"] = serde_json::json!(" NATIVE INSTRUMENTS GmbH ");
    std::fs::write(&search_file, serde_json::to_vec(&records).unwrap()).unwrap();
    let mut reopened = with_library(&path);
    reopened.browser.locate_item(Kind::Instrument, "A preset".into());
    reopened.browser.wait();
    assert_eq!(reopened.browser.view().vendor, Some(1));
    assert_eq!(names(&reopened), ["A preset"]);

    records[0]["query"]["vendor"] = serde_json::json!(" NATIVE INSTRUMENTS GmbH ");
    for filters in [serde_json::Value::Null, serde_json::json!({"bank": [], "types": [], "characters": []})] {
        records[0]["filters"] = filters;
        std::fs::write(&search_file, serde_json::to_vec(&records).unwrap()).unwrap();
        let mut reopened = with_library(&path);
        reopened.browser.locate_item(Kind::Instrument, "A preset".into());
        reopened.browser.wait();
        assert_eq!(reopened.browser.view().vendor, Some(1));
        action(&mut reopened, BrowseAct::VendorKey(None));
        assert_eq!(names(&reopened), ["A preset", "B preset", "C preset"]);
    }
}
