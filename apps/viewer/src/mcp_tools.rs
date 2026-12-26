//! The MCP server's tools (`crate::mcp`): the table the client is shown, what the tools
//! share, and the ones that read the project. A tool changes the project only by calling
//! what the UI calls for the same action; adding one is an entry in [`tools`], a
//! function and a test (`mcp_tests.rs`).

use crate::App;
use crate::layout::Edit;
use deckard_doc::{Chain, Target};
use deckard_model::{Note, Project, SlotInfo};
use serde_json::{Value, json};

/// A tool: what the client is told of it, and the function that runs it.
pub(crate) struct Tool {
    pub name: &'static str,
    pub description: &'static str,
    /// The JSON Schema of its arguments.
    pub schema: fn() -> Value,
    pub run: fn(&mut App, &Value) -> Result<Value, String>,
    /// The status line after it succeeds ("MCP: <label>"); none for a tool that only reads.
    pub label: Option<&'static str>,
}

#[path = "mcp_edit.rs"]
mod edit;
#[path = "mcp_export.rs"]
pub(crate) mod export;

/// What a `chain` argument is, for the schemas.
const CHAIN: &str =
    r#"Whose chain of instrument and effects: {"group": 0, "sound": 3} for a sound, {"group": 0} for a group, or "master"."#;

fn chain_schema() -> Value {
    json!({"description": CHAIN})
}

fn whole(description: &str) -> Value {
    json!({"type": "integer", "minimum": 0, "description": description})
}

fn note_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "sound": whole("The sound (pad) of the group that plays it, from 0."),
            "position": whole("Ticks from the pattern's start (960 per quarter note)."),
            "length": {"type": "integer", "minimum": 1, "description": "Ticks."},
            "pitch": {"type": "integer", "minimum": 0, "maximum": 127, "description": "MIDI note number. A drum sound plays at its own pitch on 60 unless its notes show another."},
            "velocity": {"type": "integer", "minimum": 1, "maximum": 127},
            "probability": {"type": "integer", "minimum": 0, "maximum": 100, "description": "Chance of playing, in percent (100 when left out)."},
        },
        "required": ["sound", "position", "length", "pitch", "velocity"],
    })
}

