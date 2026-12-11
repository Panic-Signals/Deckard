//! [`super::PageSource`]: the rig's knob pages read the same from a hosted plug-in's
//! controller (not holding the instance) as from the instance.

use super::PageSource;
use deckard_plugins::ParamInfo;

/// A hosted plug-in's controller, as [`deckard_plugins::Params`] answers: its
/// parameters, no pages of its own, not native.
struct Controller(Vec<ParamInfo>);

impl PageSource for Controller {
    fn pages(&self) -> Vec<(String, Vec<(u32, String)>)> {
        Vec::new()
    }
    fn parameter_list(&self, _automatable: bool) -> Vec<ParamInfo> {
        self.0.clone()
    }
    fn is_native(&self) -> bool {
        false
    }
    fn param_text(&self, _id: u32, v: f64) -> String {
        format!("{v}")
    }
}

fn param(id: u32, title: &str) -> ParamInfo {
    ParamInfo { id, title: title.into(), short: String::new(), units: String::new(), steps: 4, default: 0., centred: false }
}

fn knob_ids(page: &crate::ViewPage) -> Vec<Option<u32>> {
    page.knobs.iter().map(|k| k.as_ref().map(|(i, ..)| i.id)).collect()
}

/// With nothing saved, a controller's parameters fill pages of eight in its order, and
/// a stepped parameter of a hosted plug-in lists no choices (as the instance's view).
#[test]
fn a_controller_fills_automatic_pages() {
    let c = Controller((0..20).map(|i| param(100 + i, &format!("P{i}"))).collect());
    let pages = crate::view_pages(&c, &[], None);
    assert_eq!(pages.len(), 3);
    assert_eq!(knob_ids(&pages[0]), (100..108).map(Some).collect::<Vec<_>>());
    assert_eq!(knob_ids(&pages[2]), (116..120).map(Some).collect::<Vec<_>>());
    assert!(pages.iter().flat_map(|p| &p.choices).all(Vec::is_empty));
}

/// Saved pages find their knobs in the controller's list by id, with the saved names.
#[test]
fn a_controller_shows_the_saved_pages() {
    let c = Controller(vec![param(7, "Cutoff"), param(9, "Resonance"), param(11, "Drive")]);
    let saved = [deckard_model::PluginPage {
        name: "Filter".into(),
        params: vec![
            deckard_model::PluginKnob { id: 9, name: "Res".into(), section: String::new() },
            deckard_model::PluginKnob { id: u32::MAX, name: String::new(), section: String::new() },
            deckard_model::PluginKnob { id: 7, name: String::new(), section: String::new() },
        ],
    }];
    let pages = crate::view_pages(&c, &saved, None);
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].name, "Filter");
    assert_eq!(&knob_ids(&pages[0])[..3], &[Some(9), None, Some(7)]);
    let labels: Vec<_> = pages[0].knobs.iter().flatten().map(|(_, label, _)| label.as_str()).collect();
    assert_eq!(labels, ["Res", "Cutoff"]);
}

/// The instance answers through the trait as it does itself: a DECKARD plug-in's own
/// pages and its choices.
#[test]
fn an_instance_reads_its_own_pages_through_the_trait() {
    let p = deckard_plugins::native::CLASSES
        .iter()
        .map(|class| {
            let id = deckard_plugins::state::PluginId::parse(&class.plugin_id(), class.name).unwrap();
            deckard_plugins::Plugin::native(class, id, class.name, 48_000.0)
        })
        .find(|p| !p.pages().is_empty())
        .expect("a DECKARD plug-in with pages of its own");
    assert_eq!(PageSource::pages(&p), p.pages());
    assert_eq!(PageSource::parameter_list(&p, false).len(), p.parameter_list(false).len());
    let pages = crate::view_pages(&p, &[], None);
    assert!(!pages.is_empty() && pages.iter().all(|pg| pg.own));
}

/// Focusing a hosted plug-in reads its pages while the audio thread holds the instance
/// (as it does through every block it renders): they come from its controller. Read
/// under the lock, a big plug-in's would make the audio thread skip it.
#[test]
fn a_hosted_plugins_pages_are_read_while_the_audio_thread_holds_it() {
    let candidates = [r"C:\Program Files\Common Files\VST3\ValhallaSupermassive.vst3", r"C:\Program Files\Common Files\VST3\Raum.vst3"];
    let Some(path) = candidates.iter().map(std::path::Path::new).find(|p| p.exists()) else {
        return;
    };
    let Ok(module) = deckard_plugins::module::Module::load(path).map(std::sync::Arc::new) else { return };
    let Some(info) = module.classes.iter().find(|c| c.category == "Audio Module Class") else { return };
    let id = deckard_plugins::state::PluginId {
        vendor: String::new(),
        format: deckard_plugins::state::Format::Vst3,
        kind: "FX".into(),
        cid: info.cid,
    };
    let Ok(plugin) = deckard_plugins::Plugin::new(&module, id, &info.name, 48_000.0) else { return };
    let shared = plugin.shared();
    let app = crate::App::default();
    let _audio = shared.park(deckard_plugins::Why::Test);
    let pages = app.instance_pages(&shared, &info.name, &[], true).expect("read without the instance");
    assert!(!pages.is_empty() && pages[0].knobs.iter().any(Option::is_some));
}
