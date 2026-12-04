//! Set Macro on a plug-in's page (SHIFT + MACRO, a knob touched): the plug-in's
//! parameter becomes a macro of the channel asked for, or stops being one. The
//! plug-in's pages are saved first, as shown (Maschine saves the pages it shows), so
//! the parameter is an object a macro can point at.

use crate::layout::channel::Level;
use crate::layout::{self, Edit};
use deckard_doc::{Chain, PluginPageSpec, Target};

impl crate::App {
    /// Set Macro for knob `pos` when it is a plug-in's (`level`: 0 the master, 1 the
    /// focused group, 2 the focused sound). Whether it was a plug-in's.
    pub(crate) fn set_plugin_macro(&mut self, pos: usize, level: usize) -> bool {
        let (Some(doc), Some(slot)) = (self.doc.clone(), self.slot) else { return false };
        if self.channel {
            return false;
        }
        let edit =
            layout::slot_page(self, doc.borrow().project(), slot).and_then(|pg| pg.knobs.get(pos).cloned().flatten()).and_then(|k| k.3);
        let param = match edit {
            Some(Edit::Plugin(_, id, _) | Edit::PluginIn(_, _, id, _) | Edit::PluginChoice(_, id, ..)) => id,
            _ => return false,
        };
        let ch = match level {
            0 => Target::Song,
            1 => Target::Group(self.group),
            _ => Target::Sound(self.group, self.sound),
        };
        self.toggle_plugin_macro(ch, self.chain(), slot, param);
        true
    }

    /// Save the plug-in's pages when `target` is a plug-in parameter that has no object
    /// yet, so [`deckard_doc::Document::set_modulation`] can point at it.
    pub(crate) fn ensure_mod_param(&self, chain: Chain, target: &deckard_model::ModTarget) {
        let Some(doc) = &self.doc else { return };
        let (Some(slot), Ok(id)) = (target.slot, target.field.parse::<u32>()) else { return };
        let is_plugin = doc.borrow().chain_slots(chain).and_then(|s| s.get(slot)).is_some_and(|s| s.plugin.is_some());
        if !is_plugin || doc.borrow().plugin_param_oid(chain, slot, id).is_some() {
            return;
        }
        let mut pages = self.plugin_pages(chain, slot);
        if !pages.iter().any(|p| p.knobs.iter().any(|(k, _)| *k == id)) {
            pages.push(PluginPageSpec { name: String::new(), knobs: vec![(id, String::new())], custom_names: Vec::new() });
        }
        let _ = doc.borrow_mut().ensure_plugin_param(chain, slot, id, &pages);
    }

    /// The pages of the plug-in in slot `slot` of `chain` (to save before one of its
    /// parameters is pointed at): as shown if it's the one shown, else as it would show
    /// them; none if it isn't running.
    pub(crate) fn plugin_pages(&self, chain: Chain, slot: usize) -> Vec<PluginPageSpec> {
        let spec = |pages: &[crate::ViewPage]| {
            pages
                .iter()
                .map(|pg| PluginPageSpec {
                    name: pg.name.clone(),
                    knobs: pg
                        .knobs
                        .iter()
                        .map(|k| match k {
                            Some((info, _, section)) => (info.id, section.clone()),
                            None => (u32::MAX, String::new()),
                        })
                        .collect(),
                    custom_names: pg
                        .knobs
                        .iter()
                        .map(|k| match k {
                            Some((info, name, _)) if name != &info.title => name.clone(),
                            _ => String::new(),
                        })
                        .collect(),
                })
                .collect()
        };
        match self.plugin_views.get(&(chain, slot)) {
            Some(v) => spec(&v.pages),
            None => spec(&self.view_pages_of(chain, slot)),
        }
    }