static TOOLS: &[Tool] = &[
    Tool {
        name: "get_project",
        description: "The open project: tempo, time signature, every group with its sounds, patterns and effects, the scenes and sections, what the user has focused in the app, and whether it is playing. Call this first.",
        schema: no_arguments,
        run: get_project,
        label: None,
    },
    Tool {
        name: "get_notes",
        description: "The notes of one pattern of a group, in time order. Each note names the sound (pad) that plays it.",
        schema: || {
            schema(
                json!({"group": whole("The group, from 0."), "pattern": whole("The pattern of the group, from 0."), "sound": whole("Only this sound's notes.")}),
                &["group", "pattern"],
            )
        },
        run: get_notes,
        label: None,
    },
    Tool {
        name: "get_chain",
        description: "The instrument and effects in a chain, in order, each with its knobs: page, label, field, value, range and the text the app shows for the value. Plug-ins are listed without knobs.",
        schema: || schema(json!({"chain": chain_schema()}), &["chain"]),
        run: get_chain,
        label: None,
    },
    Tool {
        name: "list_modules",
        description: "What add_module can add: DECKARD's effects and instruments, its own plug-ins and the installed plug-ins.",
        schema: no_arguments,
        run: list_modules,
        label: None,
    },
    Tool {
        name: "add_group",
        description: "Add an empty group (16 empty sounds) after the last one. Returns its index.",
        schema: || schema(json!({"name": {"type": "string"}}), &[]),
        run: edit::add_group,
        label: Some("Add Group"),
    },
    Tool {
        name: "rename",
        description: "Rename a group, a sound, a pattern or a scene.",
        schema: || {
            schema(
                json!({
                    "target": {"description": r#"{"group": 0}, {"group": 0, "sound": 3}, {"group": 0, "pattern": 1} or {"scene": 2}"#},
                    "name": {"type": "string"},
                }),
                &["target", "name"],
            )
        },
        run: edit::rename,
        label: Some("Rename"),
    },
    Tool {
        name: "add_pattern",
        description: "Add an empty pattern to a group. Returns its index. With `scene`, that scene plays it for the group.",
        schema: || {
            schema(
                json!({
                    "group": whole("The group, from 0."),
                    "name": {"type": "string"},
                    "length": {"type": "integer", "minimum": 240, "description": "Ticks (the app's default length when left out)."},
                    "scene": whole("A scene that should play it."),
                }),
                &["group"],
            )
        },
        run: edit::add_pattern,
        label: Some("New Pattern"),
    },
    Tool {
        name: "duplicate_pattern",
        description: "Copy a pattern, notes and all, as a new pattern of the same group. Returns the copy's index. The way to try a variation without losing the original. No scene plays the copy until assign_pattern says so, and it is named after the original unless `name` is given.",
        schema: || {
            schema(
                json!({"group": whole("The group, from 0."), "pattern": whole("The pattern to copy."), "name": {"type": "string"}}),
                &["group", "pattern"],
            )
        },
        run: edit::duplicate_pattern,
        label: Some("Duplicate Pattern"),
    },
    Tool {
        name: "set_pattern_length",
        description: "Set a pattern's length in ticks (3840 is one 4/4 bar).",
        schema: || {
            schema(
                json!({"group": whole("The group, from 0."), "pattern": whole("The pattern."), "length": {"type": "integer", "minimum": 240}}),
                &["group", "pattern", "length"],
            )
        },
        run: edit::set_pattern_length,
        label: Some("Pattern Length"),
    },
    Tool {
        name: "edit_notes",
        description: "Change one pattern's notes in one step: first `clear` removes every note in a range (of one sound, or of all), then `remove` removes the notes given (as get_notes lists them), then `add` adds notes. Every note must start inside the pattern.",
        schema: || {
            schema(
                json!({
                    "group": whole("The group, from 0."),
                    "pattern": whole("The pattern."),
                    "clear": {
                        "type": "object",
                        "description": "Remove every note starting from `from` (0 when left out) up to but not at `to` (the pattern's end when left out), of `sound` (all sounds when left out).",
                        "properties": {"sound": whole("Only this sound's."), "from": whole("Ticks."), "to": whole("Ticks.")},
                    },
                    "remove": {"type": "array", "items": note_schema()},
                    "add": {"type": "array", "items": note_schema()},
                }),
                &["group", "pattern"],
            )
        },
        run: edit::edit_notes,
        label: Some("Edit Notes"),
    },
    Tool {
        name: "assign_pattern",
        description: "Choose the pattern a group plays in a scene, or none (leave `pattern` out).",
        schema: || {
            schema(
                json!({"scene": whole("The scene, from 0."), "group": whole("The group."), "pattern": whole("The pattern; none when left out.")}),
                &["scene", "group"],
            )
        },
        run: edit::assign_pattern,
        label: Some("Assign Pattern"),
    },
    Tool {
        name: "set_mixer",
        description: "Set a group's or a sound's level (in dB, 0 is unity, up to +10), pan (-1 left to 1 right) and mute. What is left out stays as it is.",
        schema: || {
            schema(
                json!({
                    "target": {"description": r#"{"group": 0} or {"group": 0, "sound": 3}"#},
                    "level_db": {"type": "number", "maximum": 10},
                    "pan": {"type": "number", "minimum": -1, "maximum": 1},
                    "mute": {"type": "boolean"},
                }),
                &["target"],
            )
        },
        run: edit::set_mixer,
        label: Some("Mixer"),
    },
    Tool {
        name: "set_tempo",
        description: "Set the project's tempo in beats per minute.",
        schema: || schema(json!({"bpm": {"type": "number", "minimum": 5, "maximum": 999}}), &["bpm"]),
        run: edit::set_tempo,
        label: Some("Tempo"),
    },
    Tool {
        name: "add_module",
        description: "Add an instrument, an effect or a plug-in (a name from list_modules) to a chain. An instrument goes first on a sound that has none; an effect goes at `at`, the chain's end when left out. Returns the slot it is in.",
        schema: || {
            schema(
                json!({"chain": chain_schema(), "module": {"type": "string"}, "at": whole("The slot it goes in, from 0.")}),
                &["chain", "module"],
            )
        },
        run: edit::add_module,
        label: Some("Add Module"),
    },
    Tool {
        name: "remove_module",
        description: "Remove the instrument or effect in a slot of a chain.",
        schema: || schema(json!({"chain": chain_schema(), "slot": whole("The slot, from 0.")}), &["chain", "slot"]),
        run: edit::remove_module,
        label: Some("Remove Module"),
    },
    Tool {
        name: "set_module",
        description: "Set knobs of a DECKARD instrument or effect by field (see get_chain), and switch it on or off (`active`: off is bypassed). A value outside a knob's range is brought into it; a choice takes its number or its name. Returns the knobs with the text the app now shows.",
        schema: || {
            schema(
                json!({
                    "chain": chain_schema(),
                    "slot": whole("The slot, from 0."),
                    "params": {"type": "object", "description": r#"Field to value, e.g. {"threshold": 0.3, "mode": "Feedback"}."#},
                    "active": {"type": "boolean"},
                }),
                &["chain", "slot"],
            )
        },
        run: edit::set_module,
        label: Some("Set Module"),
    },
    Tool {
        name: "transport",
        description: "Start or stop playback. Play a pattern (of a group), a scene, or the song; what is left out is what the user has focused.",
        schema: || {
            schema(
                json!({
                    "action": {"enum": ["play", "stop"]},
                    "what": {"enum": ["pattern", "scene", "song"], "description": "What to play (scene when left out)."},
                    "group": whole("For a pattern: its group."),
                    "pattern": whole("For a pattern: which."),
                    "scene": whole("For a scene: which."),
                }),
                &["action"],
            )
        },
        run: export::transport,
        label: None,
    },
    Tool {
        name: "undo",
        description: "Undo the last change to the project (the app's Undo), whoever made it. Returns what was undone.",
        schema: no_arguments,
        run: export::undo,
        label: None,
    },
    Tool {
        name: "redo",
        description: "Redo the change last undone. Returns what was redone.",
        schema: no_arguments,
        run: export::redo,
        label: None,
    },
    Tool {
        name: "export",
        description: "Write the project out as files for another program (such as Ableton Live): `audio` renders stems (one file per group or per sound, or the master mix), `midi` writes one MIDI file with a track per sound. Both start at the same point, so they line up at bar 1. Waits for the render and returns the files written, with any warnings.",
        schema: || {
            schema(
                json!({
                    "kind": {"enum": ["audio", "midi"]},
                    "source": {"enum": ["master", "groups", "sounds"], "description": "For audio: what each file holds (groups when left out)."},
                    "range": {"description": r#""song" (the whole arrangement) or {"scene": 2}. Left out: the song if the project has sections, else the focused scene."#},
                    "folder": {"type": "string", "description": "An absolute path to write into (made if missing). Left out: beside the project, or Music/DECKARD."},
                }),
                &["kind"],
            )
        },
        run: export::export,
        label: None,
    },
];

pub(crate) fn tools() -> &'static [Tool] {
    TOOLS
}

pub(crate) fn no_arguments() -> Value {
    json!({"type": "object", "properties": {}, "additionalProperties": false})
}

/// An object schema of `properties`, those in `required` needed.
pub(crate) fn schema(properties: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": properties, "required": required, "additionalProperties": false})
}

/// The open project, or the error every tool but `get_project` gives without one.
pub(crate) fn doc(app: &App) -> Result<deckard_doc::Shared, String> {
    app.doc.clone().ok_or_else(|| "no project is open".to_string())
}

/// Argument `key` as an index.
pub(crate) fn index(args: &Value, key: &str) -> Result<usize, String> {
    opt_index(args, key)?.ok_or_else(|| format!("missing `{key}`"))
}

pub(crate) fn opt_index(args: &Value, key: &str) -> Result<Option<usize>, String> {
    match args.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => match v.as_u64() {
            Some(n) if n <= MAX_TICKS as u64 => Ok(Some(n as usize)),
            Some(_) => Err(format!("`{key}` is too large")),
            None => Err(format!("`{key}` must be a whole number, 0 or more")),
        },
    }
}

/// The most ticks a position or a length may be (about 26,000 bars): past any song, and
/// far inside what the arithmetic downstream holds.
pub(crate) const MAX_TICKS: i64 = 100_000_000;

/// The shortest pattern the document keeps (a sixteenth note).
pub(crate) const MIN_PATTERN: i64 = 240;

/// Argument `key` as a pattern's length in ticks, when given.
pub(crate) fn pattern_length(args: &Value, key: &str) -> Result<Option<i64>, String> {
    match opt_index(args, key)?.map(|l| l as i64) {
        Some(l) if !(MIN_PATTERN..=MAX_TICKS).contains(&l) => Err(format!("`{key}` must be from {MIN_PATTERN} to {MAX_TICKS} ticks")),
        l => Ok(l),
    }
}

/// Argument `key` as a chain: `{"group": g, "sound": s}`, `{"group": g}` or `"master"`.
pub(crate) fn chain(args: &Value, key: &str) -> Result<Chain, String> {
    const FORM: &str = r#"{"group": g, "sound": s}, {"group": g} or "master""#;
    match args.get(key) {
        None | Some(Value::Null) => Err(format!("missing `{key}`: {FORM}")),
        Some(Value::String(s)) if s == "master" => Ok(Chain::Master),
        Some(c @ Value::Object(_)) => Ok(match (index(c, "group")?, opt_index(c, "sound")?) {
            (g, Some(s)) => Chain::Sound(g, s),
            (g, None) => Chain::Group(g),
        }),
        Some(_) => Err(format!("`{key}` must be {FORM}")),
    }
}

/// A stored level (0..1, 0.75 = unity) in dB, as the mixer shows it (−100 for silence).
pub(crate) fn db(level: f64) -> f64 {
    let d = deckard_model::level_db(level);
    if d.is_finite() { ((d * 100.0).round() / 100.0).max(-100.0) + 0.0 } else { -100.0 }
}

/// A chain in brief: its modules' names, in order.
fn modules(slots: &[SlotInfo]) -> Vec<&str> {
    slots.iter().map(|s| if s.name.is_empty() { s.module.as_str() } else { s.name.as_str() }).collect()
}

pub(crate) fn pattern_name(p: &Project, g: usize, pi: usize) -> String {
    let pat = &p.groups[g].patterns[pi];
    if pat.name.is_empty() { format!("Pattern {}", pat.slot + 1) } else { pat.name.clone() }
}

fn get_project(app: &mut App, _: &Value) -> Result<Value, String> {
    let Some(doc) = app.doc.clone() else { return Ok(json!({"open": false})) };
    let doc = doc.borrow();
    let p = doc.project();
    let groups: Vec<Value> = p
        .groups
        .iter()
        .enumerate()
        .map(|(g, group)| {
            let sounds: Vec<Value> = group
                .sounds
                .iter()
                .enumerate()
                .map(|(s, sound)| {
                    let mut o = json!({
                        "index": s,
                        "name": if sound.name.is_empty() { format!("Sound {}", s + 1) } else { sound.name.clone() },
                        "level_db": db(sound.level),
                        "pan": sound.pan,
                        "muted": sound.muted,
                        "chain": modules(&sound.slots),
                    });
                    if let Some(a) = &sound.audio {
                        o["audio"] = json!(format!("an Audio module with {} recorded take(s): audio, not notes", a.takes.len()));
                    }
                    o
                })
                .collect();
            let patterns: Vec<Value> = group
                .patterns
                .iter()
                .enumerate()
                .map(|(pi, pat)| {
                    let mut o = json!({"index": pi, "name": pattern_name(p, g, pi), "length": pat.length, "notes": pat.notes.len()});
                    if !pat.audio.is_empty() {
                        o["audio_takes"] = json!(pat.audio.iter().map(|c| json!({"sound": c.sound, "take": c.take})).collect::<Vec<_>>());
                    }
                    o
                })
                .collect();
            json!({
                "index": g,
                "label": deckard_engine::export::group_index(g),
                "name": crate::layout::group_name(p, g),
                "level_db": db(group.level),
                "pan": group.pan,
                "muted": group.muted,
                "chain": modules(&group.slots),
                "sounds": sounds,
                "patterns": patterns,
            })
        })
        .collect();
    let scenes: Vec<Value> = p
        .scenes
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let plays: Vec<Value> = s.patterns.iter().map(|(g, pi)| json!({"group": g, "pattern": pi})).collect();
            let mut o =
                json!({"index": i, "name": if s.name.is_empty() { format!("Scene {}", i + 1) } else { s.name.clone() }, "patterns": plays});
            if let Some(t) = s.tempo {
                o["tempo"] = json!(t);
            }
            o
        })
        .collect();
    let sections: Vec<Value> =
        p.sections.iter().enumerate().map(|(i, s)| json!({"index": i, "scene": s.scene, "length": s.length})).collect();
    let playing = app.playhead().map(|h| match h.mode {
        crate::Mode::Arrangement => json!({"what": "song"}),
        crate::Mode::Scene(s) => json!({"what": "scene", "scene": s}),
        crate::Mode::Pattern(g, pi) => json!({"what": "pattern", "group": g, "pattern": pi}),
    });
    Ok(json!({
        "open": true,
        "name": app.project_name(),
        "tempo": p.tempo,
        "time_signature": format!("{}/{}", p.numerator, p.denominator),
        "ticks_per_quarter": deckard_model::PPQ,
        "ticks_per_bar": p.bar_length(),
        "master": {"level_db": db(p.master_level), "pan": p.master_pan, "chain": modules(&p.master_slots)},
        "groups": groups,
        "scenes": scenes,
        "sections": sections,
        "focus": {"group": app.group, "sound": app.sound, "pattern": app.pattern, "scene": app.scene},
        "transport": {"playing": playing.is_some(), "mode": playing},
    }))
}

