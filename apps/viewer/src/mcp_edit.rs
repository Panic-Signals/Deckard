//! The MCP server's tools that change the project (`crate::mcp_tools`). Each is one undo
//! step, made of the `Document` calls the UI makes for the same action; one that fails
//! has changed nothing (`Document::transaction` takes its edits back).

use super::{
    Addable, KnobKind, addables, chain, chain_slots, doc, group, index, knobs, knobs_json, note_from, opt_index, pattern, slot_target,
    sound,
};
use crate::App;
use deckard_doc::{Chain, Document, NewModule, Target};
use deckard_model::Note;
use mxprj::decode::Value as Stored;
use serde_json::{Value, json};

/// Run `f`'s edits as one undo step labelled `label`.
fn step(app: &App, label: &str, f: impl FnOnce(&mut Document) -> Result<(), String>) -> Result<(), String> {
    doc(app)?.borrow_mut().transaction(label, f)
}

fn text<'a>(args: &'a Value, key: &str) -> Result<Option<&'a str>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s)),
        Some(_) => Err(format!("`{key}` must be text")),
    }
}

fn number(args: &Value, key: &str) -> Result<Option<f64>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => v.as_f64().filter(|f| f.is_finite()).map(Some).ok_or_else(|| format!("`{key}` must be a number")),
    }
}

pub(super) fn add_group(app: &mut App, args: &Value) -> Result<Value, String> {
    let name = text(args, "name")?;
    let mut made = 0;
    step(app, "Add Group", |d| {
        made = d.add_group()?;
        match name {
            Some(n) => d.rename(Target::Group(made), n),
            None => Ok(()),
        }
    })?;
    Ok(json!({"group": made, "label": deckard_engine::export::group_index(made)}))
}

pub(super) fn rename(app: &mut App, args: &Value) -> Result<Value, String> {
    const FORM: &str = r#"`target` must be {"group": g}, {"group": g, "sound": s}, {"group": g, "pattern": p} or {"scene": n}"#;
    let name = text(args, "name")?.ok_or("missing `name`")?;
    let t = args.get("target").filter(|t| t.is_object()).ok_or(FORM)?;
    let doc = doc(app)?;
    let target = {
        let d = doc.borrow();
        let p = d.project();
        match (opt_index(t, "group")?, opt_index(t, "sound")?, opt_index(t, "pattern")?, opt_index(t, "scene")?) {
            (Some(g), Some(s), None, None) => sound(p, g, s).map(|()| Target::Sound(g, s))?,
            (Some(g), None, Some(pi), None) => pattern(p, g, pi).map(|_| Target::Pattern(g, pi))?,
            (Some(g), None, None, None) => group(p, g).map(|_| Target::Group(g))?,
            (None, None, None, Some(s)) if s < p.scenes.len() => Target::Scene(s),
            (None, None, None, Some(s)) => return Err(format!("no scene {s}: the project has {}", p.scenes.len())),
            _ => return Err(FORM.into()),
        }
    };
    step(app, "Rename", |d| d.rename(target, name))?;
    Ok(json!({}))
}

pub(super) fn add_pattern(app: &mut App, args: &Value) -> Result<Value, String> {
    let (g, name, scene) = (index(args, "group")?, text(args, "name")?, opt_index(args, "scene")?);
    let length = opt_index(args, "length")?.map(|l| l as i64);
    if length == Some(0) {
        return Err("`length` must be at least 1 tick".into());
    }
    let doc = doc(app)?;
    let (count, default_length) = {
        let d = doc.borrow();
        let p = d.project();
        if scene.is_some_and(|s| s >= p.scenes.len()) {
            return Err(format!("no scene {}: the project has {}", scene.unwrap_or(0), p.scenes.len()));
        }
        (group(p, g)?.patterns.len(), app.default_pattern_length(p))
    };
    // As the app's New Pattern: like the focused pattern (its colour), the default length.
    let from = if g == app.group { app.pattern } else { 0 };
    let mut made = 0;
    step(app, "New Pattern", |d| {
        made = d.add_pattern(g, from, name.unwrap_or(&format!("Pattern {}", count + 1)))?;
        d.set_pattern_length(g, made, length.unwrap_or(default_length))?;
        match scene {
            Some(s) => d.assign_pattern(s, g, Some(made)),
            None => Ok(()),
        }
    })?;
    Ok(json!({"pattern": made}))
}

