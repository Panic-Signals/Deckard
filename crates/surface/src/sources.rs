//! Where the scripts come from: DECKARD's shipped files (in the binary), each replaced
//! by a file of the same path in the user's folder. A controller model's own version of
//! a file (`devices/<model>/pages/control.lua`) comes before the shared one, so other
//! controllers share the pages and change only what differs (their screens, buttons).

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use mlua::{Lua, Table};

/// The controller model the scripts run (the only one DECKARD drives yet).
pub const DEVICE: &str = "mk3";

/// DECKARD's own scripts, by path under `lua/`.
pub const SHIPPED: &[(&str, &str)] = &[
    ("global.lua", include_str!("../lua/global.lua")),
    ("pages/control.lua", include_str!("../lua/pages/control.lua")),
    ("pages/pad_mode.lua", include_str!("../lua/pages/pad_mode.lua")),
    ("pages/keyboard.lua", include_str!("../lua/pages/keyboard.lua")),
    ("pages/step.lua", include_str!("../lua/pages/step.lua")),
    ("pages/step_mod.lua", include_str!("../lua/pages/step_mod.lua")),
    ("pages/step_grid.lua", include_str!("../lua/pages/step_grid.lua")),
    ("pages/hold.lua", include_str!("../lua/pages/hold.lua")),
    ("pages/duplicate.lua", include_str!("../lua/pages/duplicate.lua")),
    ("pages/mixer.lua", include_str!("../lua/pages/mixer.lua")),
    ("pages/arrange.lua", include_str!("../lua/pages/arrange.lua")),
    ("pages/pattern.lua", include_str!("../lua/pages/pattern.lua")),
    ("pages/scene.lua", include_str!("../lua/pages/scene.lua")),
    ("pages/grid.lua", include_str!("../lua/pages/grid.lua")),
    ("pages/file.lua", include_str!("../lua/pages/file.lua")),
    ("pages/ask.lua", include_str!("../lua/pages/ask.lua")),
    ("pages/bounce.lua", include_str!("../lua/pages/bounce.lua")),
    ("pages/save.lua", include_str!("../lua/pages/save.lua")),
    ("pages/folders.lua", include_str!("../lua/pages/folders.lua")),
    ("pages/name.lua", include_str!("../lua/pages/name.lua")),
    ("pages/sampling.lua", include_str!("../lua/pages/sampling.lua")),
    ("pages/settings.lua", include_str!("../lua/pages/settings.lua")),
    ("pages/macro_set.lua", include_str!("../lua/pages/macro_set.lua")),
    ("pages/lock.lua", include_str!("../lua/pages/lock.lua")),
    ("pages/lfo.lua", include_str!("../lua/pages/lfo.lua")),
    ("pages/mod_matrix.lua", include_str!("../lua/pages/mod_matrix.lua")),
    ("pages/events.lua", include_str!("../lua/pages/events.lua")),
    ("pages/note_repeat.lua", include_str!("../lua/pages/note_repeat.lua")),
    ("pages/song.lua", include_str!("../lua/pages/song.lua")),
    ("pages/browse.lua", include_str!("../lua/pages/browse.lua")),
    ("pages/module.lua", include_str!("../lua/pages/module.lua")),
    ("lib/pattern_editor.lua", include_str!("../lua/lib/pattern_editor.lua")),
    ("lib/pitch_rows.lua", include_str!("../lua/lib/pitch_rows.lua")),
    ("lib/util.lua", include_str!("../lua/lib/util.lua")),
    ("lib/chain.lua", include_str!("../lua/lib/chain.lua")),
    ("lib/zhora.lua", include_str!("../lua/lib/zhora.lua")),
    ("lib/quick_edit.lua", include_str!("../lua/lib/quick_edit.lua")),
    ("lib/pin.lua", include_str!("../lua/lib/pin.lua")),
    ("lib/pad_picture.lua", include_str!("../lua/lib/pad_picture.lua")),
    ("lib/mute_mark.lua", include_str!("../lua/lib/mute_mark.lua")),
    ("lib/solo.lua", include_str!("../lua/lib/solo.lua")),
    ("lib/paged.lua", include_str!("../lua/lib/paged.lua")),
    ("lib/back.lua", include_str!("../lua/lib/back.lua")),
    ("lib/pads.lua", include_str!("../lua/lib/pads.lua")),
    ("lib/knobs.lua", include_str!("../lua/lib/knobs.lua")),
    ("lib/notes.lua", include_str!("../lua/lib/notes.lua")),
    ("lib/strip.lua", include_str!("../lua/lib/strip.lua")),
    ("lib/wheel.lua", include_str!("../lua/lib/wheel.lua")),
    ("lib/touch.lua", include_str!("../lua/lib/touch.lua")),
    ("lib/widgets.lua", include_str!("../lua/lib/widgets.lua")),
    ("devices/launchpad_pro_mk3/device.lua", include_str!("../lua/devices/launchpad_pro_mk3/device.lua")),
    ("devices/launchpad_pro_mk3/main.lua", include_str!("../lua/devices/launchpad_pro_mk3/main.lua")),
    ("devices/launchpad_pro_mk3/lib/print.lua", include_str!("../lua/devices/launchpad_pro_mk3/lib/print.lua")),
    ("devices/maschine_jam/device.lua", include_str!("../lua/devices/maschine_jam/device.lua")),
    ("devices/maschine_jam/main.lua", include_str!("../lua/devices/maschine_jam/main.lua")),
    ("devices/maschine_mikro_mk3/device.lua", include_str!("../lua/devices/maschine_mikro_mk3/device.lua")),
    ("devices/maschine_mikro_mk3/main.lua", include_str!("../lua/devices/maschine_mikro_mk3/main.lua")),
    ("devices/maschine_mikro_mk3/browse.lua", include_str!("../lua/devices/maschine_mikro_mk3/browse.lua")),
    ("devices/maschine_mikro_mk3/lock_overlay.lua", include_str!("../lua/devices/maschine_mikro_mk3/lock_overlay.lua")),
    ("devices/maschine_mikro_mk3/note_repeat.lua", include_str!("../lua/devices/maschine_mikro_mk3/note_repeat.lua")),
    ("devices/maschine_mikro_mk3/notes_strip.lua", include_str!("../lua/devices/maschine_mikro_mk3/notes_strip.lua")),
    ("devices/maschine_mikro_mk3/overlays.lua", include_str!("../lua/devices/maschine_mikro_mk3/overlays.lua")),
    ("devices/maschine_mikro_mk3/plugin.lua", include_str!("../lua/devices/maschine_mikro_mk3/plugin.lua")),
    ("devices/maschine_mikro_mk3/sampling.lua", include_str!("../lua/devices/maschine_mikro_mk3/sampling.lua")),
    ("devices/maschine_mikro_mk3/screen.lua", include_str!("../lua/devices/maschine_mikro_mk3/screen.lua")),
    ("devices/maschine_mikro_mk2/device.lua", include_str!("../lua/devices/maschine_mikro_mk2/device.lua")),
    ("devices/maschine_mikro_mk2/main.lua", include_str!("../lua/devices/maschine_mikro_mk2/main.lua")),
    ("devices/maschine_mikro_mk2/browse.lua", include_str!("../lua/devices/maschine_mikro_mk2/browse.lua")),
    ("devices/maschine_mikro_mk2/lock_overlay.lua", include_str!("../lua/devices/maschine_mikro_mk2/lock_overlay.lua")),
    ("devices/maschine_mikro_mk2/note_repeat.lua", include_str!("../lua/devices/maschine_mikro_mk2/note_repeat.lua")),
    ("devices/maschine_mikro_mk2/notes_strip.lua", include_str!("../lua/devices/maschine_mikro_mk2/notes_strip.lua")),
    ("devices/maschine_mikro_mk2/overlays.lua", include_str!("../lua/devices/maschine_mikro_mk2/overlays.lua")),
    ("devices/maschine_mikro_mk2/plugin.lua", include_str!("../lua/devices/maschine_mikro_mk2/plugin.lua")),
    ("devices/maschine_mikro_mk2/sampling.lua", include_str!("../lua/devices/maschine_mikro_mk2/sampling.lua")),
    ("devices/maschine_mikro_mk2/screen.lua", include_str!("../lua/devices/maschine_mikro_mk2/screen.lua")),
    ("themes/deep.lua", include_str!("../lua/themes/deep.lua")),
    ("themes/lcd.lua", include_str!("../lua/themes/lcd.lua")),
    ("themes/maschine.lua", include_str!("../lua/themes/maschine.lua")),
    ("themes/palenight.lua", include_str!("../lua/themes/palenight.lua")),
    ("themes/palenight_blue_green.lua", include_str!("../lua/themes/palenight_blue_green.lua")),
    ("themes/solarized_dark.lua", include_str!("../lua/themes/solarized_dark.lua")),
    ("themes/system.lua", include_str!("../lua/themes/system.lua")),
    ("mappings/arturia/pigments.lua", include_str!("../lua/mappings/arturia/pigments.lua")),
    ("mappings/native-instruments/massive-x.lua", include_str!("../lua/mappings/native-instruments/massive-x.lua")),
    ("mappings/builtin/eq.lua", include_str!("../lua/mappings/builtin/eq.lua")),
    ("mappings/tokyo-dawn-labs/tdr-nova.lua", include_str!("../lua/mappings/tokyo-dawn-labs/tdr-nova.lua")),
    ("mappings/native-instruments/monark.lua", include_str!("../lua/mappings/native-instruments/monark.lua")),
    ("mappings/plugin-alliance/bx-oberhausen.lua", include_str!("../lua/mappings/plugin-alliance/bx-oberhausen.lua")),
    ("mappings/vital-audio/vital.lua", include_str!("../lua/mappings/vital-audio/vital.lua")),
];

