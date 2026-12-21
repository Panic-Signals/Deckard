//! The MCP server's tools that aren't edits (`crate::mcp_tools`): the transport, Undo
//! and Redo, and exporting the project as audio stems and MIDI for another program.

use super::{doc, group, opt_index, pattern};
use crate::export::{self as panel, Offline, Source, Where};
use crate::{App, Mode};
use serde_json::{Value, json};
use std::path::PathBuf;

pub(super) fn transport(app: &mut App, args: &Value) -> Result<Value, String> {
    let doc = doc(app)?;
    match args.get("action").and_then(Value::as_str) {
        Some("stop") => {
            app.stop();
            Ok(json!({"playing": false}))
        }
        Some("play") => {
            let mode = {
                let d = doc.borrow();
                let p = d.project();
                match args.get("what").and_then(Value::as_str).unwrap_or("scene") {
                    "song" => Mode::Arrangement,
                    "scene" => {
                        let s = opt_index(args, "scene")?.unwrap_or(app.scene);
                        if s >= p.scenes.len() {
                            return Err(format!("no scene {s}: the project has {}", p.scenes.len()));
                        }
                        Mode::Scene(s)
                    }
                    "pattern" => {
                        let g = opt_index(args, "group")?.unwrap_or(app.group);
                        let pi = opt_index(args, "pattern")?.unwrap_or(if g == app.group { app.pattern } else { 0 });
                        group(p, g)?;
                        pattern(p, g, pi)?;
                        Mode::Pattern(g, pi)
                    }
                    other => return Err(format!("`what` is \"{other}\": it must be \"pattern\", \"scene\" or \"song\"")),
                }
            };
            app.play(mode);
            Ok(json!({"playing": true, "mode": mode_json(mode)}))
        }
        _ => Err("`action` must be \"play\" or \"stop\"".into()),
    }
}

pub(crate) fn mode_json(mode: Mode) -> Value {
    match mode {
        Mode::Arrangement => json!({"what": "song"}),
        Mode::Scene(s) => json!({"what": "scene", "scene": s}),
        Mode::Pattern(g, pi) => json!({"what": "pattern", "group": g, "pattern": pi}),
    }
}

pub(super) fn undo(app: &mut App, _: &Value) -> Result<Value, String> {
    let label = doc(app)?.borrow().undo_label().map(str::to_string).ok_or("nothing to undo")?;
    app.undo();
    Ok(json!({"undone": label}))
}

pub(super) fn redo(app: &mut App, _: &Value) -> Result<Value, String> {
    let label = doc(app)?.borrow().redo_label().map(str::to_string).ok_or("nothing to redo")?;
    app.redo();
    Ok(json!({"redone": label}))
}

/// An export asked for: done already (MIDI), or rendering in the background (audio).
pub(crate) enum Begun {
    Done(Value),
    Rendering(Offline<Vec<PathBuf>>, Vec<String>),
}

/// What a finished render answers: the files, and what to know about them.
pub(crate) fn rendered(result: Result<Vec<PathBuf>, String>, warnings: &[String]) -> Result<Value, String> {
    let files = result.map_err(|e| format!("can't export: {e}"))?;
    Ok(json!({"files": files.iter().map(|f| f.display().to_string()).collect::<Vec<_>>(), "warnings": warnings}))
}

