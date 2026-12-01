//! The MCP server's tools (`crate::mcp`): the table the client is shown, what the tools
//! share, and the ones that read the project. A tool changes the project only by calling
//! what the UI calls for the same action; adding one is an entry in [`tools`], a
//! function and a test (`mcp_tests.rs`).

use crate::App;
use deckard_doc::Chain;
use deckard_model::{Project, SlotInfo};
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

pub(crate) fn tools() -> &'static [Tool] {
    &[Tool {
        name: "get_project",
        description: "The open project: tempo, time signature, every group with its sounds, patterns and effects, the scenes and sections, what the user has focused in the app, and whether it is playing. Call this first.",
        schema: no_arguments,
        run: get_project,
        label: None,
    }]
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
        Some(v) => v.as_u64().map(|n| Some(n as usize)).ok_or_else(|| format!("`{key}` must be a whole number, 0 or more")),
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
    if d.is_finite() { ((d * 100.0).round() / 100.0).max(-100.0) } else { -100.0 }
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