/// A user file as last seen: its path, when it was last written and its size.
pub(crate) type Stamp = (PathBuf, Option<SystemTime>, u64);

#[derive(Clone, Default)]
pub struct Sources {
    user: Option<PathBuf>,
    /// The controller model (`mk3`), for its own files under `devices/`.
    device: String,
    /// A MIDI device's scripts (`devices/<id>/`): they see their own folder and `lib/`,
    /// never the MK3's pages.
    midi: bool,
    /// The user's files as last loaded (path, modified time, size), to see edits.
    seen: Vec<Stamp>,
    /// The script watcher's listing `seen` was last compared with: until it lists the
    /// folder again, nothing changed.
    listing: Option<std::sync::Arc<Vec<Stamp>>>,
}

impl Sources {
    pub fn new(user: Option<PathBuf>) -> Sources {
        let mut s = Sources { user, device: DEVICE.to_string(), midi: false, seen: Vec::new(), listing: None };
        s.seen = s.user_files();
        s
    }

    /// MIDI device `id`'s scripts: `devices/<id>/<path>`, then `lib/<path>`.
    pub fn for_device(user: Option<PathBuf>, id: &str) -> Sources {
        let mut s = Sources { user, device: id.to_string(), midi: true, seen: Vec::new(), listing: None };
        s.seen = s.user_files();
        s
    }