/// Group `g` of the project, or what is wrong with `g`.
pub(crate) fn group(p: &Project, g: usize) -> Result<&deckard_model::Group, String> {
    p.groups.get(g).ok_or_else(|| format!("no group {g}: the project has {} (0 to {})", p.groups.len(), p.groups.len().saturating_sub(1)))
}

/// Pattern `pi` of group `g`.
pub(crate) fn pattern(p: &Project, g: usize, pi: usize) -> Result<&deckard_model::Pattern, String> {
    let n = group(p, g)?.patterns.len();
    p.groups[g].patterns.get(pi).ok_or_else(|| format!("no pattern {pi} in group {g}: it has {n} (get_project lists them)"))
}

/// Checks that group `g` has a sound `s`.
pub(crate) fn sound(p: &Project, g: usize, s: usize) -> Result<(), String> {
    let n = group(p, g)?.sounds.len();
    if s < n { Ok(()) } else { Err(format!("no sound {s} in group {g}: it has {n} (0 to {})", n.saturating_sub(1))) }
}

pub(crate) fn note_json(n: &Note) -> Value {
    json!({"sound": n.sound, "position": n.position, "length": n.length, "pitch": n.pitch, "velocity": n.velocity, "probability": n.probability})
}

/// A note from its JSON, each field within its range.
pub(crate) fn note_from(v: &Value) -> Result<Note, String> {
    let field = |key: &str, lo: i64, hi: i64, default: Option<i64>| -> Result<i64, String> {
        match (v.get(key).filter(|x| !x.is_null()), default) {
            (None, Some(d)) => Ok(d),
            (None, None) => Err(format!("a note without `{key}`: {v}")),
            (Some(x), _) => match x.as_i64().or_else(|| x.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64)) {
                Some(n) if (lo..=hi).contains(&n) => Ok(n),
                _ if hi == i64::MAX => Err(format!("a note's `{key}` must be a whole number, {lo} or more: {v}")),
                _ => Err(format!("a note's `{key}` must be a whole number from {lo} to {hi}: {v}")),
            },
        }
    };
    Ok(Note {
        sound: field("sound", 0, i64::MAX, None)? as usize,
        position: field("position", 0, MAX_TICKS, None)?,
        length: field("length", 1, MAX_TICKS, None)?,
        pitch: field("pitch", 0, 127, None)?,
        velocity: field("velocity", 1, 127, None)?,
        probability: field("probability", 0, 100, Some(100))?,
        ..Default::default()
    })
}

