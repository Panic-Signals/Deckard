//! Group LOAD acknowledges immediately; parsing/edit preparation does not own the UI thread.
use super::*;
use crate::browser::BrowseAct;
use deckard_doc::{Chain, FileItem};
use deckard_library::Item;
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub(super) fn native_preset(
    item: &Item,
    installed: &[deckard_plugins::scan::Entry],
    host: &mut deckard_plugins::Host,
) -> Option<Result<deckard_plugins::nks::Resolved, String>> {
    let effect = item.kind == deckard_library::Kind::Effect;
    if effect && item.path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("nifx")) {
        return Some(deckard_plugins::nks::nifx_factory_preset(
            &item.path,
            item.product.as_deref().unwrap_or("Unknown product"),
            installed,
            host,
        ));
    }
    if let Some(snapshot) = &item.reaktor_snapshot {
        return Some(deckard_plugins::nks::reaktor_factory_snapshot(&item.path, snapshot, effect, installed));
    }
    deckard_plugins::nks::native_preset_file(&item.path, item.uuid.as_deref(), effect, installed)
}

pub(crate) struct PreparedGroup {
    edit: deckard_doc::PreparedEdit,
    source_info: Option<mxprj::sound_info::SoundInfo>,
    samples: deckard_engine::PreloadedSamples,
    natives: Vec<(deckard_plugins::Slot, deckard_model::PluginRef, deckard_plugins::Shared)>,
}

pub(super) fn editable_preset_info(item: &Item, bytes: &[u8]) -> Option<mxprj::sound_info::SoundInfo> {
    if !item.user || std::fs::metadata(&item.path).ok()?.permissions().readonly() {
        return None;
    }
    let mut info = if is_nks(&item.path) {
        let nisi = deckard_plugins::nks::parse(bytes).ok()?.info;
        let mut info = mxprj::sound_info::SoundInfo::default();
        (info.name, info.author, info.bank) = (nisi.name, nisi.author, nisi.bankchain);
        info.set_tags(&nisi.types, &nisi.characters);
        info
    } else {
        mxprj::Project::parse(bytes).ok()?.sound_info().unwrap_or_default()
    };
    if info.name.is_empty() {
        info.name = item.name.clone();
    }
    Some(info)
}

fn is_nks(path: &std::path::Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("nksf") || e.eq_ignore_ascii_case("nksfx"))
}

impl App {
    pub(super) fn load_reaktor_rack(&mut self, item: &Item, chain: Chain) -> Result<(), String> {
        let resolved = native_preset(item, &self.catalog.entries, &mut self.samples.plugins);
        self.finish_reaktor_rack(item, chain, resolved)
    }

    pub(super) fn finish_reaktor_rack(
        &mut self,
        item: &Item,
        chain: Chain,
        resolved: Option<Result<deckard_plugins::nks::Resolved, String>>,
    ) -> Result<(), String> {
        match resolved {
            Some(Ok(plugin)) => self.load_resolved_preset_in(&item.name, chain, plugin, Some(item)),
            failed => {
                self.browser.reject_rack_import();
                let reason = failed.and_then(Result::err).map_or_else(String::new, |error| format!("{error}. "));
                Err(format!("{}: direct Rack import is unavailable. {reason}Use File → Open in Reaktor.", item.name))
            }
        }
    }

    /// Remember a user's instrument or effect preset (NKS or Maschine's own) as the
    /// file of the slot it loaded into, so Save writes it again. A product's own
    /// preset format isn't one DECKARD writes, so Save asks where for those.
    pub(super) fn remember_slot_preset(&mut self, item: &Item, (g, s): (usize, usize), slot: Option<usize>, bytes: &[u8]) {
        use deckard_library::Kind;
        let (Kind::Instrument | Kind::Effect, Some(slot)) = (item.kind, slot) else { return };
        let what = FileItem::Slot(g, s, slot);
        let writable = if is_nks(&item.path) {
            self.nks_plugin(what).is_some()
        } else {
            item.path.extension().is_some_and(|e| e == "mxinst" || e == "mxfx")
        };
        self.remember_preset_source(what, item, editable_preset_info(item, bytes).filter(|_| writable));
    }