    /// The script at `path` (`pages/control.lua`): its chunk name and text, the user's
    /// file if there is one.
    pub fn get(&self, path: &str) -> Option<(String, String)> {
        let shared = !self.midi || path.starts_with("lib/");
        let paths = [format!("devices/{}/{path}", self.device), path.to_string()];
        let paths = &paths[..if shared { 2 } else { 1 }];
        if let Some(dir) = &self.user {
            for p in paths {
                if let Ok(text) = std::fs::read_to_string(dir.join(p)) {
                    return Some((format!("@{}", dir.join(p).display()), text));
                }
            }
        }
        shipped_in(paths)
    }

    /// DECKARD's own shipped script at `path`, ignoring any file in the user's folder.
    /// Used by `require("builtin.<module>")` so a user override can wrap the shipped copy.
    pub fn get_shipped(&self, path: &str) -> Option<(String, String)> {
        let shared = !self.midi || path.starts_with("lib/");
        let paths = [format!("devices/{}/{path}", self.device), path.to_string()];
        let paths = &paths[..if shared { 2 } else { 1 }];
        shipped_in(paths)
    }

    /// The names of the scripts in folder `dir` (`themes`): DECKARD's and the user's,
    /// sorted, without `.lua`.
    pub fn list(&self, dir: &str) -> Vec<String> {
        let prefix = format!("{dir}/");
        let mut out: Vec<String> =
            SHIPPED.iter().filter_map(|(p, _)| p.strip_prefix(&prefix)?.strip_suffix(".lua").map(str::to_string)).collect();
        if let Some(user) = &self.user
            && let Ok(entries) = std::fs::read_dir(user.join(dir))
        {
            out.extend(entries.flatten().filter_map(|e| e.file_name().to_str()?.strip_suffix(".lua").map(str::to_string)));
        }
        if dir == "themes" {
            out.extend(crate::theme_file::stock().iter().map(|t| t.id.to_string()));
        }
        out.sort();
        out.dedup();
        out
    }