fn get_notes(app: &mut App, args: &Value) -> Result<Value, String> {
    let doc = doc(app)?;
    let doc = doc.borrow();
    let p = doc.project();
    let (g, pi, only) = (index(args, "group")?, index(args, "pattern")?, opt_index(args, "sound")?);
    let pat = pattern(p, g, pi)?;
    if let Some(s) = only {
        sound(p, g, s)?;
    }
    let mut notes: Vec<&Note> = pat.notes.iter().filter(|n| only.is_none_or(|s| n.sound == s)).collect();
    notes.sort_by_key(|n| (n.position, n.sound, n.pitch));
    let mut out = json!({
        "name": pattern_name(p, g, pi),
        "length": pat.length,
        "notes": notes.into_iter().map(note_json).collect::<Vec<_>>(),
    });
    if !pat.audio.is_empty() {
        out["audio"] = json!("this pattern also plays recorded audio takes, which these tools can't change yet");
    }
    Ok(out)
}

/// What kind of knob it is: how a value given for it is brought to one it can hold.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum KnobKind {
    Continuous,
    Whole,
    Switch,
}

/// A knob of an internal module, as the app shows it.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct KnobInfo {
    pub page: String,
    pub label: String,
    pub field: &'static str,
    pub value: f64,
    pub min: f64,
    pub max: f64,
    pub text: String,
    pub kind: KnobKind,
    /// A choice's names, by value.
    pub options: &'static [&'static str],
}