    /// What Save writes, and its file, when it writes again without asking: `what`'s
    /// own file, or for a sound without one, the user preset its instrument was
    /// loaded from (which named the sound).
    pub(super) fn save_again(&self, what: FileItem) -> Option<(FileItem, Saved)> {
        let doc = self.doc.as_ref()?.borrow();
        let own = |w: FileItem| self.saved.get(&w).filter(|s| s.id.is_some() && s.id == doc.file_item_id(w)).map(|s| (w, s.clone()));
        own(what).or_else(|| match what {
            FileItem::Sound(g, s) => {
                let instrument = doc.project().groups.get(g)?.sounds.get(s)?.slots.first()?.is_instrument();
                own(FileItem::Slot(g, s, 0)).filter(|_| instrument)
            }
            _ => None,
        })
    }
}

pub(crate) struct GroupLoad {
    doc: deckard_doc::Shared,
    pub(super) group: usize,
    id: Option<u64>,
    pub(super) item: Item,
    routing: bool,
    patterns: bool,
    pub(super) ready: Option<Receiver<Result<PreparedGroup, String>>>,
}

/// A sound/preset/effect load waiting for the controller screens to show "loading".
pub(crate) struct ItemLoad {
    pub(super) item: Item,
    target: Chain,
    frames: u8,
    #[cfg(target_os = "linux")]
    battery: Option<super::battery_load::Load>,
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// A project of two groups, and a group file to load (`Replacement Kit`).
    pub(crate) fn fixture() -> (App, tempfile::TempDir, Item) {
        let dir = tempfile::tempdir().unwrap();
        let mut source = Document::new_project().unwrap();
        source.rename(deckard_doc::Target::Group(0), "Replacement Kit").unwrap();
        let bytes = source.file_bytes(deckard_doc::FileItem::Group(0), &mxprj::sound_info::SoundInfo::default()).unwrap();
        let path = dir.path().join("Replacement Kit.mxgrp");
        std::fs::write(&path, bytes).unwrap();
        let mut d = Document::new_project().unwrap();
        d.add_group().unwrap();
        d.rename(deckard_doc::Target::Group(0), "Playing kit").unwrap();
        let app = App { doc: Some(std::rc::Rc::new(std::cell::RefCell::new(d))), ..Default::default() };
        let item = Item { kind: deckard_library::Kind::Group, name: "Replacement Kit".into(), path, ..Default::default() };
        (app, dir, item)
    }