/// Start the export `args` ask for. The Export panel's own settings are neither read
/// (but for the file format) nor changed.
pub(crate) fn begin(app: &mut App, args: &Value) -> Result<Begun, String> {
    let doc = doc(app)?;
    let kind = match args.get("kind").and_then(Value::as_str) {
        Some(k @ ("audio" | "midi")) => k,
        Some(other) => return Err(format!("`kind` is \"{other}\": it must be \"audio\" or \"midi\"")),
        None => return Err("`kind` must be \"audio\" or \"midi\"".into()),
    };
    let p = doc.borrow().project().clone();
    // The range: the song, or a scene.
    let scene = match args.get("range") {
        None | Some(Value::Null) if p.sections.is_empty() => Some(app.scene.min(p.scenes.len().saturating_sub(1))),
        None | Some(Value::Null) => None,
        Some(Value::String(s)) if s == "song" => None,
        Some(r @ Value::Object(_)) => match opt_index(r, "scene")? {
            Some(s) if s < p.scenes.len() => Some(s),
            Some(s) => return Err(format!("no scene {s}: the project has {}", p.scenes.len())),
            None => return Err("`range` must be \"song\" or {\"scene\": n}".into()),
        },
        Some(_) => return Err("`range` must be \"song\" or {\"scene\": n}".into()),
    };
    let folder = match args.get("folder") {
        None | Some(Value::Null) => app.export_folder(),
        Some(Value::String(f)) if std::path::Path::new(f).is_absolute() => PathBuf::from(f),
        Some(_) => return Err("`folder` must be an absolute path".into()),
    };
    // What to know about the files: parts left out, and tempos that differ.
    let mut warnings: Vec<String> = panel::warning(&p).map(str::to_string).into_iter().collect();
    let in_range = |s: usize| match scene {
        Some(only) => s == only,
        None => p.sections.is_empty() || p.sections.iter().any(|x| x.scene == Some(s)),
    };
    for (i, s) in p.scenes.iter().enumerate().filter(|(i, _)| in_range(*i)) {
        if let Some(t) = s.tempo.filter(|t| (t - p.tempo).abs() > 1e-9) {
            let name = if s.name.is_empty() { format!("Scene {}", i + 1) } else { s.name.clone() };
            warnings.push(format!(
                "Scene \"{name}\" has its own tempo ({t} BPM), so the files aren't at the project's {} BPM throughout.",
                p.tempo
            ));
        }
    }
    let source = match args.get("source").and_then(Value::as_str).unwrap_or("groups") {
        "master" => Source::Master,
        "groups" => Source::Group,
        "sounds" => Source::Sound,
        other => return Err(format!("`source` is \"{other}\": it must be \"master\", \"groups\" or \"sounds\"")),
    };
    if kind == "audio" && (app.export.running.is_some() || app.mcp.exporting()) {
        return Err("an export is already running".into());
    }
    let name = app.project_name();
    std::fs::create_dir_all(&folder).map_err(|e| format!("can't make {}: {e}", folder.display()))?;
    match kind {
        "midi" => {
            let file = folder.join(format!("{}.mid", deckard_engine::export::safe_name(&name)));
            // (The app's MIDI export writes what the view shows: the song, or the focused scene.)
            let was = (app.song_view, app.scene);
            (app.song_view, app.scene) = (scene.is_none(), scene.unwrap_or(app.scene));
            let written = app.export_song_midi(Some(file.clone()));
            (app.song_view, app.scene) = was;
            written?;
            Ok(Begun::Done(rendered(Ok(vec![file]), &warnings)?))
        }
        "audio" => {
            let format = app.export.settings.format;
            let settings = panel::Settings { source, scenes_selected: true, format, ..Default::default() };
            let at = Where { song_view: scene.is_none(), section: None, scene: scene.unwrap_or(0) };
            let jobs = panel::plan(&p, at, &settings, app.settings.cv_mask(), &name);
            if jobs.is_empty() {
                return Err("nothing to export".into());
            }
            let cache = app.samples.empty_with_libraries();
            Ok(Begun::Rendering(panel::start(p, app.path.clone(), jobs, format, folder, cache), warnings))
        }
        _ => unreachable!("checked above"),
    }
}

/// The export, waited for (the server's own calls don't wait here: `App::mcp_poll`
/// answers them when the render ends, so the app keeps drawing).
pub(super) fn export(app: &mut App, args: &Value) -> Result<Value, String> {
    match begin(app, args)? {
        Begun::Done(v) => Ok(v),
        Begun::Rendering(job, warnings) => loop {
            if let Some(result) = job.poll() {
                break rendered(result, &warnings);
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        },
    }
}