/// What a slot's parameters are edited as.
pub(crate) fn slot_target(c: Chain, slot: usize) -> Target {
    match c {
        Chain::Sound(g, s) => Target::Module(g, s, slot),
        _ => Target::ChainModule(c, slot),
    }
}

/// The knobs of a slot's module, page by page, as the Control area shows them; none for
/// a module DECKARD has no pages for (a plug-in, the Sampler).
pub(crate) fn knobs(c: Chain, i: usize, slot: &SlotInfo) -> Option<Vec<KnobInfo>> {
    let pages = crate::module_ui::pages(&slot.module)?;
    let mut out: Vec<KnobInfo> = Vec::new();
    for (pi, name) in pages.iter().enumerate() {
        let page = match c {
            Chain::Sound(g, s) => crate::module_ui::page(slot, g, s, i, pi),
            _ => crate::module_ui::page_for(slot, Target::ChainModule(c, i), pi),
        };
        for (label, text, _, edit) in page.slots.into_iter().flatten() {
            let (field, value, min, max, kind, options): (_, _, _, _, _, &'static [&'static str]) = match edit {
                Some(Edit::Param(_, f, lo, hi, d) | Edit::Log(_, f, lo, hi, d)) => {
                    (f, slot.param(f).unwrap_or(d), lo, hi, KnobKind::Continuous, &[])
                }
                Some(Edit::Int(_, f, lo, hi, d)) => (f, slot.param(f).unwrap_or(d), lo, hi, KnobKind::Whole, &[]),
                Some(Edit::Toggle(_, f, on)) => (f, on as u8 as f64, 0.0, 1.0, KnobKind::Switch, &[]),
                Some(Edit::Choice(_, f, options, at, _)) => {
                    (f, at as f64, 0.0, options.len().saturating_sub(1) as f64, KnobKind::Whole, options)
                }
                _ => continue,
            };
            if out.iter().any(|k| k.field == field) {
                continue;
            }
            out.push(KnobInfo {
                page: name.to_string(),
                label: label.to_string(),
                field,
                value,
                min: min.min(max),
                max: max.max(min),
                text,
                kind,
                options,
            });
        }
    }
    Some(out)
}