    fn finish(app: &mut App) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while app.group_load.is_some() {
            app.poll_group_load();
            assert!(Instant::now() < deadline, "Group preparation timed out: {}", app.status);
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn group_acknowledges_before_preparation_and_keeps_its_destination_after_focus_moves() {
        let (mut app, _dir, item) = fixture();
        let before = app.doc.as_ref().unwrap().borrow().revision();
        app.queue_group_load(&item, 0).unwrap();
        assert!(app.group_load.as_ref().unwrap().ready.is_none(), "LOAD does no file parsing or snapshot work");
        assert_eq!(app.doc.as_ref().unwrap().borrow().revision(), before);
        assert!(app.surface_view().groups[0].name.starts_with("Loading "));
        app.group = 1;
        finish(&mut app);
        assert_eq!(app.group, 1);
        assert_eq!(app.doc.as_ref().unwrap().borrow().project().groups[0].name, item.name);
        assert_ne!(app.doc.as_ref().unwrap().borrow().project().groups[1].name, item.name);
    }

    #[test]
    fn sound_load_shows_the_overlay_for_two_frames_before_it_loads() {
        let (mut app, _dir, mut item) = fixture();
        item.kind = deckard_library::Kind::Sound;
        item.name = "Pad".into();
        app.queue_item_load(&item, None).unwrap();
        assert_eq!(app.surface_view().loading.as_deref(), Some("Pad"));
        app.poll_item_load();
        assert!(app.item_load.is_some(), "the overlay gets a frame before the load starts");
        app.poll_item_load();
        assert!(app.item_load.is_none());
        assert_eq!(app.surface_view().loading, None);
    }

    #[test]
    fn invalid_group_preserves_the_playing_kit_and_history() {
        let (mut app, _dir, item) = fixture();
        std::fs::write(&item.path, b"bad group").unwrap();
        let before = app.doc.as_ref().unwrap().borrow().project().clone();
        app.queue_group_load(&item, 0).unwrap();
        finish(&mut app);
        assert_eq!(app.doc.as_ref().unwrap().borrow().project(), &before);
        assert!(!app.status.ends_with(" loaded"));
    }

    #[test]
    fn intervening_edits_survive_group_completion() {
        let (mut app, _dir, item) = fixture();
        app.queue_group_load(&item, 0).unwrap();
        app.poll_group_load();
        app.doc.as_ref().unwrap().borrow_mut().rename(deckard_doc::Target::Group(1), "Edited while loading").unwrap();
        finish(&mut app);
        let d = app.doc.as_ref().unwrap().borrow();
        assert_eq!(d.project().groups[0].name, item.name);
        assert_eq!(d.project().groups[1].name, "Edited while loading");
    }

    #[test]
    fn saving_a_loaded_user_group_replaces_its_exact_source() {
        for fallback in [false, true] {
            use deckard_doc::{FileItem, Target};
            let (mut app, dir, mut item) = fixture();
            item.user = true;
            let alternate = dir.path().join("other").join(item.path.file_name().unwrap());
            std::fs::create_dir(alternate.parent().unwrap()).unwrap();
            std::fs::copy(&item.path, &alternate).unwrap();
            let original = std::fs::read(&alternate).unwrap();
            let d = app.doc.clone().unwrap();
            app.queue_group_load(&item, 0).unwrap();
            if fallback {
                app.poll_group_load();
                d.borrow_mut().rename(Target::Group(1), "Edited while loading").unwrap();
            }
            finish(&mut app);
            d.borrow_mut().set_level(Target::Sound(0, 0), 0.659).unwrap();
            app.save_item(FileItem::Group(0), SaveMode::Save);
            assert!(app.status.starts_with("saved "), "{}", app.status);
            assert!(app.save_dialog.is_none());
            assert_eq!(std::fs::read(&alternate).unwrap(), original);
            let mut reopened = Document::new_project().unwrap();
            reopened.load_group_file(0, &std::fs::read(&item.path).unwrap()).unwrap();
            assert!((reopened.project().groups[0].sounds[0].level - 0.659).abs() < 1e-6);

            item.user = false;
            item.path = alternate;
            app.queue_group_load(&item, 0).unwrap();
            finish(&mut app);
            app.save_item(FileItem::Group(0), SaveMode::Save);
            assert!(app.save_dialog.is_some(), "factory presets use the Save dialog");
            assert_eq!(std::fs::read(&item.path).unwrap(), original);
        }
    }

    #[test]
    fn saving_a_loaded_user_sound_replaces_its_exact_source() {
        use deckard_doc::{FileItem, Target};
        let (mut app, dir, _) = fixture();
        let what = FileItem::Sound(0, 0);
        let d = app.doc.clone().unwrap();
        let mut info = mxprj::sound_info::SoundInfo::default();
        info.author = "Preset author".into();
        let original = d.borrow().file_bytes(what, &info).unwrap();
        let path = dir.path().join("Kick.mxsnd");
        let other = dir.path().join("other").join("Kick.mxsnd");
        std::fs::create_dir(other.parent().unwrap()).unwrap();
        for file in [&path, &other] {
            std::fs::write(file, &original).unwrap();
        }
        let mut item = crate::browser::item_of(&path).unwrap();
        app.queue_item_load(&item, Some((0, 0))).unwrap();
        app.poll_item_load();
        app.poll_item_load();
        d.borrow_mut().set_level(Target::Sound(0, 0), 0.659).unwrap();
        app.save_item(what, SaveMode::Save);
        assert!(app.status.starts_with("saved "), "{}", app.status);
        assert!(app.save_dialog.is_none());
        assert_eq!(std::fs::read(&other).unwrap(), original);
        let bytes = std::fs::read(&path).unwrap();
        let mut reopened = Document::new_project().unwrap();
        reopened.load_sound_file(0, 0, &bytes).unwrap();
        assert!((reopened.project().groups[0].sounds[0].level - 0.659).abs() < 1e-6);
        assert_eq!(mxprj::Project::parse(&bytes).unwrap().sound_info().unwrap().author, "Preset author");

        item.user = false;
        item.path = other;
        app.load_item(&item, Some((0, 0))).unwrap();
        app.save_item(what, SaveMode::Save);
        assert!(app.save_dialog.is_some(), "factory presets use the Save dialog");
        assert_eq!(std::fs::read(&item.path).unwrap(), original);
    }

    /// A user's NKS instrument preset names the sound it loads into: the sound's Save
    /// writes that preset again, as the instrument's does. An effect's doesn't stand
    /// for the sound, and a factory preset isn't written over.
    #[test]
    fn saving_a_sound_made_by_a_user_nks_instrument_replaces_the_preset() {
        use deckard_doc::FileItem;
        use deckard_library::Kind;
        let (mut app, dir, _) = fixture();
        let synth = "000102030405060708090A0B0C0D0E0F";
        let entry = |name: &str, instrument: bool, cid: &str| deckard_plugins::scan::Entry {
            kind: deckard_plugins::scan::Kind::Vst3,
            vendor: "Vendor".into(),
            name: name.into(),
            instrument,
            location: String::new(),
            cid: cid.into(),
        };
        app.catalog.entries = vec![entry("Synth", true, synth), entry("Verb", false, "101112131415161718191A1B1C1D1E1F")];
        let uid = |hex: &str| Some(std::array::from_fn(|i| u32::from_str_radix(&hex[i * 8..i * 8 + 8], 16).unwrap()));
        let preset = |file: &str, kind: Kind, plugin: &str, cid: &str, user: bool| {
            let path = dir.path().join(file);
            std::fs::write(&path, deckard_plugins::nks::fixture(uid(cid), 0, plugin, b"lead state")).unwrap();
            Item { kind, user, name: "_SEQ-DJFAM".into(), path, ..Default::default() }
        };
        let parse = |item: &Item| deckard_plugins::nks::parse(&std::fs::read(&item.path).unwrap()).unwrap();

        let lead = preset("_SEQ-DJFAM.nksf", Kind::Instrument, "Synth", synth, true);
        app.load_item(&lead, Some((0, 0))).unwrap();
        assert_eq!(parse(&lead).info.name, "", "the fixture's NISI is empty");
        app.save_item(FileItem::Sound(0, 0), SaveMode::Save);
        assert!(app.save_dialog.is_none(), "{}", app.status);
        assert_eq!(app.status, format!("saved {}", lead.path.display()));
        let saved = parse(&lead);
        assert_eq!((saved.info.name.as_str(), saved.info.device_type.as_str()), ("_SEQ-DJFAM", "INST"));
        assert!(saved.state.windows(10).any(|w| w == b"lead state"));

        let factory = preset("Factory Lead.nksf", Kind::Instrument, "Synth", synth, false);
        app.load_item(&factory, Some((0, 0))).unwrap();
        app.save_item(FileItem::Sound(0, 0), SaveMode::Save);
        assert!(app.save_dialog.take().is_some(), "factory presets use the Save dialog");
        assert_eq!(parse(&factory).info.name, "");

        let verb = preset("Hall.nksfx", Kind::Effect, "Verb", "101112131415161718191A1B1C1D1E1F", true);
        app.load_item(&verb, Some((0, 1))).unwrap();
        app.save_item(FileItem::Sound(0, 1), SaveMode::Save);
        assert!(app.save_dialog.take().is_some(), "an effect isn't the sound");
        app.save_item(FileItem::Slot(0, 1, 0), SaveMode::Save);
        assert!(app.save_dialog.is_none(), "{}", app.status);
        assert_eq!(parse(&verb).info.device_type, "FX");
    }

    #[test]
    fn prepared_group_is_one_undo_step_and_keeps_earlier_history() {
        let (mut app, _dir, item) = fixture();
        app.doc.as_ref().unwrap().borrow_mut().set_tempo(135.).unwrap();
        app.queue_group_load(&item, 0).unwrap();
        finish(&mut app);
        let mut d = app.doc.as_ref().unwrap().borrow_mut();
        assert_eq!(d.undo_label(), Some("Load Group"));
        assert!(d.undo());
        assert_eq!(d.project().groups[0].name, "Playing kit");
        assert_eq!(d.project().tempo, 135.);
        assert!(d.undo());
        assert_eq!(d.project().tempo, 120.);
    }

    #[test]
    fn group_load_preloads_all_sound_samples_off_the_ui_thread() {
        let dir = tempfile::tempdir().unwrap();
        let mut source = Document::new_project().unwrap();
        source.rename(deckard_doc::Target::Group(0), "Multi-Pad Kit").unwrap();
        let mut wavs = Vec::new();
        for s in 0..8 {
            let wav = dir.path().join(format!("sound_{s}.wav"));
            deckard_engine::edit::write_wav(&wav, &deckard_engine::sample::Sample { rate: 48_000, frames: vec![[0.25; 2]; 256] }).unwrap();
            source.sampler_only(0, s).unwrap();
            source
                .set_zones(
                    0,
                    s,
                    &[deckard_doc::ZoneSpec { from: deckard_doc::ZoneFrom::Template, file: Some(wav.clone()), set: Vec::new() }],
                    "Zone",
                )
                .unwrap();
            wavs.push(wav);
        }
        let bytes = source.file_bytes(deckard_doc::FileItem::Group(0), &mxprj::sound_info::SoundInfo::default()).unwrap();
        let path = dir.path().join("Multi-Pad Kit.mxgrp");
        std::fs::write(&path, bytes).unwrap();

        let d = Document::new_project().unwrap();
        let mut app = App { doc: Some(std::rc::Rc::new(std::cell::RefCell::new(d))), ..Default::default() };
        let item = Item { kind: deckard_library::Kind::Group, name: "Multi-Pad Kit".into(), path, ..Default::default() };
        app.queue_group_load(&item, 0).unwrap();
        finish(&mut app);
        for wav in &wavs {
            assert!(app.samples.has_cached(wav), "sample {} should be decoded before follow_edits runs", wav.display());
        }
    }
}

fn prepare_group_natives(
    group: usize,
    grp: &deckard_model::Group,
    rate: f64,
) -> Vec<(deckard_plugins::Slot, deckard_model::PluginRef, deckard_plugins::Shared)> {
    let mut wanted: Vec<(deckard_plugins::Slot, deckard_model::PluginRef)> = Vec::new();
    for (s, snd) in grp.sounds.iter().enumerate() {
        if let Some(p) = &snd.plugin {
            wanted.push((deckard_plugins::Slot::Sound { group, sound: s }, p.clone()));
        }
        for (i, x) in snd.slots.iter().enumerate().filter(|(_, x)| !x.is_instrument()) {
            if let Some(p) = x.plugin.as_ref().filter(|p| deckard_engine::is_effect(&p.id)) {
                wanted.push((deckard_plugins::Slot::Chain { group, sound: s, slot: i }, p.clone()));
            }
        }
    }
    for (i, x) in grp.slots.iter().enumerate() {
        if let Some(p) = x.plugin.as_ref().filter(|p| deckard_engine::is_effect(&p.id)) {
            wanted.push((deckard_plugins::Slot::Group { group, slot: i }, p.clone()));
        }
    }
    if wanted.is_empty() {
        return Vec::new();
    }
    if wanted.len() == 1 {
        let (slot, p) = wanted.into_iter().next().unwrap();
        return match deckard_plugins::Host::prepare_native(&p.id, &p.name, &p.chunk, rate) {
            Some(Ok(shared)) => vec![(slot, p, shared)],
            _ => Vec::new(),
        };
    }
    let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).clamp(1, 8).min(wanted.len());
    let cursor = std::sync::atomic::AtomicUsize::new(0);
    let mut indexed = Vec::new();
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(workers);
        for _ in 0..workers {
            handles.push(scope.spawn(|| {
                let mut local = Vec::new();
                loop {
                    let i = cursor.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    let Some((slot, p)) = wanted.get(i) else { break };
                    if let Some(Ok(shared)) = deckard_plugins::Host::prepare_native(&p.id, &p.name, &p.chunk, rate) {
                        local.push((i, *slot, p.clone(), shared));
                    }
                }
                local
            }));
        }
        for h in handles {
            if let Ok(part) = h.join() {
                indexed.extend(part);
            }
        }
    });
    indexed.sort_by_key(|(i, ..)| *i);
    indexed.into_iter().map(|(_, slot, p, shared)| (slot, p, shared)).collect()
}

