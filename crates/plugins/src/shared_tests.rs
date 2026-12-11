use super::*;

#[test]
fn shared_plugin_exposes_lock_free_accessors_without_locking_instance() {
    let class = &crate::tuner::CLASS;
    let id = crate::PluginId::parse(&class.plugin_id(), class.name).unwrap();
    let native = Plugin::native(class, id, class.name, 48_000.0).shared();
    let _audio = native.peek_wait();
    assert!(native.params().is_none());
    assert!(native.controller().is_none());
    assert!(native.is_dirty().is_none());
}

#[test]
fn shared_plugin_exposes_lock_free_metadata_for_native_and_vst3() {
    let class = &crate::tuner::CLASS;
    let id = crate::PluginId::parse(&class.plugin_id(), class.name).unwrap();
    let native = Plugin::native(class, id, class.name, 48_000.0).shared();
    let _audio = native.peek_wait();
    assert!(native.is_native());
    assert_eq!(native.name(), class.name);
    assert_eq!(native.cid(), class.cid);
    assert!(native.params().is_none());
    assert!(native.controller().is_none());
    assert!(native.is_dirty().is_none());
}

#[test]
fn vst3_ui_accessors_work_while_audio_mutex_is_held() {
    let candidates = [r"C:\Program Files\Common Files\VST3\ValhallaSupermassive.vst3", r"C:\Program Files\Common Files\VST3\Raum.vst3"];
    let Some(path) = candidates.iter().map(std::path::Path::new).find(|p| p.exists()) else {
        return;
    };
    let Ok(module) = crate::module::Module::load(path).map(Arc::new) else { return };
    let Some(info) = module.classes.iter().find(|c| c.category == "Audio Module Class") else { return };
    let id = crate::PluginId { vendor: String::new(), format: crate::state::Format::Vst3, kind: "FX".into(), cid: info.cid };
    let Ok(plugin) = Plugin::new(&module, id, &info.name, 48_000.0) else { return };
    let shared = plugin.shared();
    // Hold the audio mutex (as the audio thread does during `process`): every UI
    // parameter/controller/dirty/list check must still succeed without contending.
    let _audio = shared.peek_wait();
    assert!(!shared.is_native());
    assert_eq!(shared.cid(), info.cid);
    assert!(shared.controller().is_some());
    assert_eq!(shared.is_dirty(), Some(false));
    let params = shared.params().expect("VST3 exposes lock-free UI params");
    let list = params.parameter_list(false).expect("VST3 exposes lock-free parameter_list");
    assert!(!list.is_empty());
    let id0 = list[0].id;
    let v = params.value(id0);
    assert!(v.is_finite());
    let _ = params.text(id0, v);
    params.set(id0, v);
    assert_eq!(shared.is_dirty(), Some(true));
    drop(_audio);
}

/// Saving a VST3's state (closing its window, saving the project) reads it without
/// holding the instance, and gives what `save_chunk` under the lock gives; once saved
/// it isn't saved again until edited. A modulated knob is saved at its knob's value.
#[test]
fn a_vst3_saves_its_state_as_save_chunk_does() {
    let candidates = [r"C:\Program Files\Common Files\VST3\ValhallaSupermassive.vst3", r"C:\Program Files\Common Files\VST3\Raum.vst3"];
    let Some(path) = candidates.iter().map(std::path::Path::new).find(|p| p.exists()) else {
        return;
    };
    let Ok(module) = crate::module::Module::load(path).map(Arc::new) else { return };
    let Some(info) = module.classes.iter().find(|c| c.category == "Audio Module Class") else { return };
    let id = crate::PluginId { vendor: String::new(), format: crate::state::Format::Vst3, kind: "FX".into(), cid: info.cid };
    let Ok(plugin) = Plugin::new(&module, id, &info.name, 48_000.0) else { return };
    let shared = plugin.shared();
    assert_eq!(shared.save_if_dirty(), None, "nothing edited");
    let params = shared.params().unwrap();
    let list = params.parameter_list(false).unwrap();
    let (a, b) = (list[0].id, list[1].id);
    params.set(a, if params.value(a) > 0.5 { 0.2 } else { 0.8 });
    let saved = shared.save_if_dirty().expect("edited: saved");
    let mut p = shared.park(crate::Why::Test);
    assert_eq!(saved, p.save_chunk(), "the state save_chunk gives");
    assert_eq!(p.chunk(), saved.as_slice(), "marked saved");
    drop(p);
    assert_eq!(shared.save_if_dirty(), None, "not again until edited");
    // Modulated: read under the lock, its knobs' bases set back first.
    shared.park(crate::Why::Test).modulate(a, 0.5);
    params.set(b, if params.value(b) > 0.5 { 0.2 } else { 0.8 });
    let saved = shared.save_if_dirty().expect("edited: saved");
    assert_eq!(shared.park(crate::Why::Test).chunk(), saved.as_slice());
}