pub(crate) fn knobs_json(knobs: &[KnobInfo]) -> Value {
    let one = |k: &KnobInfo| {
        let mut o =
            json!({"page": k.page, "label": k.label, "field": k.field, "value": k.value, "min": k.min, "max": k.max, "text": k.text});
        if !k.options.is_empty() {
            o["options"] = json!(k.options);
        }
        if k.kind == KnobKind::Switch {
            o["switch"] = json!(true);
        }
        o
    };
    Value::Array(knobs.iter().map(one).collect())
}

/// The slots of chain `c`, or what is wrong with `c`.
pub(crate) fn chain_slots(doc: &deckard_doc::Document, c: Chain) -> Result<Vec<SlotInfo>, String> {
    let p = doc.project();
    match c {
        Chain::Sound(g, s) => sound(p, g, s)?,
        Chain::Group(g) => drop(group(p, g)?),
        Chain::Master => {}
    }
    doc.chain_slots(c).map(<[SlotInfo]>::to_vec).ok_or_else(|| "no such chain".to_string())
}

pub(crate) fn slot_json(c: Chain, i: usize, slot: &SlotInfo) -> Value {
    let mut o = json!({"slot": i, "module": slot.module, "name": if slot.name.is_empty() { &slot.module } else { &slot.name }, "active": slot.active});
    match knobs(c, i, slot) {
        Some(k) => o["knobs"] = knobs_json(&k),
        None => {
            o["knobs"] = Value::Null;
            o["note"] = json!(if slot.plugin.is_some() {
                "a plug-in: its knobs can't be read or set through these tools yet"
            } else {
                "its settings can't be read or set through these tools yet"
            });
        }
    }
    o
}