impl App {
    pub(super) fn browse_from_controller(&mut self, call: deckard_lua_host::state::BrowseCall) {
        match self.browser.from_controller(call) {
            Some(BrowseAct::Load(i, target)) => {
                self.browser.touch();
                self.browse_load_result(i, target, true);
            }
            Some(action) => self.browse(action),
            None => (),
        }
    }

    pub(super) fn browse_load_result(&mut self, index: usize, target: Option<(usize, usize)>, controller: bool) {
        let Some(item) = self.browser.results.items.get(index).cloned() else { return };
        self.browser.selected = Some(index);
        self.browser.remember_item(&item);
        self.stop_prehear();
        let result = match item.kind {
            deckard_library::Kind::Group => self.queue_group_load(&item, target.map_or(self.group, |t| t.0)),
            deckard_library::Kind::Effect if controller && target.is_none() => self.queue_item_load_in(&item, self.chain()),
            _ => self.queue_item_load(&item, target),
        };
        if let Err(error) = result {
            self.status = error;
        }
    }

    /// Load a library item after the screens have had two frames to show the overlay.
    pub(crate) fn queue_item_load(&mut self, item: &Item, target: Option<(usize, usize)>) -> Result<(), String> {
        let (g, s) = target.unwrap_or((self.group, self.sound));
        self.queue_item_load_in(item, Chain::Sound(g, s))
    }