pub(super) fn duplicate_pattern(app: &mut App, args: &Value) -> Result<Value, String> {
    let (g, pi, name) = (index(args, "group")?, index(args, "pattern")?, text(args, "name")?);
    pattern(doc(app)?.borrow().project(), g, pi)?;
    let mut made = 0;
    step(app, "Duplicate Pattern", |d| {
        made = d.duplicate_pattern(g, pi)?;
        match name {
            Some(n) => d.rename(Target::Pattern(g, made), n),
            None => Ok(()),
        }
    })?;
    Ok(json!({"pattern": made}))
}

pub(super) fn set_pattern_length(app: &mut App, args: &Value) -> Result<Value, String> {
    let (g, pi, length) = (index(args, "group")?, index(args, "pattern")?, index(args, "length")?);
    if length == 0 {
        return Err("`length` must be at least 1 tick".into());
    }
    pattern(doc(app)?.borrow().project(), g, pi)?;
    step(app, "Pattern Length", |d| d.set_pattern_length(g, pi, length as i64))?;
    Ok(json!({}))
}

/// Whether two notes are the same as a client sees them (it can't name the rest).
fn same(a: &Note, b: &Note) -> bool {
    (a.sound, a.position, a.length, a.pitch, a.velocity, a.probability)
        == (b.sound, b.position, b.length, b.pitch, b.velocity, b.probability)
}

fn notes_of(args: &Value, key: &str) -> Result<Vec<Note>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(list)) => list.iter().map(note_from).collect(),
        Some(_) => Err(format!("`{key}` must be a list of notes")),
    }
}

pub(super) fn edit_notes(app: &mut App, args: &Value) -> Result<Value, String> {
    let (g, pi) = (index(args, "group")?, index(args, "pattern")?);
    let (asked, add) = (notes_of(args, "remove")?, notes_of(args, "add")?);
    let doc = doc(app)?;
    let (remove, after) = {
        let d = doc.borrow();
        let p = d.project();
        let pat = pattern(p, g, pi)?;
        // What goes: the range cleared, then the notes named (each one in the pattern).
        let mut going: Vec<usize> = Vec::new();
        match args.get("clear") {
            None | Some(Value::Null) => {}
            Some(c @ Value::Object(_)) => {
                let (only, from, to) =
                    (opt_index(c, "sound")?, opt_index(c, "from")?.unwrap_or(0) as i64, opt_index(c, "to")?.map(|t| t as i64));
                if let Some(s) = only {
                    sound(p, g, s)?;
                }
                let inside = |n: &Note| only.is_none_or(|s| n.sound == s) && n.position >= from && to.is_none_or(|t| n.position < t);
                going.extend(pat.notes.iter().enumerate().filter(|(_, n)| inside(n)).map(|(i, _)| i));
            }
            Some(_) => return Err("`clear` must be an object: {\"sound\": s, \"from\": ticks, \"to\": ticks}, each optional".into()),
        }
        for r in &asked {
            // A note in the cleared range goes with it; else it must be there to remove.
            match pat.notes.iter().enumerate().find(|(i, n)| same(n, r) && !going.contains(i)) {
                Some((i, _)) => going.push(i),
                None if pat.notes.iter().any(|n| same(n, r)) => {}
                None => return Err(format!("no such note to remove in pattern {pi} of group {g}: {}", super::note_json(r))),
            }
        }
        for n in &add {
            sound(p, g, n.sound)?;
            if n.position >= pat.length {
                return Err(format!(
                    "a note starts at {} but the pattern is {} ticks long (set_pattern_length makes it longer): {}",
                    n.position,
                    pat.length,
                    super::note_json(n)
                ));
            }
        }
        let remove: Vec<Note> = going.iter().map(|&i| pat.notes[i]).collect();
        (remove, pat.notes.len() - going.len() + add.len())
    };
    if remove.is_empty() && add.is_empty() {
        return Ok(json!({"notes": after, "changed": false}));
    }
    step(app, "Edit Notes", |d| d.edit_notes("Edit Notes", g, pi, &remove, &add))?;
    Ok(json!({"notes": after, "removed": remove.len(), "added": add.len()}))
}

pub(super) fn assign_pattern(app: &mut App, args: &Value) -> Result<Value, String> {
    let (scene, g, pi) = (index(args, "scene")?, index(args, "group")?, opt_index(args, "pattern")?);
    {
        let doc = doc(app)?;
        let d = doc.borrow();
        let p = d.project();
        if scene >= p.scenes.len() {
            return Err(format!("no scene {scene}: the project has {}", p.scenes.len()));
        }
        match pi {
            Some(pi) => drop(pattern(p, g, pi)?),
            None => drop(group(p, g)?),
        }
    }
    step(app, "Assign Pattern", |d| d.assign_pattern(scene, g, pi))?;
    Ok(json!({}))
}