    /// The pages the plug-in in slot `slot` of `chain` would show (empty if it isn't
    /// running, or busy). A hosted VST3's are read through its controller without
    /// holding the instance: the modulation matrix asks for them every frame it shows
    /// while no view of the plug-in is built, and an instrument the audio thread
    /// finds held past a moment plays a block of silence, a click (VCV Rack's
    /// controller answers slowly while its engine runs).
    fn view_pages_of(&self, chain: Chain, slot: usize) -> Vec<crate::ViewPage> {
        let Some(doc) = &self.doc else { return Vec::new() };
        let Some((name, saved)) =
            doc.borrow().chain_slots(chain).and_then(|s| s.get(slot)?.plugin.as_ref().map(|p| (p.name.clone(), p.pages.clone())))
        else {
            return Vec::new();
        };
        let Some(p) = self.samples.plugins.existing(self.plugin_slot_key(chain, slot)) else { return Vec::new() };
        self.instance_pages(&p, &name, &saved, false).unwrap_or_default()
    }

    /// The pages of instance `p`, named `name` in the project (its mapping's pages found
    /// by that, as the instance is renamed: not by the name it was made with), with the
    /// project's `saved` ones. A hosted plug-in's
    /// come from its controller: holding the instance while they're read (thousands of
    /// parameters for Kontakt or Reaktor, on focusing it) would make the audio thread
    /// skip it. DECKARD's own are read under the lock: waited for (`wait`), else `None`
    /// while the audio thread has it.
    pub(crate) fn instance_pages(
        &self,
        p: &deckard_plugins::Shared,
        name: &str,
        saved: &[deckard_model::PluginPage],
        wait: bool,
    ) -> Option<Vec<crate::ViewPage>> {
        let mapped = self.surface.mapping_pages(name);
        if let Some(params) = p.params().filter(|h| h.controller().is_some()) {
            return Some(crate::view_pages(&params, saved, mapped.as_deref()));
        }
        if wait {
            return Some(crate::view_pages(&*p.peek_wait(), saved, mapped.as_deref()));
        }
        p.peek().map(|g| crate::view_pages(&*g, saved, mapped.as_deref()))
    }

    /// The plug-ins' parameters a macro of `level` can control (its own chain's, and
    /// its sounds' for a group or its groups' for the master): (menu path, (chain,
    /// slot, parameter id)), the path being the plug-in ("1 - name"), its page and the
    /// knob's name, under the sound or group as the macro target menu has them.
    pub(crate) fn plugin_targets(&self, level: Level) -> Vec<(Vec<String>, (Chain, usize, u32))> {
        let Some(doc) = &self.doc else { return Vec::new() };
        let d = doc.borrow();
        let p = d.project();
        let mut chains: Vec<(Chain, Vec<String>)> = Vec::new();
        match level {
            Level::Sound(g, s) => chains.push((Chain::Sound(g, s), Vec::new())),
            Level::Group(g) => {
                chains.push((Chain::Group(g), Vec::new()));
                for (s, snd) in p.groups[g].sounds.iter().enumerate() {
                    let name = if snd.name.is_empty() { format!("Sound {}", s + 1) } else { snd.name.clone() };
                    chains.push((Chain::Sound(g, s), vec!["Sounds".into(), format!("S{} - {name}", s + 1)]));
                }
            }
            Level::Master => {
                chains.push((Chain::Master, Vec::new()));
                for (g, grp) in p.groups.iter().enumerate() {
                    let id = layout::group_id(g);
                    let name = if grp.name.is_empty() { format!("Group {id}") } else { grp.name.clone() };
                    chains.push((Chain::Group(g), vec!["Groups".into(), format!("{id} - {name}")]));
                }
            }
        }
        let mut out = Vec::new();
        for (chain, prefix) in chains {
            let slots = d.chain_slots(chain).unwrap_or_default();
            for (i, slot) in slots.iter().enumerate() {
                let Some(plugin) = &slot.plugin else { continue };
                // (The pages shown, if it's the one shown: its values may be newer.)
                let owned;
                let pages: &[crate::ViewPage] = match self.plugin_views.get(&(chain, i)) {
                    Some(v) => &v.pages,
                    None => {
                        owned = self.view_pages_of(chain, i);
                        &owned
                    }
                };
                for (pi, page) in pages.iter().enumerate() {
                    let page_name = if page.name.is_empty() { format!("Page {}", pi + 1) } else { page.name.clone() };
                    for (info, name, _) in page.knobs.iter().flatten() {
                        let mut path = prefix.clone();
                        let knob = if name.is_empty() { info.title.clone() } else { name.clone() };
                        path.extend([format!("{} - {}", i + 1, plugin.name), page_name.clone(), knob]);
                        out.push((path, (chain, i, info.id)));
                    }
                }
            }
        }
        out
    }