/// A VST3's automatable parameters are told without the instance as with it (only
/// ones a host can automate count: a plug-in showing only others takes a default
/// preset on focus); and a modulation starting moves the mark a state read without
/// the instance is checked against, so one that began during the read isn't saved.
#[test]
fn a_vst3s_automatable_params_and_modulation_mark_without_the_instance() {
    let candidates = [r"C:\Program Files\Common Files\VST3\ValhallaSupermassive.vst3", r"C:\Program Files\Common Files\VST3\Raum.vst3"];
    let Some(path) = candidates.iter().map(std::path::Path::new).find(|p| p.exists()) else {
        return;
    };
    let Ok(module) = crate::module::Module::load(path).map(Arc::new) else { return };
    let Some(info) = module.classes.iter().find(|c| c.category == "Audio Module Class") else { return };
    let id = crate::PluginId { vendor: String::new(), format: crate::state::Format::Vst3, kind: "FX".into(), cid: info.cid };
    let Ok(plugin) = Plugin::new(&module, id, &info.name, 48_000.0) else { return };
    let shared = plugin.shared();
    let with = shared.park(crate::Why::Test).has_automatable_params();
    assert!(with);
    assert_eq!(shared.has_automatable_params(), with);
    let a = shared.params().unwrap().parameter_list(true).unwrap()[0].id;
    let before = shared.peek_wait().unmodulated_mark().expect("not modulated");
    shared.park(crate::Why::Test).modulate(a, 0.5);
    assert_eq!(shared.peek_wait().unmodulated_mark(), None, "modulated");
    shared.park(crate::Why::Test).unmodulate(a);
    let after = shared.peek_wait().unmodulated_mark().expect("not modulated again");
    assert_ne!(after, before, "a modulation came and went");
}

mod retry_tests {
    use super::*;

    fn tuner() -> Shared {
        let class = &crate::tuner::CLASS;
        let id = crate::PluginId::parse(&class.plugin_id(), class.name).unwrap();
        Plugin::native(class, id, class.name, 48_000.0).shared()
    }

    #[test]
    fn acquires_a_reader_lock_released_before_the_deadline() {
        let plugin = tuner();
        let mut reading = Some(plugin.peek_wait());
        let result = plugin.try_briefly(|_| {
            drop(reading.take().expect("the next attempt should acquire the released lock"));
            Duration::from_micros(199)
        });
        assert!(result.is_ok());
        assert!(reading.is_none(), "expected contention before acquiring the lock");
    }

    #[test]
    fn returns_would_block_at_the_deadline() {
        let plugin = tuner();
        let _reading = plugin.peek_wait();
        let mut elapsed = [Duration::from_micros(199), Duration::from_micros(200)].into_iter();
        let result = plugin.try_briefly(|_| elapsed.next().expect("retried past the deadline"));
        assert!(matches!(result, Err(TryLockError::WouldBlock)));
        assert_eq!(elapsed.len(), 0, "gave up before the deadline");
    }
}