    /// The plug-in mappings (`mappings/<vendor>/<plugin>.lua`, two folders deep at
    /// most): their paths, and whether each is the user's (which replaces DECKARD's of
    /// the same path).
    pub fn mapping_files(&self) -> Vec<(String, bool)> {
        let mut out: Vec<(String, bool)> =
            SHIPPED.iter().filter(|(p, _)| p.starts_with("mappings/")).map(|(p, _)| (p.to_string(), false)).collect();
        if let Some(user) = &self.user {
            let root = user.join("mappings");
            let mut dirs = vec![(root.clone(), 0)];
            while let Some((dir, depth)) = dirs.pop() {
                let Ok(entries) = std::fs::read_dir(&dir) else { continue };
                for e in entries.flatten() {
                    let path = e.path();
                    if path.is_dir() && depth < 2 {
                        dirs.push((path, depth + 1));
                    } else if path.extension().is_some_and(|x| x == "lua")
                        && let Ok(rel) = path.strip_prefix(user)
                    {
                        let rel = rel.to_string_lossy().replace('\\', "/");
                        out.retain(|(p, _)| *p != rel);
                        out.push((rel, true));
                    }
                }
            }
        }
        out.sort();
        out
    }

    /// Whether the user's files changed since the last call (or since they were found).
    pub fn changed(&mut self) -> bool {
        let now = self.user_files();
        let changed = now != self.seen;
        self.seen = now;
        changed
    }

    /// As [`changed`](Self::changed), from the folder listing the script watcher took off
    /// the UI thread when the folder last changed: this lists no folder itself. (In this
    /// crate's tests, as `changed`, so an edit is seen at once.)
    pub fn changed_lately(&mut self) -> bool {
        if cfg!(test) {
            return self.changed();
        }
        let Some(dir) = &self.user else { return false };
        let Some(listing) = crate::sources_watch::latest(dir) else { return false };
        if self.listing.as_ref().is_some_and(|l| std::sync::Arc::ptr_eq(l, &listing)) {
            return false;
        }
        let now = self.mine(dir, listing.to_vec());
        self.listing = Some(listing);
        let changed = now != self.seen;
        self.seen = now;
        changed
    }

    /// Every `.lua` file in the user's folder (four folders deep), sorted, as when it was
    /// last written and its size. That's what an edit changes, and it comes with the
    /// folder listing: polled twice a second per controller on the UI thread, reading
    /// every script's text took tens of milliseconds a time.
    fn user_files(&self) -> Vec<Stamp> {
        match &self.user {
            Some(dir) => self.mine(dir, list_lua(dir)),
            None => Vec::new(),
        }
    }