    fn queue_item_load_in(&mut self, item: &Item, target: Chain) -> Result<(), String> {
        #[cfg(target_os = "linux")]
        let battery = if super::battery_load::is_factory_kit(item) {
            if self.item_load.is_some() {
                return Err("A preset is already loading".into());
            }
            Some(super::battery_load::Load::new(self, target)?)
        } else {
            None
        };
        if self.item_load.is_some() || matches!(item.kind, deckard_library::Kind::Project) {
            return self.load_item_in(item, target);
        }
        if !item.path.is_file() {
            return Err(format!("{} isn't there", item.path.display()));
        }
        self.item_load = Some(ItemLoad {
            item: item.clone(),
            target,
            frames: 2,
            #[cfg(target_os = "linux")]
            battery,
        });
        self.status = format!("Loading {}…", item.name);
        Ok(())
    }

    fn load_item_in(&mut self, item: &Item, target: Chain) -> Result<(), String> {
        match target {
            Chain::Sound(g, s) => self.load_item(item, Some((g, s))),
            _ => self.load_effect_preset(item, target),
        }
    }

    pub(crate) fn poll_item_load(&mut self) {
        let Some(mut job) = self.item_load.take() else { return };
        job.frames = job.frames.saturating_sub(1);
        if job.frames > 0 {
            self.item_load = Some(job);
            return;
        }
        #[cfg(target_os = "linux")]
        if let Some(battery) = &mut job.battery {
            match battery.poll(self, job.target, &job.item) {
                None => self.item_load = Some(job),
                Some(result) => {
                    let result =
                        result.and_then(|preset| self.load_resolved_preset_in(&job.item.name, job.target, preset, Some(&job.item)));
                    if let Err(error) = result {
                        self.status = error;
                    }
                }
            }
            return;
        }
        if let Err(e) = self.load_item_in(&job.item, job.target) {
            self.status = e;
        }
    }