fn get_chain(app: &mut App, args: &Value) -> Result<Value, String> {
    let c = chain(args, "chain")?;
    let doc = doc(app)?;
    let slots = chain_slots(&doc.borrow(), c)?;
    Ok(json!({"slots": slots.iter().enumerate().map(|(i, s)| slot_json(c, i, s)).collect::<Vec<_>>()}))
}

/// Something add_module can add, and the names it goes by.
pub(crate) enum Addable {
    Effect(&'static str),
    Instrument(&'static str),
    Plugin(Box<deckard_plugins::scan::Entry>),
}

/// Everything add_module can add: the name shown for it, and what it is.
pub(crate) fn addables(app: &App) -> Vec<(String, Addable)> {
    let mut out = Vec::new();
    for (class, _) in deckard_model::INTERNAL_EFFECTS {
        out.push((class.to_string(), Addable::Effect(class)));
    }
    for class in deckard_model::INTERNAL_INSTRUMENTS {
        out.push((class.to_string(), Addable::Instrument(class)));
    }
    for c in deckard_plugins::native::CLASSES {
        out.push((c.name.to_string(), Addable::Plugin(Box::new(crate::layout::native_entry(c)))));
    }
    for e in &app.catalog.entries {
        out.push((e.name.clone(), Addable::Plugin(Box::new(e.clone()))));
    }
    out
}

fn list_modules(app: &mut App, _: &Value) -> Result<Value, String> {
    let (mut effects, mut instruments, mut plugins) = (Vec::new(), Vec::new(), Vec::new());
    let natives = deckard_plugins::native::CLASSES.len();
    let all = addables(app);
    let first_installed = all.len() - app.catalog.entries.len();
    for (i, (name, what)) in all.iter().enumerate() {
        match what {
            Addable::Effect(class) => effects.push(json!({"name": name, "shown_as": deckard_model::module_label(class)})),
            Addable::Instrument(class) => instruments.push(json!({"name": name, "shown_as": deckard_model::module_label(class)})),
            Addable::Plugin(e) => plugins.push(json!({
                "name": name,
                "kind": if e.instrument { "instrument" } else { "effect" },
                "format": if i < first_installed { "DECKARD" } else { e.kind.label() },
                "vendor": e.vendor,
            })),
        }
    }
    debug_assert!(plugins.len() >= natives);
    Ok(json!({
        "effects": effects,
        "instruments": instruments,
        "plugins": plugins,
        "note": "The knobs of effects and instruments can be set with set_module. Plug-ins are added at their default settings and their knobs can't be set through these tools yet.",
    }))
}