    /// The files of `all` (the user's folder `dir`) these scripts load: a MIDI device
    /// reloads for its own files and the shared ones only.
    fn mine(&self, dir: &Path, mut all: Vec<Stamp>) -> Vec<Stamp> {
        if self.midi {
            let (own, lib) = (dir.join("devices").join(&self.device), dir.join("lib"));
            all.retain(|(p, ..)| p.starts_with(&own) || p.starts_with(&lib));
        }
        all
    }
}

/// Every `.lua` file in `dir` (four folders deep), sorted, with when it was last written
/// and its size.
pub(crate) fn list_lua(dir: &Path) -> Vec<Stamp> {
    fn walk(dir: &Path, depth: usize, out: &mut Vec<Stamp>) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let p = e.path();
            let Ok(meta) = e.metadata() else { continue };
            if meta.is_dir() && depth > 0 {
                walk(&p, depth - 1, out);
            } else if meta.is_file() && p.extension().is_some_and(|x| x == "lua") {
                out.push((p, meta.modified().ok(), meta.len()));
            }
        }
    }
    let mut out = Vec::new();
    walk(dir, 4, &mut out);
    out.sort();
    out
}

/// First shipped script matching any candidate path in `paths`, falling back to generated
/// stock themes.
fn shipped_in(paths: &[String]) -> Option<(String, String)> {
    paths.iter().find_map(|p| SHIPPED.iter().find(|(s, _)| s == p).map(|(p, text)| (format!("@{p}"), text.to_string()))).or_else(|| {
        // A stock palette has no file of its own; the editor's form is generated.
        let id = paths.iter().find_map(|p| p.strip_prefix("themes/")?.strip_suffix(".lua"))?;
        crate::theme_file::source(id).map(|text| (format!("@themes/{id}.lua"), text))
    })
}

/// Run the script at `path`, returning what it returns.
pub fn run<T: mlua::FromLuaMulti>(lua: &Lua, sources: &Sources, path: &str) -> mlua::Result<T> {
    let (name, text) = sources.get(path).ok_or_else(|| mlua::Error::runtime(format!("no script {path}")))?;
    lua.load(text).set_name(name).call(())
}

/// Run DECKARD's own shipped script at `path`, bypassing the user's folder.
pub fn run_shipped<T: mlua::FromLuaMulti>(lua: &Lua, sources: &Sources, path: &str) -> mlua::Result<T> {
    let (name, text) = sources.get_shipped(path).ok_or_else(|| mlua::Error::runtime(format!("no built-in script {path}")))?;
    lua.load(text).set_name(name).call(())
}

/// `require("lib.util")` loads `lib/util.lua` once, from the user's folder or DECKARD's.
/// `require("builtin.pages.control")` loads DECKARD's shipped `pages/control.lua` even
/// when the user's folder replaces it, so a user script can wrap the built-in one.
pub fn install_require(lua: &Lua, sources: Sources) -> mlua::Result<()> {
    lua.set_app_data(sources);
    lua.set_named_registry_value("deckard.loaded", lua.create_table()?)?;
    let require = lua.create_function(|lua, name: String| {
        let loaded: Table = lua.named_registry_value("deckard.loaded")?;
        if let Some(v) = loaded.get::<Option<mlua::Value>>(name.as_str())? {
            return Ok(v);
        }
        let sources = lua.app_data_ref::<Sources>().map(|s| s.clone()).unwrap_or_default();
        let v: mlua::Value = if let Some(rest) = name.strip_prefix("builtin.") {
            run_shipped(lua, &sources, &format!("{}.lua", rest.replace('.', "/")))?
        } else {
            run(lua, &sources, &format!("{}.lua", name.replace('.', "/")))?
        };
        let v = if v.is_nil() { mlua::Value::Boolean(true) } else { v };
        loaded.set(name.as_str(), v.clone())?;
        Ok(v)
    })?;
    lua.globals().set("require", require)
}