pub(super) fn set_mixer(app: &mut App, args: &Value) -> Result<Value, String> {
    const FORM: &str = r#"`target` must be {"group": g} or {"group": g, "sound": s}"#;
    let t = args.get("target").filter(|t| t.is_object()).ok_or(FORM)?;
    let target = {
        let doc = doc(app)?;
        let d = doc.borrow();
        match (index(t, "group")?, opt_index(t, "sound")?) {
            (g, Some(s)) => sound(d.project(), g, s).map(|()| Target::Sound(g, s))?,
            (g, None) => group(d.project(), g).map(|_| Target::Group(g))?,
        }
    };
    let mut edits: Vec<(Target, &str, Stored)> = Vec::new();
    if let Some(db) = number(args, "level_db")? {
        edits.push((target, "level", Stored::Float(deckard_model::level_from_db(db.min(10.0)))));
    }
    if let Some(pan) = number(args, "pan")? {
        edits.push((target, "pan", Stored::Float(pan.clamp(-1.0, 1.0))));
    }
    match args.get("mute") {
        None | Some(Value::Null) => {}
        Some(Value::Bool(m)) => edits.push((target, "mute", Stored::Int(*m as i64))),
        Some(_) => return Err("`mute` must be true or false".into()),
    }
    if edits.is_empty() {
        return Err("nothing to set: give `level_db`, `pan` or `mute`".into());
    }
    step(app, "Mixer", |d| d.set_many("Mixer", &edits))?;
    Ok(json!({}))
}

pub(super) fn set_tempo(app: &mut App, args: &Value) -> Result<Value, String> {
    let bpm = number(args, "bpm")?.ok_or("missing `bpm`")?;
    if !(5.0..=999.0).contains(&bpm) {
        return Err("`bpm` must be from 5 to 999".into());
    }
    step(app, "Tempo", |d| d.set_tempo(bpm))?;
    Ok(json!({"tempo": bpm}))
}

/// How far apart two names are (edits to turn one into the other).
fn distance(a: &str, b: &str) -> usize {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut last = row[0];
        row[0] = i + 1;
        for (j, y) in b.iter().enumerate() {
            let next = (last + (x != y) as usize).min(row[j] + 1).min(row[j + 1] + 1);
            last = std::mem::replace(&mut row[j + 1], next);
        }
    }
    row[b.len()]
}

/// The addable called `name` (its name or the label shown for it, in any case), or an
/// error naming the nearest ones.
fn addable(app: &App, name: &str) -> Result<(String, Addable), String> {
    let want = name.trim().to_lowercase();
    let mut all = addables(app);
    let is = |n: &str, what: &Addable| {
        let shown = match what {
            Addable::Effect(c) | Addable::Instrument(c) => deckard_model::module_label(c).to_lowercase(),
            Addable::Plugin(_) => String::new(),
        };
        n.to_lowercase() == want || shown == want
    };
    if let Some(i) = all.iter().position(|(n, what)| is(n, what)) {
        return Ok(all.swap_remove(i));
    }
    let mut near: Vec<(usize, &str)> = all.iter().map(|(n, _)| (distance(&n.to_lowercase(), &want), n.as_str())).collect();
    near.sort();
    let names: Vec<&str> = near.iter().take(5).map(|(_, n)| *n).collect();
    Err(format!("nothing called \"{name}\" can be added. Nearest: {}. list_modules has them all.", names.join(", ")))
}