    pub(super) fn load_effect_preset(&mut self, item: &Item, chain: Chain) -> Result<(), String> {
        let ext = item.path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let read = || std::fs::read(&item.path).map_err(|e| format!("{}: {e}", item.path.display()));
        match ext.as_str() {
            "nksr" => return self.load_reaktor_rack(item, chain),
            "nksf" | "nksfx" => {
                let bytes = read()?;
                let plugin = deckard_plugins::nks::parse(&bytes)
                    .and_then(|p| p.resolve(&self.catalog.entries))
                    .map_err(|e| format!("{}: {e}", item.name))?;
                self.load_resolved_preset_in(&item.name, chain, plugin, Some(item))?;
                if let Chain::Sound(g, s) = chain {
                    self.remember_slot_preset(item, (g, s), self.slot, &bytes);
                }
            }
            "mxfx" => {
                let bytes = read()?;
                let doc = self.doc.clone().ok_or("no project")?;
                let mut d = doc.borrow_mut();
                let slot = d.chain_slots(chain).ok_or("no such chain")?.len();
                d.load_slot_file_in(chain, slot, &bytes)?;
                drop(d);
                self.focus_loaded_preset(chain, slot);
                if let Chain::Sound(g, s) = chain {
                    self.remember_slot_preset(item, (g, s), Some(slot), &bytes);
                }
                if self.output.is_some() {
                    self.load_plugins();
                }
                self.status = format!("{} loaded", item.name);
            }
            _ => {
                let plugin = native_preset(item, &self.catalog.entries, &mut self.samples.plugins)
                    .ok_or_else(|| format!("{}: .{ext} presets can't be loaded yet", item.name))?
                    .map_err(|e| format!("{}: {e}", item.name))?;
                self.load_resolved_preset_in(&item.name, chain, plugin, Some(item))?;
            }
        }
        Ok(())
    }

