//! Sound duplication and the pattern events whose targets live inside a sound.
use crate::automation::{pointee, without_lanes};
use crate::notes::{Edits, Item, events_with, items_of};
use crate::{CLIP, Chain, Document, Op, PluginPageSpec, Target};
use deckard_model::{AUDIO_OFFSET, MidiEvent, ModTarget, Note, Pattern, SlotInfo, Sound};
use mxprj::decode::{Obj, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

const LABEL: &str = "Duplicate Sound";
type Pad = (usize, usize);

#[derive(Clone)]
enum Binding {
    Take(usize),
    Parameter(ModTarget, String),
}

impl Binding {
    fn field(&self) -> &str {
        match self {
            Self::Take(_) => "take",
            Self::Parameter(..) => "parameter",
        }
    }
}

struct BoundEvent {
    timed: Obj,
    binding: Binding,
}

type Sequences = BTreeMap<usize, Vec<BoundEvent>>;

impl Document {
    /// Copy a loaded sound to another slot. With events, replace the destination
    /// sound's content in matching pattern slots and create any missing slots
    /// needed for the copy. Existing clip data stays local to the destination.
    pub fn duplicate_sound(&mut self, source: Pad, destination: Pad, with_events: bool) -> Result<bool, String> {
        let (from_group, from) = source;
        let (to_group, to) = destination;
        let group = self.project.groups.get(from_group).ok_or("no such source group")?;
        let source_sound = group.sounds.get(from).ok_or("no such source sound")?.clone();
        let old_sound = self.project.groups.get(to_group).and_then(|g| g.sounds.get(to)).ok_or("no such destination sound")?.clone();
        if source == destination || !source_sound.in_use() {
            return Ok(false);
        }
        let path = self.owner(Target::Sound(from_group, from)).ok_or("no such source sound")?;
        let mut sound = self.tree.at(&path).cloned().ok_or("no such source sound")?;
        let source_patterns = with_events.then(|| group.patterns.clone());
        let mut source_events = if with_events { self.bound_sequences(source, false, None)? } else { Sequences::new() };
        let mut clear = Vec::new();
        let target_events = self.bound_sequences(destination, true, Some(&mut clear))?;
        let old_lanes = if with_events { Vec::new() } else { self.sound_lanes(destination, &old_sound)? };
        if !with_events {
            remove_source_lanes(&mut sound);
        }

        self.transaction(LABEL, |d| {
            if !clear.is_empty() {
                d.apply(LABEL, clear)?;
            }
            d.replace_sound_object(to_group, to, &sound)?;
            for lane in old_lanes {
                if let Some(oid) = d.bound_target(destination, &old_sound, &lane)? {
                    let ops = d.lane_ops(Chain::Sound(to_group, to), oid)?;
                    if !ops.is_empty() {
                        d.apply(LABEL, ops)?;
                    }
                }
            }
            for (p, events) in target_events {
                // In the event-copy case only matching group patterns are replaced.
                // Keep the destination's clip content and its unmatched patterns.
                if p < CLIP
                    && source_patterns.as_ref().is_some_and(|patterns| {
                        let slot = d.project.groups[to_group].patterns[p].slot;
                        patterns.iter().any(|source| source.slot == slot)
                    })
                {
                    continue;
                }
                d.restore_bound_events(destination, p, &old_sound, events, 0)?;
            }
            if let Some(patterns) = source_patterns {
                for (p, pattern) in patterns.iter().enumerate() {
                    let events = source_events.remove(&p).unwrap_or_default();
                    d.duplicate_pattern_sound(from, &source_sound, pattern, destination, events)?;
                }
            }
            Ok(())
        })?;
        Ok(true)
    }

    fn duplicate_pattern_sound(
        &mut self,
        from: usize,
        source_sound: &Sound,
        source: &Pattern,
        destination: Pad,
        events: Vec<BoundEvent>,
    ) -> Result<(), String> {
        let (g, to) = destination;
        let notes: Vec<_> = source.notes.iter().filter(|n| n.sound == from).copied().collect();
        let midi: Vec<_> = source.midi.iter().filter(|m| m.sound == from).copied().collect();
        let at = match self.project.groups[g].patterns.iter().position(|p| p.slot == source.slot) {
            Some(at) => at,
            None if notes.is_empty() && midi.is_empty() && events.is_empty() => return Ok(()),
            None => {
                let at = self.add_pattern_in_slot(g, 0, source.slot, &source.name)?;
                self.set_pattern_span(g, at, source.start, source.length)?;
                at
            }
        };
        let shift = self.project.groups[g].patterns[at].start - source.start;
        let notes: Vec<_> = notes.into_iter().map(|n| Note { sound: to, position: n.position + shift, ..n }).collect();
        let midi: Vec<_> = midi.into_iter().map(|m| MidiEvent { sound: to, position: m.position + shift, ..m }).collect();
        self.replace_sound_events(g, to, at, &notes, &midi)?;
        self.restore_bound_events(destination, at, source_sound, events, shift)
    }

    fn sound_lanes(&self, (g, s): Pad, sound: &Sound) -> Result<Vec<Binding>, String> {
        sound
            .modulators
            .iter()
            .map(|target| {
                let (_, class) = self.mod_param(Chain::Sound(g, s), target)?;
                Ok(Binding::Parameter(target.clone(), class))
            })
            .collect()
    }

    /// The typed views identify the supported targets, and the archive supplies the
    /// original event payload (including a modulation curve and a cue's offset).
    fn bound_sequences(&self, (g, s): Pad, clips: bool, mut clear: Option<&mut Vec<Op>>) -> Result<Sequences, String> {
        let group = &self.project.groups[g];
        let clip_patterns = if clips { group.clip_patterns.as_slice() } else { &[] };
        let patterns = group.patterns.iter().enumerate().chain(clip_patterns.iter().enumerate().map(|(i, p)| (CLIP + i, p)));
        let mut paths = None;
        let mut cleared = HashSet::new();
        let mut out = Sequences::new();
        for (p, pattern) in patterns {
            let mut bindings = HashMap::new();
            for cue in pattern.audio.iter().filter(|a| a.sound == s) {
                let path = self.owner(Target::Take(g, s, cue.take)).ok_or("no such take")?;
                bindings.insert(self.oid_at(&path)?, Binding::Take(cue.take));
            }
            for point in pattern.mods.iter().filter(|m| m.sound == Some(s)) {
                let target = ModTarget { slot: point.slot, field: point.field.clone() };
                let (oid, class) = self.mod_param(Chain::Sound(g, s), &target)?;
                bindings.insert(oid, Binding::Parameter(target, class));
            }
            if bindings.is_empty() {
                continue;
            }
            let paths = paths.get_or_insert_with(|| self.object_paths());
            let (_, _, seq_path) = self.sequence_of(g, p, s, paths)?;
            let seq_path = seq_path.ok_or("missing sequence for sound events")?;
            let events_path = self.field_path(&seq_path, &["events"])?;
            let events = self.obj_by_path(&events_path).ok_or("sequence without events")?;
            let mut captured = Vec::new();
            let mut kept = Vec::new();
            let mut removed = HashSet::new();
            for item in items_of(events)? {
                let Some(event) = self.event_obj(&item.event, paths) else {
                    kept.push(item);
                    continue;
                };
                let Some(binding) = event_binding(event, &bindings) else {
                    kept.push(item);
                    continue;
                };
                removed.extend(event.oid);
                let mut event = event.clone();
                let Value::Obj(mut timed) = item.event else { return Err("bad timed event".into()) };
                *event.get_mut(binding.field()).ok_or("missing event target")? = Value::Null;
                *timed.get_mut("event").ok_or("missing timed event")? = Value::Obj(event);
                captured.push(BoundEvent { timed, binding: binding.clone() });
            }
            if captured.is_empty() {
                return Err("cue or modulation missing from sound sequence".into());
            }
            if let Some(ops) = clear.as_deref_mut()
                && cleared.insert(seq_path.clone())
            {
                ops.push(Op::Set { path: events_path, value: Value::Obj(events_with(events, &kept)) });
                let current = self.field_path(&seq_path, &["current"])?;
                if pointee(self.tree.at(&current)).is_some_and(|id| removed.contains(&id)) {
                    ops.push(Op::Set { path: current, value: Value::Null });
                }
            }
            out.insert(p, captured);
        }
        Ok(out)
    }

    fn bound_target(&mut self, (g, s): Pad, origin: &Sound, binding: &Binding) -> Result<Option<u64>, String> {
        let sound = &self.project.groups[g].sounds[s];
        match binding {
            Binding::Take(take) => Ok(self.owner(Target::Take(g, s, *take)).and_then(|path| self.oid_at(&path).ok())),
            Binding::Parameter(target, class) => {
                if let Some(i) = target.slot
                    && !matching_module(origin.slots.get(i), sound.slots.get(i))
                {
                    return Ok(None);
                }
                let chain = Chain::Sound(g, s);
                let (oid, ty) = match self.mod_param(chain, target) {
                    Ok(param) => param,
                    Err(_)
                        if let Some(slot) = target.slot
                            && sound.slots[slot].module == "PluginHost" =>
                    {
                        // The same plug-in can have different saved controls in each preset.
                        // Create the missing object so retained automation still has a target.
                        let id = target.field.parse::<u32>().map_err(|_| format!("invalid plug-in parameter {}", target.field))?;
                        let page = PluginPageSpec { knobs: vec![(id, String::new())], ..Default::default() };
                        self.ensure_plugin_param(chain, slot, id, &[page])?;
                        self.mod_param(chain, target)?
                    }
                    Err(_) => return Ok(None),
                };
                Ok((ty == *class).then_some(oid))
            }
        }
    }

    fn restore_bound_events(&mut self, pad: Pad, p: usize, origin: &Sound, events: Vec<BoundEvent>, shift: i64) -> Result<(), String> {
        let (g, s) = pad;
        let mut items = Vec::new();
        let mut lanes = BTreeSet::new();
        for BoundEvent { mut timed, binding } in events {
            let Some(oid) = self.bound_target(pad, origin, &binding)? else { continue };
            if matches!(binding, Binding::Parameter(..)) {
                lanes.insert(oid);
                if let Some(Value::Int(position)) = timed.get_mut("position") {
                    *position += shift;
                }
            }
            let Some(Value::Obj(event)) = timed.get_mut("event") else { return Err("bad timed event".into()) };
            *event.get_mut(binding.field()).ok_or("missing event target")? = Value::Ref(oid);
            // Audio offsets, like note and modulation positions, are measured
            // from the pattern's origin. Keep their place relative to its Start.
            if matches!(binding, Binding::Take(_)) && shift != 0 {
                let offset = event.get(AUDIO_OFFSET).and_then(Value::as_int).unwrap_or(0) + shift;
                event.fields.retain(|(field, _)| field != AUDIO_OFFSET);
                if offset != 0 {
                    event.fields.push((AUDIO_OFFSET.into(), Value::Int(offset)));
                }
            }
            items.push(Item { event: self.fresh_copy(&Value::Obj(timed)), node: self.new_node()? });
        }
        if items.is_empty() {
            return Ok(());
        }
        for oid in lanes {
            let ops = self.lane_ops(Chain::Sound(g, s), oid)?;
            if !ops.is_empty() {
                self.apply(LABEL, ops)?;
            }
        }

        let paths = self.object_paths();
        let (entries, entry, seq) = self.sequence_of(g, p, s, &paths)?;
        let ops = match seq {
            Some(seq) => {
                let path = self.field_path(&seq, &["events"])?;
                let events = self.obj_by_path(&path).ok_or("sequence without events")?;
                let mut merged = items_of(events)?;
                merged.append(&mut items);
                merged.sort_by_key(Item::position);
                vec![Op::Set { path, value: Value::Obj(events_with(events, &merged)) }]
            }
            None => {
                items.sort_by_key(Item::position);
                self.create_sequence_with(g, s, &entries, entry, &Edits::default(), items, &paths)?
            }
        };
        self.apply(LABEL, ops)
    }
}

fn event_binding<'a>(event: &Obj, bindings: &'a HashMap<u64, Binding>) -> Option<&'a Binding> {
    let field = if event.type_name == "NI::MASCHINE::DATA::AudioEvent" {
        "take"
    } else if event.type_name.contains("ModulationEvent") {
        "parameter"
    } else {
        return None;
    };
    bindings.get(&pointee(event.get(field))?).filter(|binding| binding.field() == field)
}

fn matching_module(old: Option<&SlotInfo>, new: Option<&SlotInfo>) -> bool {
    let (Some(old), Some(new)) = (old, new) else { return false };
    old.module == new.module
        && (old.module != "PluginHost"
            || matches!((&old.plugin, &new.plugin), (Some(old), Some(new)) if !old.id.is_empty() && old.id == new.id))
}

fn remove_source_lanes(sound: &mut Value) {
    if let Value::Obj(sound) = sound
        && let Some(value @ Value::Obj(_)) = sound.find_mut("modulators")
    {
        let mut targets = HashSet::new();
        value.walk(&mut |o| targets.extend(pointee(o.get("target"))));
        if let Value::Obj(lanes) = value
            && let Some(empty) = without_lanes(lanes, &targets)
        {
            *value = Value::Obj(empty);
        }
    }
}
