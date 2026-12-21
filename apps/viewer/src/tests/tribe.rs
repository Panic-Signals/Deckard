//! Tribe in the app: the "+" menu offers it, its pages and a Side-Chain Input page show,
//! a chosen source reaches the instrument slot, and it has its pictures.

use crate::layout::ChainTab;
use deckard_doc::Chain;
use deckard_lua_host::state::ControlRequest as R;

fn tribe() -> &'static deckard_plugins::native::Class {
    deckard_plugins::native::CLASSES.iter().copied().find(|c| c.name == "Tribe").expect("Tribe is registered")
}

/// A new project with Tribe in the first sound's first slot, focused, and an effect on
/// the group's second sound so the sound is offered as a source.
fn app_with_tribe() -> crate::App {
    let mut app = crate::App::default();
    app.new_project();
    (app.group, app.sound, app.chain_tab, app.channel) = (0, 0, ChainTab::Sound, false);
    app.add_slot(crate::layout::AddWhat::Plugin(crate::layout::native_entry(tribe())));
    app.doc.as_ref().unwrap().borrow_mut().add_slot(0, 1, 0, &deckard_doc::NewModule::Effect("Compressor")).unwrap();
    app.slot = Some(0);
    app.plugin_page = 0;
    app.update_slot_view();
    app
}

#[test]
fn tribe_is_added_from_the_menu() {
    use egui_kittest::kittest::Queryable;
    let mut h = crate::tests::blank_harness(false);
    h.state_mut().chain_tab = ChainTab::Sound;
    h.run_steps(3);
    h.get_by_label("Add plug-in").click();
    h.run_steps(2);
    h.get_by_label("Internal ⏵").click();
    h.run_steps(2);
    crate::tests::click_in_menu(&mut h, "Tribe");
    h.run_steps(3);
    let doc = h.state().doc.clone().unwrap();
    let d = doc.borrow();
    let slot = &d.project().groups[0].sounds[0].slots[0];
    assert_eq!(slot.module, "PluginHost", "{}", h.state().status);
    assert_eq!(slot.name, "Tribe");
    assert!(slot.plugin.is_some(), "a hosted plug-in: {slot:?}");
}

#[test]
fn tribe_shows_its_pages_and_a_side_chain_page() {
    let mut app = app_with_tribe();
    let c = app.control_snapshot([false; 8]);
    assert_eq!(c.pages, ["Voice", "Tone", "Delay", "Side-Chain Effects", "Side-Chain Input"]);
    for _ in 0..4 {
        app.control_request(R::Page(true));
    }
    let c = app.control_snapshot([false; 8]);
    assert_eq!(c.page, 4, "RIGHT reaches the side-chain page");
    let knob0 = c.knobs[0].as_ref().expect("a first knob");
    assert_eq!(knob0.name, "SOURCE");
    let p = app.doc.as_ref().unwrap().borrow().project().clone();
    let (choices, sets, _) = crate::layout::channel::sidechain_choices(&p, Chain::Sound(0, 0), 0).expect("the sound offers choices");
    assert_eq!(choices.len(), sets.len());
    assert_eq!(choices[0], "None");
    assert!(choices.iter().any(|n| n.contains("S2")), "the group's other sound is offered: {choices:?}");
    assert!(!choices.iter().any(|n| n.contains("S1 ")), "not Tribe's own sound: {choices:?}");
}

#[test]
fn choosing_a_source_routes_it_to_the_instrument_slot() {
    let mut app = app_with_tribe();
    let doc = app.doc.clone().unwrap();
    let g = 0;
    for _ in 0..4 {
        app.control_request(R::Page(true));
    }
    for _ in 0..8 {
        app.control_request(R::Turn { pos: 0, inc: 0.2, fine: false });
        if !doc.borrow().project().groups[0].sounds[0].channel.sidechain.is_empty() {
            break;
        }
    }
    let sc = doc.borrow().project().groups[0].sounds[0].channel.sidechain.clone();
    assert!(!sc.is_empty(), "turning SOURCE chooses a source");
    assert_eq!(sc[0].0, 0, "for the instrument slot: {sc:?}");
    // Pick sound 2 outright, as the page's list does.
    let p = doc.borrow().project().clone();
    let (_, sets, _) = crate::layout::channel::sidechain_choices(&p, Chain::Sound(0, 0), 0).unwrap();
    let pick = sets
        .into_iter()
        .find(|s| matches!(s, crate::layout::channel::RouteSet::SideChain(_, _, Some(deckard_model::ScSource::Sound(_, 1)))));
    app.set_route(pick.expect("sound 2 is offered"));
    let sc = doc.borrow().project().groups[0].sounds[0].channel.sidechain.clone();
    assert_eq!(sc, [(0, deckard_model::ScSource::Sound(g, 1))], "{}", app.status);
}

#[test]
fn tribe_has_pictures() {
    assert!(crate::plugin_pictures::has("tribe"));
}

/// Mod Depth and Pan fill from the centre of the knob; a one-way knob like Decay doesn't.
#[test]
fn the_two_sided_knobs_are_centred() {
    let app = app_with_tribe();
    let view = app.plugin_views.get(&(Chain::Sound(0, 0), 0)).expect("Tribe's pages are shown");
    let centred =
        |title: &str| view.pages.iter().flat_map(|pg| pg.knobs.iter().flatten()).find(|(info, ..)| info.title == title).unwrap().0.centred;
    assert!(centred("Mod Depth") && centred("Pan"));
    assert!(!centred("Decay") && !centred("Pitch"));
}