    fn focus_loaded_preset(&mut self, chain: Chain, slot: usize) {
        self.editors.retain(|&(c, i, _)| !(c == chain && i == slot));
        self.channel = false;
        match chain {
            Chain::Sound(g, s) => {
                self.group = g;
                self.sound = s;
                self.chain_tab = layout::ChainTab::Sound;
            }
            Chain::Group(g) => {
                self.group = g;
                self.chain_tab = layout::ChainTab::Group;
            }
            Chain::Master => self.chain_tab = layout::ChainTab::Master,
        }
        self.slot_of = Some(chain);
        self.slot = Some(slot);
        self.plugin_page = 0;
        self.clear_plugin_views();
    }

    /// Load `plugin` as preset `name`; `item`, the library's entry it came from, tags the
    /// slot (its library's pictures show on the controller).
    pub(super) fn load_resolved_preset_in(
        &mut self,
        name: &str,
        chain: Chain,
        plugin: deckard_plugins::nks::Resolved,
        item: Option<&deckard_library::Item>,
    ) -> Result<(), String> {
        let Some(doc) = self.doc.clone() else { return Err("no project".into()) };
        let pages: Vec<deckard_doc::PluginPageSpec> = plugin
            .pages
            .iter()
            .filter(|pg| pg.iter().any(|k| k.id.is_some()))
            .map(|pg| deckard_doc::PluginPageSpec {
                name: String::new(),
                knobs: pg.iter().map(|k| (k.id.unwrap_or(u32::MAX), k.section.clone())).collect(),
                custom_names: pg.iter().map(|k| k.name.clone()).collect(),
            })
            .collect();
        let module = deckard_doc::NewModule::Plugin { id: plugin.id, name: plugin.name, chunk: plugin.chunk };
        if module.is_instrument() && item.is_some_and(|item| item.kind == deckard_library::Kind::Effect) {
            return Err(format!("{name}: the preset did not resolve to an effect plug-in"));
        }
        let mut d = doc.borrow_mut();
        let (count, first_is_instrument) = {
            let slots = d.chain_slots(chain).ok_or("no such chain")?;
            (slots.len(), slots.first().map(|x| x.is_instrument()))
        };
        if module.is_instrument() && first_is_instrument == Some(false) {
            return Err("the sound's chain starts with an effect: an instrument can't go before it".into());
        }
        let slot = if module.is_instrument() { 0 } else { count };
        d.transaction("Load Preset", |d| {
            if module.is_instrument() && first_is_instrument == Some(true) {
                d.remove_slot_in(chain, 0)?;
            }
            d.add_slot_in(chain, slot, &module)?;
            if let Some(it) = item {
                d.set_slot_tags(chain, slot, &it.name, &it.vendor, &it.bank)?;
            }
            if !pages.is_empty() {
                d.save_plugin_pages(chain, slot, &pages)?;
            }
            if module.is_instrument()
                && let Chain::Sound(g, s) = chain
            {
                d.rename(deckard_doc::Target::Sound(g, s), preset_sound_name(name))?;
            }
            Ok(())
        })?;
        drop(d);
        self.focus_loaded_preset(chain, slot);
        self.status = format!("{name} loaded");
        Ok(())
    }

    pub(crate) fn queue_group_load(&mut self, item: &Item, group: usize) -> Result<(), String> {
        if self.group_load.is_some() {
            return Err("A Group is already loading".into());
        }
        if !item.path.is_file() {
            return Err(format!("{} isn't there", item.path.display()));
        }
        let doc = self.doc.clone().ok_or("no project")?;
        let id = doc.borrow().object_id(deckard_doc::Target::Group(group));
        if id.is_none() {
            return Err("no group".into());
        }
        self.group_load = Some(GroupLoad {
            doc,
            group,
            id,
            item: item.clone(),
            routing: self.browser.routing,
            patterns: self.browser.patterns,
            ready: None,
        });
        self.status = format!("Loading {}…", item.name);
        Ok(())
    }