pub(super) fn add_module(app: &mut App, args: &Value) -> Result<Value, String> {
    let c = chain(args, "chain")?;
    let name = text(args, "module")?.ok_or("missing `module`")?;
    let slots = chain_slots(&doc(app)?.borrow(), c)?;
    let (shown, what) = addable(app, name)?;
    let (module, instrument) = match what {
        Addable::Effect(class) => (NewModule::Effect(class), false),
        Addable::Instrument(class) => {
            let defaults = deckard_engine::synth::defaults(class).unwrap_or_default();
            (
                NewModule::Instrument { class: class.to_string(), params: defaults.into_iter().map(|(k, v)| (k.to_string(), v)).collect() },
                true,
            )
        }
        Addable::Plugin(e) => match e.maschine_id() {
            Some(id) => (NewModule::Plugin { id, name: e.name.clone(), chunk: Vec::new() }, e.instrument),
            None => return Err(format!("{} plug-ins can't be hosted yet", e.kind.label())),
        },
    };
    let at = match (opt_index(args, "at")?, instrument) {
        (None, true) => 0,
        (None, false) => slots.len(),
        (Some(at), _) if at > slots.len() => {
            return Err(format!("`at` is {at} but the chain has {} slot(s): it can be 0 to {}", slots.len(), slots.len()));
        }
        (Some(at), _) => at,
    };
    // As the app: a sound has one instrument, in its first slot.
    if instrument && matches!(c, Chain::Sound(..)) && (at > 0 || slots.first().is_some_and(|x| x.is_instrument())) {
        return Err("a sound has one instrument, in its first slot: remove_module it first, or pick a sound with none".into());
    }
    let label = match &module {
        NewModule::Plugin { .. } => "Load Plug-in",
        NewModule::Effect(_) => "Load Effect",
        _ => "Load Module",
    };
    step(app, label, |d| {
        d.add_slot_in(c, at, &module)?;
        // As the app: a sound takes its new instrument's name.
        if let (Chain::Sound(g, s), true) = (c, instrument) {
            let name = d.project().groups[g].sounds[s].slots[0].name.clone();
            d.rename(Target::Sound(g, s), &name)?;
        }
        Ok(())
    })?;
    Ok(json!({"slot": at, "module": shown}))
}

pub(super) fn remove_module(app: &mut App, args: &Value) -> Result<Value, String> {
    let (c, at) = (chain(args, "chain")?, index(args, "slot")?);
    let slots = chain_slots(&doc(app)?.borrow(), c)?;
    if at >= slots.len() {
        return Err(format!("no slot {at}: the chain has {}", slots.len()));
    }
    step(app, "Remove Module", |d| d.remove_slot_in(c, at))?;
    Ok(json!({}))
}

pub(super) fn set_module(app: &mut App, args: &Value) -> Result<Value, String> {
    let (c, at) = (chain(args, "chain")?, index(args, "slot")?);
    let slots = chain_slots(&doc(app)?.borrow(), c)?;
    let slot = slots.get(at).ok_or_else(|| format!("no slot {at}: the chain has {}", slots.len()))?;
    let active = match args.get("active") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(a)) => Some(*a),
        Some(_) => return Err("`active` must be true or false".into()),
    };
    let params = match args.get("params") {
        None | Some(Value::Null) => None,
        Some(Value::Object(m)) if m.is_empty() => None,
        Some(Value::Object(m)) => Some(m),
        Some(_) => return Err("`params` must be an object of field to value".into()),
    };
    let mut edits: Vec<(Target, &str, Stored)> = Vec::new();
    if let Some(params) = params {
        let Some(known) = knobs(c, at, slot) else {
            let why = if slot.plugin.is_some() { "a plug-in's knobs" } else { "this module's settings" };
            return Err(format!("{why} can't be set through these tools yet ({})", slot.name));
        };
        for (field, value) in params {
            let Some(k) = known.iter().find(|k| k.field == field) else {
                let fields: Vec<&str> = known.iter().map(|k| k.field).collect();
                return Err(format!("{} has no field `{field}`. Its fields: {}", slot.module, fields.join(", ")));
            };
            let named = value.as_str().and_then(|name| k.options.iter().position(|o| o.eq_ignore_ascii_case(name)));
            let v = match (value.as_f64().filter(|f| f.is_finite()), named, value.as_bool()) {
                (Some(v), ..) => v,
                (None, Some(i), _) => i as f64,
                (None, None, Some(on)) if k.kind == KnobKind::Switch => on as u8 as f64,
                _ if !k.options.is_empty() => {
                    return Err(format!("`{field}` must be one of {} (or its number from 0)", k.options.join(", ")));
                }
                _ => return Err(format!("`{field}` must be a number from {} to {}", k.min, k.max)),
            };
            let v = v.clamp(k.min, k.max);
            let v = if k.kind == KnobKind::Continuous { v } else { v.round() };
            edits.push((slot_target(c, at), k.field, Stored::Float(v)));
        }
    }
    if edits.is_empty() && active.is_none() {
        return Err("nothing to set: give `params` or `active`".into());
    }
    step(app, "Effect Parameter", |d| {
        if !edits.is_empty() {
            d.set_many("Effect Parameter", &edits)?;
        }
        match active {
            Some(a) => d.set_slot_active_in(c, at, a),
            None => Ok(()),
        }
    })?;
    let slots = chain_slots(&doc(app)?.borrow(), c)?;
    Ok(json!({"active": slots[at].active, "knobs": knobs(c, at, &slots[at]).map(|k| knobs_json(&k))}))
}