    /// Point macro `at` at parameter `param` of the plug-in in slot `slot` of `chain`:
    /// one undo step, its pages saved first.
    pub(crate) fn assign_plugin_macro(&mut self, (ch, page, m): crate::remote::MacroSlot, chain: Chain, slot: usize, param: u32) {
        let Some(doc) = self.doc.clone() else { return };
        let pages = self.plugin_pages(chain, slot);
        let r = doc.borrow_mut().transaction("Set Macro", |d| {
            d.save_plugin_pages(chain, slot, &pages)?;
            let id = d.plugin_param_oid(chain, slot, param).ok_or("the plug-in's pages don't have that parameter")?;
            if !d.reaches(ch, id) {
                return Err("that level's macros can't control this parameter".into());
            }
            d.set_macro_param(ch, page, m, Some(id), "")
        });
        if let Err(e) = r {
            self.status = format!("can't set the macro: {e}");
        }
    }

    /// Make parameter `param` of the plug-in in slot `slot` of `chain` a macro of `ch`,
    /// or stop it being one: one undo step.
    pub(crate) fn toggle_plugin_macro(&mut self, ch: Target, chain: Chain, slot: usize, param: u32) {
        let Some(doc) = self.doc.clone() else { return };
        let pages = self.plugin_pages(chain, slot);
        let r = doc.borrow_mut().transaction("Set Macro", |d| {
            d.save_plugin_pages(chain, slot, &pages)?;
            let id = d.plugin_param_oid(chain, slot, param).ok_or("the plug-in's pages don't have that parameter")?;
            let has = d.macro_pages(ch).iter().any(|p| p.macros.iter().any(|m| m.target == Some(id)));
            if has {
                d.remove_macros_to(ch, id)
            } else if d.reaches(ch, id) {
                d.add_macro_to(ch, id).map(drop)
            } else {
                Err("that level's macros can't control this parameter".into())
            }
        });
        if let Err(e) = r {
            self.status = format!("can't set the macro: {e}");
        }
    }
}

/// What [`crate::view_pages`] reads a plug-in's pages from: the instance (held), or a
/// hosted plug-in's [`deckard_plugins::Params`] (not held). The names are the
/// instance's own, so `view_pages` reads the same either way.
pub(crate) trait PageSource {
    /// The plug-in's own pages (DECKARD's plug-ins have them).
    fn pages(&self) -> Vec<(String, Vec<(u32, String)>)>;
    fn parameter_list(&self, automatable: bool) -> Vec<deckard_plugins::ParamInfo>;
    fn parameters(&self) -> Vec<deckard_plugins::ParamInfo> {
        self.parameter_list(true)
    }
    fn is_native(&self) -> bool;
    fn param_text(&self, id: u32, v: f64) -> String;
}

impl PageSource for deckard_plugins::Plugin {
    fn pages(&self) -> Vec<(String, Vec<(u32, String)>)> {
        deckard_plugins::Plugin::pages(self)
    }
    fn parameter_list(&self, automatable: bool) -> Vec<deckard_plugins::ParamInfo> {
        deckard_plugins::Plugin::parameter_list(self, automatable)
    }
    fn is_native(&self) -> bool {
        deckard_plugins::Plugin::is_native(self)
    }
    fn param_text(&self, id: u32, v: f64) -> String {
        deckard_plugins::Plugin::param_text(self, id, v)
    }
}

/// A hosted plug-in through its controller: no pages of its own, and not native (its
/// choices aren't listed), as the instance would say.
impl PageSource for deckard_plugins::Params {
    fn pages(&self) -> Vec<(String, Vec<(u32, String)>)> {
        Vec::new()
    }
    fn parameter_list(&self, automatable: bool) -> Vec<deckard_plugins::ParamInfo> {
        deckard_plugins::Params::parameter_list(self, automatable).unwrap_or_default()
    }
    fn is_native(&self) -> bool {
        false
    }
    fn param_text(&self, id: u32, v: f64) -> String {
        self.text(id, v)
    }
}

#[cfg(test)]
#[path = "plugin_macros_tests.rs"]
mod plugin_macros_tests;