    pub(crate) fn poll_group_load(&mut self) {
        let Some(mut job) = self.group_load.take() else { return };
        if self.doc.as_ref().is_none_or(|d| !std::rc::Rc::ptr_eq(d, &job.doc)) {
            return;
        }
        if job.doc.borrow().object_id(deckard_doc::Target::Group(job.group)) != job.id {
            self.status = "Group load cancelled: its destination moved or was removed".into();
            return;
        }
        let Some(ready) = &job.ready else {
            // A separate frame can submit the acknowledged controller screen before
            // taking a snapshot. Undo history is deliberately excluded from the snapshot.
            let snapshot = job.doc.borrow().edit_snapshot();
            let sample_snap = self.samples.known_sample_state();
            let project_path = self.path.clone();
            let rate = self.output.as_ref().and_then(|r| r.as_ref().ok()).map(|o| o.rate as f64);
            let (tx, rx) = mpsc::sync_channel(1);
            let (item, g, routing, patterns) = (job.item.clone(), job.group, job.routing, job.patterns);
            match std::thread::Builder::new().name("deckard-group-load".into()).spawn(move || {
                let result = std::fs::read(&item.path)
                    .map_err(|e| e.to_string())
                    .and_then(|bytes| {
                        snapshot
                            .prepare("Load Group", |d| d.load_group_file_with(g, &bytes, routing, patterns))
                            .map(|edit| (edit, editable_preset_info(&item, &bytes)))
                    })
                    .map(|(edit, source_info)| {
                        let (samples, natives) = match edit.project().groups.get(g) {
                            Some(grp) => std::thread::scope(|s| {
                                let samples_h = s.spawn(|| {
                                    deckard_engine::SampleCache::preload_group_samples(grp, project_path.as_deref(), &sample_snap)
                                });
                                let natives = rate.map_or_else(Vec::new, |r| prepare_group_natives(g, grp, r));
                                let samples = samples_h.join().unwrap_or_default();
                                (samples, natives)
                            }),
                            None => (deckard_engine::PreloadedSamples::default(), Vec::new()),
                        };
                        PreparedGroup { edit, source_info, samples, natives }
                    });
                let _ = tx.send(result);
            }) {
                Ok(_) => {
                    job.ready = Some(rx);
                    self.group_load = Some(job);
                }
                Err(e) => self.status = format!("Cannot load Group: {e}"),
            }
            return;
        };
        let prepared = match ready.try_recv() {
            Err(TryRecvError::Empty) => {
                self.group_load = Some(job);
                return;
            }
            Err(TryRecvError::Disconnected) => {
                self.status = "Group preparation failed".into();
                return;
            }
            Ok(Err(e)) => {
                self.status = format!("{}: {e}", job.item.name);
                return;
            }
            Ok(Ok(prepared)) => prepared,
        };
        self.samples.ingest_preloaded(prepared.samples);
        let applied = job.doc.borrow_mut().apply_prepared(prepared.edit).is_ok();
        if !applied {
            // Preserve edits made while preparing (including recording). Use the
            // existing addressed loader against the latest document rather than
            // replacing it with a stale snapshot or retrying forever during REC.
            let before = (self.browser.routing, self.browser.patterns);
            (self.browser.routing, self.browser.patterns) = (job.routing, job.patterns);
            let result = self.load_item(&job.item, Some((job.group, 0)));
            (self.browser.routing, self.browser.patterns) = before;
            if let Err(e) = result {
                self.status = e;
            }
            return;
        }
        self.forget_group_presets(job.group);
        self.remember_preset_source(deckard_doc::FileItem::Group(job.group), &job.item, prepared.source_info);
        self.editors.retain(|&(c, ..)| !matches!(c, deckard_doc::Chain::Group(g) | deckard_doc::Chain::Sound(g, _) if g == job.group));
        self.clear_group_plugin_params(job.group);
        if self.group == job.group {
            self.slot_of = None;
            self.plugin_page = 0;
            self.clear_plugin_views();
        }
        if let Some(Ok(out)) = &self.output {
            let rate = out.rate as f64;
            for (slot, p, shared) in prepared.natives {
                self.samples.plugins.adopt_prepared(slot, &p.id, &p.name, &p.chunk, rate, shared);
            }
        }
        if self.output.is_some() {
            self.load_plugins();
        }
        self.status = format!("{} loaded", job.item.name);
    }
}
