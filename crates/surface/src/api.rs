//! The `deckard` table the scripts call (docs/controller-api.md). Groups, sounds, knobs,
//! pages and display buttons count from 1 in Lua, from 0 in the app.

use std::cell::RefCell;
use std::rc::Rc;

use mlua::{Function, Lua, Table, Value};

use crate::{Action, Browse, ColorOf, OsoPage, OsoSlot, Shared, View, leds, names};

/// Tempos the app takes: 10–400 BPM.
pub fn tempo_in_range(bpm: f64) -> f64 {
    bpm.clamp(10.0, 400.0)
}

pub fn install(lua: &Lua, shared: &Rc<RefCell<Shared>>) -> mlua::Result<()> {
    let d = lua.create_table()?;
    // (Lua's own `next`, for the `pairs` of a `deckard.state()` table, whatever the scripts
    // do to the global.)
    lua.set_named_registry_value("deckard.next", lua.globals().get::<Function>("next")?)?;
    install_lazy(lua)?;

    // Reading.
    let sh = shared.clone();
    d.set(
        "state",
        lua.create_function(move |lua, ()| {
            let (id, cur) = {
                let b = sh.borrow();
                (b.view_id, b.view.clone())
            };
            if lua.named_registry_value::<Option<u64>>("deckard.state_id").ok().flatten() == Some(id)
                && let Ok(Some(t)) = lua.named_registry_value::<Option<Table>>("deckard.state_cache")
            {
                return Ok(t);
            }
            if let Some(prev) = lua.app_data_ref::<StatePrev>().map(|p| p.0.clone())
                && let Some(stale) = stale_state(&prev, &cur)
                && let Ok(Some(t)) = lua.named_registry_value::<Option<Table>>("deckard.state_cache")
                && let Ok(t) = patch_state_in_place(lua, &t, &prev, &cur, &stale)
            {
                lua.set_app_data(StatePrev(cur));
                lua.set_named_registry_value("deckard.state_id", id)?;
                lua.set_named_registry_value("deckard.state_cache", t.clone())?;
                return Ok(t);
            }
            let t = state(lua, &cur)?;
            lua.set_app_data(StatePrev(cur));
            lua.set_named_registry_value("deckard.state_id", id)?;
            lua.set_named_registry_value("deckard.state_cache", t.clone())?;
            Ok(t)
        })?,
    )?;
    d.set("scales", scales(lua)?)?;
    {
        // User chord `slot` of set `set` (from 1): the semitones above the root.
        let sh = shared.clone();
        d.set(
            "user_chord",
            lua.create_function(move |lua, (set, slot): (usize, usize)| {
                let v = &sh.borrow().view;
                let notes = v.user_chords.get(set.wrapping_sub(1)).and_then(|s| s.get(slot.wrapping_sub(1))).cloned().unwrap_or_default();
                lua.create_sequence_from(notes)
            })?,
        )?;
    }
    {
        // A note's name in the scale chosen played from `root` (none off it).
        let sh = shared.clone();
        d.set(
            "note_name",
            lua.create_function(move |_, (root, note): (i64, i64)| {
                let v = &sh.borrow().view;
                let scale = (v.scale_bank.clamp(0, 7) * 15 + v.scale_kind.clamp(0, 14)) as usize;
                Ok(deckard_model::scales::note_name(scale, root, note))
            })?,
        )?;
    }
    {
        // The chord a pad sending `note` plays in Chords mode (docs/scales.md), and Auto's
        // state after it.
        let sh = shared.clone();
        d.set(
            "chord",
            lua.create_function(move |lua, (note, spec, auto): (i64, Table, Option<Table>)| {
                let v = &sh.borrow().view;
                let mode: i64 = spec.get("mode")?;
                let kind = spec.get::<usize>("type")?.saturating_sub(1);
                let user = if mode == 3 { v.user_chords.get(kind).map(Vec::as_slice).unwrap_or_default() } else { &[] };
                let chords = deckard_model::chords::Chords {
                    mode,
                    scale: (v.scale_bank.clamp(0, 7) * 15 + v.scale_kind.clamp(0, 14)) as usize,
                    root: spec.get("root")?,
                    kind,
                    chromatic: spec.get::<usize>("chromatic")?.saturating_sub(1),
                    position: spec.get::<usize>("position")?.saturating_sub(1),
                    user,
                };
                let mut state = deckard_model::chords::Auto::default();
                if let Some(a) = &auto {
                    state.anchor = a.get::<Option<Vec<i64>>>("anchor")?.unwrap_or_default();
                    state.last = a.get::<Option<i64>>("last")?.unwrap_or(0);
                    state.of = a.get::<Option<String>>("of")?.unwrap_or_default();
                }
                let notes = chords.play(note, &mut state);
                let next = lua.create_table()?;
                next.set("anchor", lua.create_sequence_from(state.anchor)?)?;
                next.set("last", state.last)?;
                next.set("of", state.of)?;
                Ok((lua.create_sequence_from(notes)?, next))
            })?,
        )?;
    }
    let sh = shared.clone();
    d.set("held", lua.create_function(move |_, name: String| Ok(sh.borrow().held.contains(&name)))?)?;
    let sh = shared.clone();
    d.set("pad_held", lua.create_function(move |_, n: usize| Ok((1..=16).contains(&n) && sh.borrow().pads[n - 1]))?)?;
    d.set("device", lua.create_function(|_, ()| Ok(crate::sources::DEVICE))?)?;
    let sh = shared.clone();
    d.set("now", lua.create_function(move |_, ()| Ok(sh.borrow().now))?)?;
    // A page's timer that ends with no event (a touch focus fading): the screens are
    // drawn often until `t` (on the `now` clock), as with a moving border.
    let sh = shared.clone();
    d.set(
        "redraw_until",
        lua.create_function(move |_, t: f64| {
            let mut sh = sh.borrow_mut();
            sh.redraw_until = sh.redraw_until.max(t);
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set("page", lua.create_function(move |_, ()| Ok(sh.borrow().page.clone()))?)?;
    {
        let sh = shared.clone();
        d.set("pinned", lua.create_function(move |_, name: String| Ok(sh.borrow().pinned.contains(&name)))?)?;
    }
    {
        let sh = shared.clone();
        d.set(
            "set_pinned",
            lua.create_function(move |_, (name, on): (String, bool)| {
                let mut b = sh.borrow_mut();
                if on {
                    b.pinned.insert(name);
                } else {
                    b.pinned.remove(&name);
                }
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "shown_pin",
            lua.create_function(move |lua, ()| match &sh.borrow().shown_pin {
                Some((button, back)) => {
                    let t = lua.create_table()?;
                    t.set("button", button.as_str())?;
                    t.set("back", back.as_str())?;
                    Ok(Value::Table(t))
                }
                None => Ok(Value::Nil),
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "set_shown_pin",
            lua.create_function(move |_, (button, back): (Option<String>, Option<String>)| {
                sh.borrow_mut().shown_pin = button.map(|b| (b, back.unwrap_or_else(|| crate::FIRST_PAGE.to_string())));
                Ok(())
            })?,
        )?;
    }
    let sh = shared.clone();
    // (The mod matrix left for a page shown while a button is held: it's coming back.)
    let parked = std::cell::Cell::new(false);
    d.set(
        "show_page",
        lua.create_function(move |lua, name: String| {
            let from = sh.borrow().page.clone();
            if from == "browse"
                && name != from
                && let Some(page) = crate::page_table(lua, &from)?
                && let Some(leave) = page.get::<Option<Function>>("leave")?
            {
                leave.call::<()>(())?;
            }
            // The mod matrix gone for good (not just under a held page): the slot being
            // made goes with it.
            const HELD: [&str; 6] = ["hold", "pattern", "scene", "grid", "events", "note_repeat"];
            let from_matrix = from == "mod_matrix";
            if name == "mod_matrix" {
                parked.set(false);
            } else if from_matrix && HELD.contains(&name.as_str()) {
                parked.set(true);
            } else if from_matrix || (parked.get() && !HELD.contains(&name.as_str())) {
                parked.set(false);
                sh.borrow_mut().actions.push(Action::ModSlotsClosed);
            }
            sh.borrow_mut().page = name;
            Ok(())
        })?,
    )?;

    // Lights.
    let sh = shared.clone();
    d.set(
        "led",
        lua.create_function(move |_, (name, how, bright, flash): (String, Value, Option<bool>, Option<bool>)| {
            let Some(hw) = names::light(&name) else { return Err(mlua::Error::runtime(format!("no light {name}"))) };
            let flash = flash.unwrap_or(false);
            let byte = match &how {
                Value::String(s) => match (s.to_str()?.as_ref(), deckard_mk3::leds::is_colour(&hw)) {
                    ("off", true) => 0,
                    ("off", false) => leds::BACKLIGHT,
                    ("dark", false) => leds::OFF,
                    ("dark", _) => 0,
                    ("dim", false) => leds::DIM,
                    ("on", false) => leds::ON,
                    ("dim", true) if hw == "LED_SAMPLE" => deckard_mk3::leds::SAMPLE_DIM,
                    ("dim", true) => leds::dim([255; 3]),
                    ("on", true) => {
                        if flash {
                            leds::flash([255; 3])
                        } else {
                            leds::bright([255; 3])
                        }
                    }
                    (other, _) => return Err(mlua::Error::runtime(format!("light {name}: \"{other}\"? (off, dim, on)"))),
                },
                Value::Table(t) => {
                    let rgb = crate::screen::rgb(t)?;
                    if flash {
                        leds::flash(rgb)
                    } else if bright.unwrap_or(true) {
                        leds::bright(rgb)
                    } else {
                        leds::dim(rgb)
                    }
                }
                // A palette index (0..17, 16 white), as the project's colours are.
                Value::Integer(i) => deckard_mk3::leds::palette(
                    *i,
                    if flash {
                        5
                    } else if bright.unwrap_or(true) {
                        4
                    } else {
                        2
                    },
                ),
                Value::Nil => 0,
                _ => return Err(mlua::Error::runtime(format!("light {name}: a level or a colour"))),
            };
            sh.borrow_mut().leds.set(&hw, byte);
            Ok(())
        })?,
    )?;

    // Requests.
    let act = |sh: &Rc<RefCell<Shared>>, a: Action| {
        let mut sh = sh.borrow_mut();
        let revision = sh.view.browser.filter_revision;
        let a = match a {
            Action::Browse(b @ (Browse::Vendor(_) | Browse::Product(_) | Browse::Bank(..) | Browse::Attribute(..))) if revision != 0 => {
                Action::BrowseAt(b, revision)
            }
            other => other,
        };
        sh.actions.push(a);
    };
    macro_rules! request {
        ($name:literal, ($($arg:ident : $t:ty),*) => $make:expr) => {{
            let sh = shared.clone();
            d.set(
                $name,
                lua.create_function(move |_, ($($arg,)*): ($($t,)*)| {
                    act(&sh, $make);
                    Ok(())
                })?,
            )?;
        }};
    }
    /// A count from 1 in Lua as an index from 0.
    fn index(n: usize, what: &str) -> mlua::Result<usize> {
        n.checked_sub(1).ok_or_else(|| mlua::Error::runtime(format!("{what} counts from 1")))
    }
    macro_rules! indexed {
        ($name:literal, $what:literal, $variant:path) => {{
            let sh = shared.clone();
            d.set(
                $name,
                lua.create_function(move |_, n: usize| {
                    act(&sh, $variant(index(n, $what)?));
                    Ok(())
                })?,
            )?;
        }};
    }
    request!("play", () => Action::Play);
    request!("folder_look", () => Action::FolderLook);
    request!("sync_forget", () => Action::SyncForget);
    request!("folder_open", (n: usize) => Action::FolderOpen(index(n, "folder_open(n)")?));
    request!("jam_share", (on: bool) => Action::JamShare(on));
    request!("ni_sign_in", () => Action::Ni(crate::NiAsk::SignIn));
    request!("ni_sign_out", () => Action::Ni(crate::NiAsk::SignOut));
    request!("ni_cancel", () => Action::Ni(crate::NiAsk::Cancel));
    request!("wifi_disconnect", () => Action::WifiDisconnect);
    request!("ni_restart", () => Action::Ni(crate::NiAsk::Restart));
    request!("folder_up", () => Action::FolderUp);
    request!("stop", () => Action::Stop);
    request!("record", (on: bool, count_in: Option<bool>) => Action::Record { on, count_in: count_in.unwrap_or(false) });
    request!("restart", () => Action::Restart);
    request!("seek", (tick: i64) => Action::Seek(tick.max(0)));
    request!("set_loop", (on: bool) => Action::Loop(on));
    request!("metronome", (on: bool) => Action::Metronome(on));
    request!("auto_write", (on: bool) => Action::AutoWrite(on));
    request!("tempo", (bpm: f64) => Action::Tempo(tempo_in_range(bpm)));
    request!("swing", (amount: f64) => Action::Swing(amount.clamp(0.0, 100.0)));
    {
        // The Variation page's settings (work-item 35), by the names the page uses.
        const FIELDS: [&str; 16] = [
            "mode",
            "velocity_lo",
            "velocity_hi",
            "time_shift",
            "probability",
            "note_lo",
            "note_hi",
            "note_count",
            "steps",
            "dist_note_count",
            "dist_notes",
            "dist_note_length",
            "euclid_steps",
            "fills",
            "rotate",
            "division",
        ];
        let sh = shared.clone();
        d.set(
            "variation",
            lua.create_function(move |_, (field, value): (String, f64)| {
                let Some(name) = FIELDS.iter().find(|f| **f == field) else {
                    return Err(mlua::Error::runtime(format!("no variation setting \"{field}\" ({})", FIELDS.join(", "))));
                };
                act(&sh, Action::Variation { field: name, value });
                Ok(())
            })?,
        )?;
    }
    request!("apply_variation", () => Action::ApplyVariation);

    request!("volume", (level: f64) => Action::Volume(level.clamp(0.0, 1.0)));
    request!("volume_db", (db: f64) => Action::VolumeDb(db.min(MAX_DB)));
    request!("fixed_velocity", (on: bool) => Action::FixedVelocity(on));
    request!("focus_pinned", (on: bool) => Action::FocusPinned(on));
    request!("prob_lock", (on: bool) => Action::ProbLock(on));
    request!("velocity", (v: i64) => Action::VelocityValue(v.clamp(0, 127)));
    request!("add_group", () => Action::AddGroup);
    // (Sets 1–16 and slots 1–12, as the scripts count.)
    let set = |n: i64| (n.clamp(1, 16) - 1) as usize;
    let slot = |n: i64| (n.clamp(1, 12) - 1) as usize;
    request!("user_chord_note", (s: i64, k: i64, note: i64) => Action::UserChordNote { set: set(s), slot: slot(k), note: note.clamp(-127, 127) });
    request!("user_chord_preview", (s: i64, k: i64, root: i64, on: bool) => Action::UserChordPreview {
        set: set(s),
        slot: slot(k),
        root: root.clamp(0, 127),
        on,
    });
    request!("user_chord_move", (s: i64, k: i64, next: bool) => Action::UserChordMove { set: set(s), slot: slot(k), next });
    request!("user_chord_delete", (s: i64, k: i64) => Action::UserChordDelete { set: set(s), slot: slot(k) });
    request!("scale", (root: i64, bank: i64, kind: i64) => Action::Scale {
        root: root.clamp(0, 127),
        bank: (bank - 1).clamp(0, 7),
        kind: (kind - 1).clamp(0, 14),
    });
    request!("keyboard_mode", (on: bool) => Action::KeyboardMode(on));
    request!("next_page", () => Action::Page(true));
    request!("previous_page", () => Action::Page(false));
    request!("slot", (delta: i64) => Action::Slot(delta));
    indexed!("plugin_page", "a page", Action::PluginPage);
    {
        let sh = shared.clone();
        d.set(
            "zhora",
            lua.create_function(move |_, what: String| {
                const WHAT: [&str; 4] = ["tune", "check", "live", "hold"];
                let Some(&what) = WHAT.iter().find(|w| **w == what) else {
                    return Err(mlua::Error::runtime(format!("no Zhora button \"{what}\" ({})", WHAT.join(", "))));
                };
                act(&sh, Action::Zhora(what));
                Ok(())
            })?,
        )?;
    }
    request!("pattern_span", (start: i64, length: i64) => Action::PatternSpan { start: start.max(0), length: length.max(1) });
    request!("pattern_length", (length: i64) => Action::PatternLength(length.max(1)));
    {
        let sh = shared.clone();
        d.set(
            "set_color",
            lua.create_function(move |_, (what, color): (String, Option<i64>)| {
                let of = match what.as_str() {
                    "pattern" => ColorOf::Pattern,
                    "scene" => ColorOf::Scene,
                    "group" => ColorOf::Group,
                    "sound" => ColorOf::Sound,
                    _ => return Err(mlua::Error::runtime(format!("colour what? \"{what}\" (pattern, scene, group, sound)"))),
                };
                act(&sh, Action::Color { of, color: color.map(|c| c.clamp(0, 15) as u8) });
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "rename",
            lua.create_function(move |_, (what, name): (String, String)| {
                let of = match what.as_str() {
                    "pattern" => ColorOf::Pattern,
                    "scene" => ColorOf::Scene,
                    "group" => ColorOf::Group,
                    "sound" => ColorOf::Sound,
                    _ => return Err(mlua::Error::runtime(format!("rename what? \"{what}\" (pattern, scene, group, sound)"))),
                };
                sh.borrow_mut().rename = Some(name);
                act(&sh, Action::Rename(of));
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "pad_touch",
            lua.create_function(move |_, (name, value): (String, i64)| {
                let (field, max) = match name.as_str() {
                    "mode" => ("mode", 3),
                    "cc" => ("cc", 127),
                    "curve" => ("curve", 100),
                    "min" => ("min", 100),
                    "max" => ("max", 100),
                    _ => return Err(mlua::Error::runtime(format!("no Pad Touch setting \"{name}\" (mode, cc, curve, min, max)"))),
                };
                act(&sh, Action::PadTouch(field, value.clamp(0, max)));
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "grid",
            lua.create_function(move |_, (name, value): (String, mlua::Value)| {
                // (Each value's place in its list, from 0; the switches true / false.)
                let (field, max) = match name.as_str() {
                    "perform" => ("perform", 6),
                    "arrange" => ("arrange", 4),
                    "arrange_snap" => ("arrange_snap", 1),
                    "quick" => ("quick", 1),
                    "step" => ("step", 14),
                    "step_snap" => ("step_snap", 1),
                    "nudge" => ("nudge", 4),
                    _ => {
                        return Err(mlua::Error::runtime(format!(
                            "no grid \"{name}\" (perform, arrange, arrange_snap, quick, step, step_snap, nudge)"
                        )));
                    }
                };
                let value = match value {
                    mlua::Value::Boolean(on) => i64::from(on),
                    mlua::Value::Integer(i) => i,
                    mlua::Value::Number(n) => n.round() as i64,
                    _ => return Err(mlua::Error::runtime(format!("grid \"{name}\": a number or true / false"))),
                };
                act(&sh, Action::Grid(field, value.clamp(0, max)));
                Ok(())
            })?,
        )?;
    }
    request!("follow", (on: bool) => Action::Follow(on));
    indexed!("groove_page", "a Groove page", Action::GroovePage);
    request!("groove_apply", () => Action::GrooveApply);
    {
        let sh = shared.clone();
        d.set(
            "file",
            lua.create_function(move |_, (what, n): (String, Option<usize>)| {
                const WHAT: [&str; 7] = ["new", "save", "save_copy", "export_audio", "save_group", "save_sound", "load"];
                let Some(&what) = WHAT.iter().find(|w| **w == what) else {
                    return Err(mlua::Error::runtime(format!("no file command \"{what}\" ({})", WHAT.join(", "))));
                };
                // (Recent projects count from 1, as the scripts count.)
                let n = if what == "load" {
                    match n {
                        Some(n) if n >= 1 => n - 1,
                        _ => return Err(mlua::Error::runtime("file(\"load\", n): a recent project, from 1")),
                    }
                } else {
                    0
                };
                act(&sh, Action::File(what, n));
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "ask",
            lua.create_function(move |_, what: String| {
                const WHAT: [&str; 3] = ["save", "discard", "cancel"];
                let Some(&what) = WHAT.iter().find(|w| **w == what) else {
                    return Err(mlua::Error::runtime(format!("no answer \"{what}\" ({})", WHAT.join(", "))));
                };
                act(&sh, Action::Ask(what));
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "bounce_answer",
            lua.create_function(move |_, what: String| {
                const WHAT: [&str; 4] = ["no", "once", "always", "cancel"];
                let Some(&what) = WHAT.iter().find(|w| **w == what) else {
                    return Err(mlua::Error::runtime(format!("no answer \"{what}\" ({})", WHAT.join(", "))));
                };
                act(&sh, Action::BounceAnswer(what));
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "wifi_scan",
            lua.create_function(move |_, ()| {
                act(&sh, Action::WifiScan);
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "wifi_look",
            lua.create_function(move |_, ()| {
                act(&sh, Action::WifiLook);
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "remember",
            lua.create_function(move |_, (key, value): (String, Option<String>)| {
                let memo = sh.borrow().memo.clone();
                match value {
                    Some(v) => memo.borrow_mut().insert(key, v),
                    None => memo.borrow_mut().remove(&key),
                };
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set("recall", lua.create_function(move |_, key: String| Ok(sh.borrow().memo.borrow().get(&key).cloned()))?)?;
    }
    {
        let sh = shared.clone();
        d.set(
            "channel_name",
            lua.create_function(move |_, (input, channel, name): (bool, usize, String)| {
                if channel < 1 {
                    return Err(mlua::Error::runtime("channel_name(input, channel, name): channel from 1"));
                }
                sh.borrow_mut().channel_name = Some(name);
                act(&sh, Action::ChannelName { input, channel: channel - 1 });
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "ssh",
            lua.create_function(move |_, (on, password): (bool, Option<String>)| {
                sh.borrow_mut().ssh_password = password;
                act(&sh, Action::Ssh(on));
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "wifi_hotspot",
            lua.create_function(move |_, on: bool| {
                act(&sh, Action::WifiHotspot(on));
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "wifi_connect",
            lua.create_function(move |_, (ssid, password): (String, Option<String>)| {
                sh.borrow_mut().wifi = Some((ssid, password));
                act(&sh, Action::WifiConnect);
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "save_named",
            lua.create_function(move |_, (name, copy, replace): (String, bool, bool)| {
                sh.borrow_mut().name = Some(name);
                act(&sh, Action::SaveNamed { copy, replace });
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "setting",
            lua.create_function(move |_, (name, step, index): (String, i64, Option<usize>)| {
                const NAMES: [&str; 43] = [
                    "count_in",
                    "numerator",
                    "denominator",
                    "quantize",
                    "device",
                    "buffer_size",
                    "in_route",
                    "out_route",
                    "midi_sync",
                    "clock_offset",
                    "default_input",
                    "midi_in",
                    "midi_out",
                    "link",
                    "link_start_stop",
                    "sensitivity",
                    "display_brightness",
                    "metronome_volume",
                    "metronome_auto",
                    "velocity_scaling",
                    "led_brightness",
                    "strip_position",
                    "touch_auto_write",
                    "pad_pictures",
                    "metronome_ticks",
                    "metronome_sound",
                    "metronome_eighths",
                    "metronome_swing",
                    "metronome_advanced",
                    "reload_last",
                    "auto_backup",
                    "duplicate",
                    "link_duplicates",
                    "pattern_length",
                    "pattern_length_fine",
                    "pattern_grow",
                    "jam_keyboard_layout",
                    "jam_iso_layout",
                    "jam_iso_type",
                    "jam_iso_dir",
                    "theme",
                    "device_at",
                    "out_cv",
                ];
                let Some(&name) = NAMES.iter().find(|n| **n == name) else {
                    return Err(mlua::Error::runtime(format!("no setting \"{name}\" ({})", NAMES.join(", "))));
                };
                // (Channels and ports count from 1, as the pages count.)
                let index = match index {
                    Some(i) if i >= 1 => i - 1,
                    None => 0,
                    _ => return Err(mlua::Error::runtime("setting(name, step, index): index from 1")),
                };
                act(&sh, Action::Setting(name, index, step.signum()));
                Ok(())
            })?,
        )?;
    }
    request!("show_plugins", (on: bool) => Action::ModulesVisible(on));
    {
        let sh = shared.clone();
        d.set(
            "files",
            lua.create_function(move |_, (on, password): (bool, Option<String>)| {
                sh.borrow_mut().files_password = password;
                act(&sh, Action::Files(on));
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "sound_setting",
            lua.create_function(move |_, (name, value): (String, i64)| {
                let (field, max) = match name.as_str() {
                    "choke_group" => ("choke_group", 8),
                    "link_group" => ("link_group", 8),
                    "choke_mode" => ("choke_mode", 1),
                    "link_mode" => ("link_mode", 1),
                    "base_key" => ("base_key", 127),
                    _ => {
                        return Err(mlua::Error::runtime(format!(
                            "no sound setting \"{name}\" (choke_group, choke_mode, link_group, link_mode, base_key)"
                        )));
                    }
                };
                act(&sh, Action::SoundSetting(field, value.clamp(0, max)));
                Ok(())
            })?,
        )?;
    }
    // A group's (sound `nil`) or a sound's level (dB) and pan (−1..1).
    let channel = |group: usize, sound: Option<usize>| -> mlua::Result<(usize, Option<usize>)> {
        Ok((index(group, "a group")?, sound.map(|s| index(s, "a sound")).transpose()?))
    };
    {
        let sh = shared.clone();
        d.set(
            "set_level",
            lua.create_function(move |_, (group, sound, db): (usize, Option<usize>, f64)| {
                let (group, sound) = channel(group, sound)?;
                act(&sh, Action::ChannelLevel { group, sound, db: db.min(MAX_DB) });
                Ok(())
            })?,
        )?;
        let sh = shared.clone();
        d.set(
            "set_pan",
            lua.create_function(move |_, (group, sound, pan): (usize, Option<usize>, f64)| {
                let (group, sound) = channel(group, sound)?;
                act(&sh, Action::ChannelPan { group, sound, pan: pan.clamp(-1.0, 1.0) });
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "pattern_edit",
            lua.create_function(move |_, what: String| {
                let Some(&w) = ["create", "double", "duplicate", "delete"].iter().find(|w| **w == what) else {
                    return Err(mlua::Error::runtime(format!("no pattern edit \"{what}\" (create, double, duplicate, delete)")));
                };
                act(&sh, Action::PatternEdit(w));
                Ok(())
            })?,
        )?;
        let sh = shared.clone();
        d.set(
            "scene_edit",
            lua.create_function(move |_, what: String| {
                let Some(&w) = ["create", "insert", "duplicate", "delete", "clear", "append"].iter().find(|w| **w == what) else {
                    return Err(mlua::Error::runtime(format!(
                        "no scene edit \"{what}\" (create, insert, duplicate, delete, clear, append)"
                    )));
                };
                act(&sh, Action::SceneEdit(w));
                Ok(())
            })?,
        )?;
        let sh = shared.clone();
        d.set(
            "section_edit",
            lua.create_function(move |_, what: String| {
                let Some(&w) = ["create", "duplicate", "delete"].iter().find(|w| **w == what) else {
                    return Err(mlua::Error::runtime(format!("no section edit \"{what}\" (create, duplicate, delete)")));
                };
                act(&sh, Action::SectionEdit(w));
                Ok(())
            })?,
        )?;
    }
    // The library (BROWSE): the content kind (1–7), user content (else factory), a
    // product, a filter row (`nil` clears it), the
    // result focus moved; the focused result loaded, preheard or made a favourite (or
    // not); favourites only.
    request!("browse_kind", (n: usize) => Action::Browse(Browse::Kind(index(n, "a content kind")?.min(6))));
    request!("browse_user", (on: bool) => Action::Browse(Browse::User(on)));
    request!("browse_vendor", (n: Option<usize>) => Action::Browse(Browse::Vendor(n.map(|n| index(n, "a vendor")).transpose()?)));
    request!("browse_product", (n: Option<usize>) => Action::Browse(Browse::Product(n.map(|n| index(n, "a product")).transpose()?)));
    request!("browse_bank", (which: usize, n: Option<usize>) => {
        let which = index(which, "a bank level")?;
        if which > 1 {
            return Err(mlua::Error::runtime("a bank level is 1 (Bank) or 2 (Sub-bank)"));
        }
        Action::Browse(Browse::Bank(which, n.map(|n| index(n, "a value")).transpose()?))
    });
    request!("browse_attribute", (which: usize, n: Option<usize>) => {
        let which = index(which, "an attribute")?;
        if which > 2 {
            return Err(mlua::Error::runtime("an attribute is 1 (Type), 2 (Sub-Type) or 3 (third-level Type or Character)"));
        }
        Action::Browse(Browse::Attribute(which, n.map(|n| index(n, "a value")).transpose()?))
    });
    request!("browse_focus", (by: i64) => Action::Browse(Browse::Focus(by)));
    request!("browse_load", () => Action::Browse(Browse::Load));
    request!("browse_favorites", () => Action::Browse(Browse::Favorites));
    request!("browse_set_favorite", () => Action::Browse(Browse::SetFavorite));
    request!("browse_prehear", () => Action::Browse(Browse::Prehear));
    request!("browse_locate", () => Action::Browse(Browse::Locate));
    request!("browse_quick", (on: bool) => Action::Browse(Browse::Quick(on)));
    request!("browse_routing", (on: bool) => Action::Browse(Browse::Routing(on)));
    request!("browse_patterns", (on: bool) => Action::Browse(Browse::Patterns(on)));
    request!("song_view", (on: bool) => Action::SongView(on));
    request!("mixer_view", (on: bool) => Action::MixerView(on));
    request!("preferences", (on: bool) => Action::Preferences(on));
    request!("move_section", (next: bool) => Action::SectionMove(next));
    request!("section_scene", (next: bool) => Action::SectionScene(next));
    request!("section_length", (ticks: i64) => Action::SectionLength(ticks.max(1)));
    request!("load_module", (n: Option<usize>) => Action::LoadModule(n.map(|n| index(n, "a module")).transpose()?));
    indexed!("focus_group", "a group", Action::FocusGroup);
    indexed!("focus_scene", "a scene", Action::FocusScene);
    indexed!("launch_scene", "a scene", Action::LaunchScene);
    indexed!("show_scenes", "a scene", Action::ShowScenes);
    request!("new_pattern", (group: usize, place: Option<usize>) => {
        let group = index(group, "a group")?;
        match place {
            Some(place) => Action::NewPatternAt { group, slot: index(place, "a place")? },
            None => Action::NewPatternIn(group),
        }
    });
    indexed!("focus_section", "a section", Action::FocusSection);
    indexed!("pick_pattern", "a pattern", Action::PickPattern);
    let sh = shared.clone();
    d.set(
        "scene_pattern",
        lua.create_function(move |_, (group, pattern): (usize, Option<usize>)| {
            let group = index(group, "a group")?;
            let pattern = pattern.map(|p| index(p, "a pattern")).transpose()?;
            act(&sh, Action::ScenePattern { group, pattern });
            Ok(())
        })?,
    )?;
    indexed!("touch_write", "a knob", Action::TouchWrite);
    // The Sampling page (docs/controller-api.md "Sampling").
    request!("sampling", (open: bool) => Action::Sampling(open));
    {
        let sh = shared.clone();
        d.set(
            "sampling_tab",
            lua.create_function(move |_, tab: usize| {
                let tab = index(tab, "a tab")?;
                if tab > 4 {
                    return Err(mlua::Error::runtime("sampling_tab: 1 RECORD … 4 ZONE, 5 LAYERS"));
                }
                act(&sh, Action::SamplingTab(tab));
                Ok(())
            })?,
        )?;
    }
    {
        let sh = shared.clone();
        d.set(
            "sampling_knob",
            lua.create_function(move |_, (page, knob, value): (usize, usize, f64)| {
                act(&sh, Action::SamplingKnob { page: index(page, "a page")?, knob: index(knob, "a knob")?, value });
                Ok(())
            })?,
        )?;
    }
    {
        // A sample's slices and zones count from 1, its frames from 0.
        let sh = shared.clone();
        d.set(
            "sampling_call",
            lua.create_function(move |_, (what, a, b): (String, Option<f64>, Option<f64>)| {
                use crate::SamplingCall as C;
                let n = |x: Option<f64>, what: &str| -> mlua::Result<usize> {
                    index(x.ok_or_else(|| mlua::Error::runtime(format!("sampling_call: {what} wanted")))?.round().max(0.0) as usize, what)
                };
                let frame = |x: Option<f64>| x.unwrap_or(0.0).max(0.0);
                let call = match what.as_str() {
                    "edit" => C::Edit(n(a, "an edit function")? + 1),
                    "auto_loop" => C::AutoLoop,
                    "stems" => C::Stems,
                    "cancel_stems" => C::CancelStems,
                    "view" => C::View(frame(a), frame(b)),
                    "split_slice" => C::SplitSlice(n(a, "a slice")?),
                    "remove_slice" => C::RemoveSlice(n(a, "a slice")?),
                    "clear_slices" => C::ClearSlices,
                    // (1: exactly at the playhead, not on the sample's nearest 1/8 note.)
                    "catch_slice" => C::CatchSlice(a.is_some_and(|x| x >= 0.5)),
                    "keep_slice" => C::KeepSlice(n(a, "a slice")?),
                    "key_shift" => C::KeyShift(n(a, "a slice")?),
                    "reroll" => C::Reroll,
                    "move_slice" => C::MoveSlice(n(a, "a slice")?, frame(b) as usize),
                    "apply_slices" => C::ApplySlices,
                    "apply_take_layer" => C::ApplyTakeLayer,
                    "sampler_mode" => C::SamplerMode(match a.map(|x| x.round() as i64) {
                        Some(m @ 1..=3) => (m - 1) as u8,
                        _ => return Err(mlua::Error::runtime("sampling_call: a mode wanted (1 Original, 2 Advanced, 3 Layers)")),
                    }),
                    // (1: go ahead; else drop it.)
                    "sampler_answer" => C::SamplerAnswer(a.is_some_and(|x| x >= 0.5)),
                    "remove_zone" => C::RemoveZone(n(a, "a zone")?),
                    "focus_zone" => C::FocusZone(n(a, "a zone")?),
                    "prehear" => C::Prehear(frame(a) as usize, frame(b) as usize),
                    "double_bpm" => C::ScaleBpm(true),
                    "halve_bpm" => C::ScaleBpm(false),
                    "to_project" => C::ToProject,
                    "match_key" => C::MatchKey,
                    "reanalyze" => C::Reanalyze,
                    "lane_mute" => C::LaneMute(n(a, "a stem lane")?),
                    "lane_solo" => C::LaneSolo(n(a, "a stem lane")?),
                    // (What: 1 its root, 2 its tempo, 3 both.)
                    "lane_hear" => {
                        let what = b.map_or(3, |x| x.round() as i64);
                        C::LaneHear(n(a, "a stem lane")?, what != 2, what != 1)
                    }
                    "warp_markers" => C::Warp(0),
                    "warp_quantize" => C::Warp(1),
                    "warp_clear" => C::Warp(2),
                    "convert" => C::Convert,
                    "focus_layer" => C::FocusLayer(n(a, "a layer")?),
                    "layer_mute" => C::LayerMute(n(a, "a layer")?),
                    "layer_solo" => C::LayerSolo(n(a, "a layer")?),
                    "remove_layer" => C::RemoveLayer(n(a, "a layer")?),
                    "layer_level" => C::LayerLevel(a.unwrap_or(0.0).clamp(0.0, 1.0)),
                    "spread_layers" => C::SpreadLayers,
                    _ => return Err(mlua::Error::runtime(format!("no sampling call \"{what}\""))),
                };
                act(&sh, Action::SamplingCall(call));
                Ok(())
            })?,
        )?;
    }
    request!("record_sample", (cancel: Option<bool>) => Action::RecordSample(if cancel == Some(true) { crate::RecordPress::Cancel } else { crate::RecordPress::Toggle }));
    {
        let sh = shared.clone();
        d.set(
            "take",
            lua.create_function(move |_, (n, delete): (usize, Option<bool>)| {
                act(&sh, Action::Take { index: index(n, "a take")?, delete: delete == Some(true) });
                Ok(())
            })?,
        )?;
    }
    {
        // The focused sample's peaks, a column of the display each: `overview` (the
        // whole sample) or `detail` (the frames shown), as min, max, min, max …
        let sh = shared.clone();
        d.set(
            "peaks",
            lua.create_function(move |lua, which: String| {
                let v = &sh.borrow().view;
                let Some(s) = &v.sampling.sample else { return lua.create_table() };
                // ("lane<n>": the nth stem lane shown, over the frames shown; "layer<n>":
                // the nth layer's whole sample.)
                let nth = |prefix: &str| which.strip_prefix(prefix).and_then(|n| n.parse::<usize>().ok()).map(|n| n.wrapping_sub(1));
                let lane = nth("lane").and_then(|n| s.lanes.get(n)).map(|l| &l.detail);
                let layer = nth("layer").and_then(|n| s.layers.get(n)).map(|l| &l.detail);
                let peaks = match lane.or(layer) {
                    Some(detail) => detail,
                    None if which == "detail" => &s.detail,
                    None => &s.overview,
                };
                lua.create_sequence_from(peaks.iter().flat_map(|&(lo, hi)| [lo, hi]))
            })?,
        )?;
    }
    crate::pad_pictures::install(lua, &d, shared)?;
    indexed!("focus_sound", "a sound", Action::FocusSound);
    {
        let sh = shared.clone();
        d.set(
            "select_pad",
            lua.create_function(move |_, (n, multi): (usize, bool)| {
                act(&sh, Action::SelectPad { index: index(n, "a sound")?, multi });
                Ok(())
            })?,
        )?;
    }
    request!("select_all_sounds", () => Action::SelectAllSounds);
    request!("select_no_sounds", () => Action::SelectNoSounds);
    indexed!("mute_group", "a group", Action::MuteGroup);
    indexed!("solo_group", "a group", Action::SoloGroup);
    indexed!("mute_sound", "a sound", Action::MuteSound);
    indexed!("solo_sound", "a sound", Action::SoloSound);
    indexed!("erase_sound", "a sound", Action::EraseSound);
    indexed!("reset_sound", "a sound", Action::ResetSound);
    indexed!("delete_group", "a group", Action::DeleteGroup);
    indexed!("level", "a level", Action::Level);
    indexed!("page_group", "a page group", Action::PageGroup);
    {
        let sh = shared.clone();
        d.set(
            "lock",
            lua.create_function(move |_, (what, n): (String, Option<mlua::Value>)| {
                const WHAT: [&str; 11] =
                    ["button", "pad", "slot", "update", "delete", "delete_slot", "bank", "morph", "morph_mode", "morph_time", "morph_grid"];
                let Some(&what) = WHAT.iter().find(|w| **w == what) else {
                    return Err(mlua::Error::runtime(format!("no lock command \"{what}\" ({})", WHAT.join(", "))));
                };
                let n = match (what, n) {
                    // (Pads and slots count from 1, as the pages count.)
                    ("pad" | "slot" | "delete_slot", Some(mlua::Value::Integer(n))) if n >= 1 => n as usize - 1,
                    ("pad" | "slot" | "delete_slot", _) => return Err(mlua::Error::runtime(format!("lock(\"{what}\", n): n from 1"))),
                    ("bank", Some(mlua::Value::Integer(n))) => usize::from(n > 0),
                    (_, Some(mlua::Value::Boolean(on))) => usize::from(on),
                    (_, Some(mlua::Value::Integer(n))) if n >= 0 => n as usize,
                    (_, _) => 0,
                };
                act(&sh, Action::Lock(what, n));
                Ok(())
            })?,
        )?;
    }
    let sh = shared.clone();
    d.set(
        "strip",
        lua.create_function(move |_, (what, value): (String, f64)| {
            const WHAT: [&str; 5] = ["pitch", "mod", "perform_touch", "perform", "perform_release"];
            let Some(&what) = WHAT.iter().find(|w| **w == what) else {
                return Err(mlua::Error::runtime(format!("no strip \"{what}\" ({})", WHAT.join(", "))));
            };
            let value = if what == "pitch" { value.clamp(-1.0, 1.0) } else { value.clamp(0.0, 1.0) };
            act(&sh, Action::Strip(what, value));
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "strip_note",
        lua.create_function(move |_, (sound, pitch, velocity, on): (usize, i64, i64, bool)| {
            if sound < 1 {
                return Err(mlua::Error::runtime("strip_note(sound, ...): sound from 1"));
            }
            act(&sh, Action::StripNote { sound: sound - 1, pitch: pitch.clamp(0, 127), velocity: velocity.clamp(1, 127), on });
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "edit",
        lua.create_function(move |_, what: String| {
            const WHAT: [&str; 7] = ["undo", "redo", "undo_step", "redo_step", "copy", "paste", "clear_modulation"];
            let Some(&what) = WHAT.iter().find(|w| **w == what) else {
                return Err(mlua::Error::runtime(format!("no edit \"{what}\" ({})", WHAT.join(", "))));
            };
            act(&sh, Action::Edit(what));
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "perform_fx",
        lua.create_function(move |_, ()| {
            act(&sh, Action::PerformFx);
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "note_repeat",
        lua.create_function(move |_, (what, value): (String, mlua::Value)| {
            const WHAT: [&str; 17] = [
                "on",
                "type",
                "rate",
                "rate_unit",
                "sequence",
                "octaves",
                "dynamic",
                "gate",
                "retrigger",
                "repeat",
                "offset",
                "inversion",
                "min_key",
                "max_key",
                "hold",
                "locked",
                "preset",
            ];
            let Some(&what) = WHAT.iter().find(|w| **w == what) else {
                return Err(mlua::Error::runtime(format!("no Note Repeat setting \"{what}\" ({})", WHAT.join(", "))));
            };
            let value = match value {
                mlua::Value::Boolean(on) => f64::from(u8::from(on)),
                mlua::Value::Integer(n) => n as f64,
                mlua::Value::Number(n) => n,
                _ => return Err(mlua::Error::runtime(format!("note_repeat(\"{what}\", value): a number or a boolean"))),
            };
            act(&sh, Action::Repeat(what, value));
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "slot_edit",
        lua.create_function(move |_, what: String| {
            const WHAT: [&str; 5] = ["edit", "move_left", "move_right", "bypass", "remove"];
            let Some(&what) = WHAT.iter().find(|w| **w == what) else {
                return Err(mlua::Error::runtime(format!("no slot command \"{what}\" ({})", WHAT.join(", "))));
            };
            act(&sh, Action::SlotEdit(what));
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "events",
        lua.create_function(move |_, (what, n): (String, Option<i64>)| {
            const WHAT: [&str; 27] = [
                "nudge",
                "nudge_fine",
                "pitch",
                "velocity",
                "velocity_by",
                "length",
                "length_fine",
                "probability",
                "ratchet",
                "ratchet_shape",
                "ratchet_target",
                "nudge_shown",
                "nudge_shown_fine",
                "transpose",
                "transpose_scale",
                "quantize",
                "quantize_half",
                "clear",
                "clear_all",
                "velocity_to",
                "probability_to",
                "select_all",
                "select_none",
                "select_sound",
                "select_pitch",
                "erase_pitch",
                "select_step",
            ];
            let Some(&what) = WHAT.iter().find(|w| **w == what) else {
                return Err(mlua::Error::runtime(format!("no events command \"{what}\" ({})", WHAT.join(", "))));
            };
            let n = n.unwrap_or(0);
            let n = match what {
                // (Sounds count from 1, as the pages count.)
                "select_sound" => index(usize::try_from(n).unwrap_or(0), "a sound")? as i64,
                "transpose" | "transpose_scale" | "select_pitch" | "erase_pitch" | "clear_all" | "velocity_by" | "velocity_to"
                | "probability_to" => n,
                _ => n.signum(),
            };
            act(&sh, Action::Events(what, n));
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "step",
        lua.create_function(move |_, (at, length, velocity): (i64, i64, i64)| {
            act(&sh, Action::StepToggle { at: at.max(0), length: length.max(1), velocity: velocity.clamp(0, 127) });
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "step_notes",
        lua.create_function(move |_, (at, length, velocity, pitches): (i64, i64, i64, Vec<i64>)| {
            let mut list = [128; 16];
            for (to, p) in list.iter_mut().zip(pitches) {
                *to = p.clamp(0, 127);
            }
            let pitches = list;
            act(&sh, Action::StepNotes { at: at.max(0), length: length.max(1), velocity: velocity.clamp(0, 127), pitches });
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "step_mod_at",
        lua.create_function(move |_, (at, length): (Option<i64>, Option<i64>)| {
            act(&sh, Action::StepModAt(at.map(|at| (at.max(0), length.unwrap_or(1).max(1)))));
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "step_mod",
        lua.create_function(move |_, (from, length, held, knob, inc): (i64, i64, Vec<usize>, usize, f64)| {
            let pads = held.iter().filter(|p| (1..=16).contains(*p)).fold(0u16, |m, p| m | 1 << (p - 1));
            if !(1..=8).contains(&knob) {
                return Err(mlua::Error::runtime(format!("no knob {knob} (1-8)")));
            }
            act(&sh, Action::StepMod { from, length: length.max(1), pads, knob: knob - 1, inc });
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "select_steps",
        lua.create_function(move |_, (from, length, held): (i64, i64, Vec<usize>)| {
            let pads = held.iter().filter(|p| (1..=16).contains(*p)).fold(0u16, |m, p| m | 1 << (p - 1));
            act(&sh, Action::SelectSteps { from, length: length.max(1), pads });
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "select_events",
        lua.create_function(move |_, (start, end, low, high): (i64, i64, Option<i64>, Option<i64>)| {
            act(&sh, Action::EventsRange { start, end, low: low.unwrap_or(0).clamp(0, 127), high: high.unwrap_or(127).clamp(0, 127) });
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "lfo",
        lua.create_function(move |_, (what, pad, value): (String, usize, Option<f64>)| {
            const WHAT: [&str; 19] = [
                "focus",
                "create",
                "remove",
                "mute",
                "shape",
                "sync",
                "trigger_focused",
                "rate",
                "phase",
                "level",
                "quantize",
                "trigger",
                "fade",
                "env",
                "retrigger",
                "attack",
                "decay",
                "sustain",
                "release",
            ];
            let Some(what) = WHAT.iter().find(|w| **w == what) else {
                return Err(mlua::Error::runtime(format!("lfo(what, pad, value): what is one of {}", WHAT.join(", "))));
            };
            if !(1..=16).contains(&pad) {
                return Err(mlua::Error::runtime("lfo pads count from 1 to 16"));
            }
            act(&sh, Action::Lfo(what, pad, value.unwrap_or(0.0)));
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "mod_slot",
        lua.create_function(move |_, (slot, row, steps): (usize, usize, i64)| {
            if slot < 1 || !(1..=7).contains(&row) {
                return Err(mlua::Error::runtime("mod_slot(slot, row, steps): slots count from 1, rows from 1 to 7 (7: route mode)"));
            }
            act(&sh, Action::ModSlot(slot - 1, row - 1, steps));
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "mod_slots_closed",
        lua.create_function(move |_, ()| {
            act(&sh, Action::ModSlotsClosed);
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "set_macro",
        lua.create_function(move |_, (knob, level): (usize, usize)| {
            if knob > 8 || level > 2 {
                return Err(mlua::Error::runtime("set_macro(knob 1-8, level 0 master, 1 group, 2 sound)"));
            }
            act(&sh, Action::SetMacro { knob: index(knob, "a knob")?, level });
            Ok(())
        })?,
    )?;
    // What a controller with no screens needs: edits by target rather than by focus, and
    // the values it shows on its strips.
    request!("choke_all", () => Action::ChokeAll);
    request!("delete_pattern", (group: usize, pattern: usize) => Action::DeletePattern { group: index(group, "a group")?, pattern: index(pattern, "a pattern")? });
    request!("toggle_audio_loop", (group: usize, sound: usize) => Action::ToggleAudioLoop {
        group: index(group, "a group")?,
        sound: index(sound, "a sound")?,
    });
    request!("copy_pattern", (group: usize, from: usize, to: usize) => Action::CopyPattern {
        group: index(group, "a group")?,
        from: index(from, "a pattern")?,
        to: index(to, "a pattern")?,
    });
    indexed!("delete_scene", "a scene", Action::DeleteScene);
    request!("copy_scene", (from: usize, to: usize) => Action::CopyScene { from: index(from, "a scene")?, to: index(to, "a scene")? });
    request!("bounce", (group: usize, sound: usize) => Action::Bounce { group: index(group, "a group")?, sound: index(sound, "a sound")? });
    request!("move_sound", (group: usize, from: usize, to: usize) => Action::MoveSound {
        group: index(group, "a group")?,
        from: index(from, "a sound")?,
        to: index(to, "a sound")?,
    });
    request!("move_group", (from: usize, to: usize) => Action::MoveGroup { from: index(from, "a group")?, to: index(to, "a group")? });
    request!("copy_group", (from: usize, to: usize) => Action::CopyGroup { from: index(from, "a group")?, to: index(to, "a group")? });
    request!("duplicate_group", (from: usize, to: usize, with_events: bool) => Action::DuplicateGroup {
        from: index(from, "a group")?,
        to: index(to, "a group")?,
        with_events,
    });
    request!("duplicate_clip", () => Action::DuplicateClip);
    request!("duplicate_scene", (from: usize, to: usize) => Action::DuplicateSceneTo {
        from: index(from, "a scene")?, to: index(to, "a scene")?,
    });
    request!("duplicate_section", (from: usize, to: usize) => Action::DuplicateSectionTo {
        from: index(from, "a section")?, to: index(to, "a section")?,
    });
    request!("copy_sound", (from: usize, to: usize) => Action::CopySound { from: index(from, "a sound")?, to: index(to, "a sound")? });
    request!("duplicate_sound", (from_group: usize, from: usize, to_group: usize, to: usize, with_events: bool) => Action::DuplicateSound {
        source: (index(from_group, "a group")?, index(from, "a sound")?),
        destination: (index(to_group, "a group")?, index(to, "a sound")?),
        with_events,
    });
    request!("set_send", (group: usize, sound: Option<usize>, aux: usize, level: f64) => {
        let (group, sound) = channel(group, sound)?;
        Action::SetSend { group, sound, aux: index(aux, "an aux send")?.min(1), level: level.clamp(0.0, 1.0) }
    });
    request!("set_swing", (group: Option<usize>, sound: Option<usize>, amount: f64) => Action::SetChannelSwing {
        group: group.map(|g| index(g, "a group")).transpose()?,
        sound: sound.map(|s| index(s, "a sound")).transpose()?,
        amount: amount.clamp(0.0, 100.0),
    });
    request!("set_tune", (group: usize, sound: Option<usize>, semitones: f64) => {
        let (group, sound) = channel(group, sound)?;
        Action::SetTune { group, sound, semitones: semitones.clamp(-36.0, 36.0) }
    });
    request!("cue_db", (db: f64) => Action::CueDb(db.min(MAX_DB)));
    request!("input_db", (input: usize, db: f64) => Action::InputDb(index(input, "an input")?.min(1), db.min(MAX_DB)));
    request!("watch_input", (on: bool) => Action::WatchInput(on));
    request!("library", (open: bool) => Action::Library(open));
    indexed!("reset_knob", "a knob", Action::ResetKnob);
    request!("perform_mode", (group: usize, mode: usize) => Action::PerformMode { group: index(group, "a group")?, mode: index(mode, "a mode")?.min(7) });
    request!("settings_wanted", (on: bool) => Action::SettingsWanted(on));
    // A level as stored (0..1, 0.75 unity) in dB, and back: strips work in travel.
    d.set("level_to_db", lua.create_function(|_, level: f64| Ok(deckard_model::level_db(level.clamp(0.0, 1.0))))?)?;
    d.set("db_to_level", lua.create_function(|_, db: f64| Ok(deckard_model::level_from_db(db)))?)?;
    let sh = shared.clone();
    d.set(
        "turn_knob",
        lua.create_function(move |_, (knob, amount, fine): (usize, f64, Option<bool>)| {
            if knob > 8 {
                return Err(mlua::Error::runtime("there are 8 knobs"));
            }
            act(&sh, Action::Turn { knob: index(knob, "a knob")?, inc: amount, fine: fine.unwrap_or(false) });
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "erase_knob",
        lua.create_function(move |_, knob: usize| {
            if knob > 8 {
                return Err(mlua::Error::runtime("there are 8 knobs"));
            }
            act(&sh, Action::EraseKnob(index(knob, "a knob")?));
            Ok(())
        })?,
    )?;
    let sh = shared.clone();
    d.set(
        "step_knob",
        lua.create_function(move |_, (knob, steps, fine): (usize, i64, Option<bool>)| {
            if knob > 8 {
                return Err(mlua::Error::runtime("there are 8 knobs"));
            }
            act(&sh, Action::StepKnob { knob: index(knob, "a knob")?, steps, fine: fine.unwrap_or(false) });
            Ok(())
        })?,
    )?;

    // The Jam script's focused OSO page (`deckard.oso(page)`): the host stores it so
    // the viewer reads it without Lua, mirroring `leds` and the status line. Holes
    // are `false` (never an empty label); `sub`/`group` are nil where the reference
    // leaves the row blank. The cursor (`focus`) and its edit flag come from the script
    // on every page; the strip draws them and routes the ENCODER to the script.
    let sh = shared.clone();
    d.set(
        "oso",
        lua.create_function(move |_, page: Table| {
            let title: String = page.get("title")?;
            let cur: usize = page.get("page")?;
            let total: usize = page.get("pages")?;
            let pages = total.max(1);
            let slots_t: Table = page.get("slots")?;
            let len = slots_t.len()? as usize;
            let mut slots = Vec::with_capacity(len);
            for i in 1..=len {
                let v: Value = slots_t.get(i)?;
                let slot = match v {
                    Value::Nil => None,
                    Value::Boolean(false) => None,
                    Value::Table(t) => {
                        // (The script's own key stays in the script: see `OsoSlot`.)
                        // No display text is no slot: a hole, as `false` is, rather than an
                        // error that stops the device's script.
                        let value: Option<String> = t.get("value")?;
                        match value.filter(|v| !v.is_empty()) {
                            None => None,
                            Some(value) => {
                                let sub: Option<String> = t.get("sub")?;
                                let group: Option<String> = t.get("group")?;
                                let sub = sub.filter(|s| !s.is_empty());
                                let group = group.filter(|s| !s.is_empty());
                                Some(OsoSlot { value, sub, group })
                            }
                        }
                    }
                    _ => return Err(mlua::Error::runtime("oso slots hold tables or false")),
                };
                slots.push(slot);
            }
            let focus: Option<usize> = page.get("focus")?;
            let editing: Option<bool> = page.get("editing")?;
            sh.borrow_mut().oso = Some(OsoPage {
                title,
                page: cur.clamp(1, pages),
                pages,
                slots,
                focus: focus.unwrap_or(0),
                editing: editing.unwrap_or(false),
            });
            Ok(())
        })?,
    )?;
    lua.globals().set("deckard", d)
}

/// The loudest a channel's level goes (dB).
const MAX_DB: f64 = 10.0;

/// An amplitude in dB (−∞ for silence).
fn db(amplitude: f32) -> f64 {
    if amplitude > 0.0 { 20.0 * f64::from(amplitude).log10() } else { f64::NEG_INFINITY }
}

/// A channel's Mixer fields on its table.
fn mix(lua: &Lua, t: &Table, m: &crate::MixView) -> mlua::Result<()> {
    t.set("level", m.level)?;
    t.set("pan", m.pan)?;
    t.set("meter", lua.create_sequence_from([db(m.meter.0), db(m.meter.1)])?)?;
    t.set("headroom", db(m.headroom))?;
    t.set("aux", lua.create_sequence_from(m.aux)?)?;
    t.set("swing", m.swing)?;
    t.set("tune", m.tune)?;
    let plugins = lua.create_table()?;
    for (i, &(instrument, active)) in m.plugins.iter().enumerate() {
        let p = lua.create_table()?;
        p.set("instrument", instrument)?;
        p.set("active", active)?;
        plugins.set(i + 1, p)?;
    }
    t.set("plugins", plugins)
}

/// The library as BROWSE shows it (counts from 1).
fn browser(lua: &Lua, b: &crate::BrowserView, screen_rows: Option<usize>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("filter_revision", b.filter_revision)?;
    t.set("kind", b.kind + 1)?;
    t.set("user", b.user)?;
    t.set("vendors", browser_choice(lua, &b.vendors, b.vendor, b.vendor.as_slice())?)?;
    t.set("products", lua.create_sequence_from(b.products.iter().map(String::as_str))?)?;
    t.set("product", b.product.map(|p| p + 1))?;
    t.set("banks", browser_choices(lua, &b.banks, &[])?)?;
    t.set("attributes", browser_choices(lua, &b.attributes, &b.attribute_selected)?)?;
    let count = b.results.len();
    let first = screen_rows.map_or(0, |rows| b.focus.saturating_sub(rows / 2).min(count.saturating_sub(rows)));
    let rows = screen_rows.unwrap_or(count).min(count);
    if screen_rows.is_some() {
        t.set("first_result", first + 1)?;
        t.set("result_count", count)?;
    }
    let results = lua.create_table_with_capacity(rows, 0)?;
    for (i, (name, favorite)) in b.results.iter().skip(first).take(rows).enumerate() {
        let r = lua.create_table()?;
        r.set("name", name.as_str())?;
        r.set("favorite", *favorite)?;
        results.set(i + 1, r)?;
    }
    t.set("results", results)?;
    t.set("focus", b.focus + 1)?;
    t.set("busy", b.busy)?;
    t.set("favorites", b.favorites)?;
    t.set("routing", b.routing)?;
    t.set("patterns", b.patterns)?;
    t.set("rack_import_failure", b.rack_import_failure)?;
    Ok(t)
}

fn browser_choices(lua: &Lua, choices: &[(Vec<String>, Option<usize>)], selections: &[Vec<usize>]) -> mlua::Result<Table> {
    let list = lua.create_table()?;
    for (i, (values, chosen)) in choices.iter().enumerate() {
        let selected = selections.get(i).map(Vec::as_slice).filter(|selected| !selected.is_empty()).unwrap_or(chosen.as_slice());
        list.set(i + 1, browser_choice(lua, values, *chosen, selected)?)?;
    }
    Ok(list)
}

fn browser_choice(lua: &Lua, values: &[String], chosen: Option<usize>, selected: &[usize]) -> mlua::Result<Table> {
    let entry = lua.create_table()?;
    entry.set("values", lua.create_sequence_from(values.iter().map(String::as_str))?)?;
    entry.set("chosen", chosen.or(selected.first().copied()).map(|index| index + 1))?;
    entry.set("selected", lua.create_sequence_from(selected.iter().map(|index| index + 1))?)?;
    Ok(entry)
}

/// `deckard.scales`: Keyboard and Chords mode's lists, as Maschine has them
/// (`deckard_model::scale_tables`): the banks; each bank's scales by full and short
/// name, and the semitones above the root each one plays; the chord modes, the chord
/// types for each, and the chord positions.
fn scales(lua: &Lua) -> mlua::Result<Table> {
    use deckard_model::scale_tables as st;
    let t = lua.create_table()?;
    t.set("banks", lua.create_sequence_from(st::BANKS)?)?;
    let (names, short, steps) = (lua.create_table()?, lua.create_table()?, lua.create_table()?);
    for b in 0..st::BANKS.len() {
        names.set(b + 1, lua.create_sequence_from(st::SCALES[b])?)?;
        short.set(b + 1, lua.create_sequence_from(st::SCALES_SHORT[b])?)?;
        let bank = lua.create_table()?;
        for k in 0..15 {
            let snap = &st::SNAP[b * 15 + k];
            bank.set(k + 1, lua.create_sequence_from((0..12).filter(|&i| snap[i] == 0))?)?;
        }
        steps.set(b + 1, bank)?;
    }
    t.set("names", names)?;
    t.set("short", short)?;
    t.set("steps", steps)?;
    t.set("chord_modes", lua.create_sequence_from(st::CHORD_SCREEN_MODES)?)?;
    t.set("chord_modes_short", lua.create_sequence_from(st::CHORD_SCREEN_MODES_SHORT)?)?;
    t.set("chords_chromatic", lua.create_sequence_from(st::CHORDS_CHROMATIC)?)?;
    t.set("chords_chromatic_short", lua.create_sequence_from(st::CHORDS_CHROMATIC_SHORT)?)?;
    t.set("chords_scale", lua.create_sequence_from(st::CHORDS_SCALE)?)?;
    t.set("chord_sets", lua.create_sequence_from(st::CHORD_SETS)?)?;
    t.set("chord_sets_short", lua.create_sequence_from(st::CHORD_SETS_SHORT)?)?;
    t.set("user_chord_sets", lua.create_sequence_from(st::USER_CHORD_SETS)?)?;
    t.set("positions", lua.create_sequence_from(st::CHORD_POSITIONS)?)?;
    Ok(t)
}

/// The parts of `deckard.state()` made only when a script reads them ([`lazy`]).
const STATE_PARTS: &[&str] = &[
    "scenes",
    "lfos",
    "mod_slots",
    "sections",
    "notes",
    "browser",
    "browser_window",
    "recent",
    "settings",
    "lock",
    "sampling",
    "note_repeat",
    "groups",
    "control",
    "jam_share",
    "ni",
];

/// The parts of a group's table made only when a script reads them.
const GROUP_PARTS: &[&str] = &["patterns", "sounds"];

/// The app as the scripts see it (docs/controller-api.md, `deckard.state()`): its values
/// now, its lists and tables ([`STATE_PARTS`]) when first read.
fn state(lua: &Lua, v: &Rc<View>) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    state_top(lua, &t, v)?;
    attach_lazy(lua, &t, v.clone(), None, "deckard.state_mt")?;
    Ok(t)
}

/// `deckard.state()`'s values (not its parts) from `v`, written over what `t` had.
fn state_top(lua: &Lua, t: &Table, v: &View) -> mlua::Result<()> {
    t.raw_set("project", v.project.as_str())?;
    t.raw_set("project_file", v.project_file)?;
    let wifi = lua.create_table()?;
    wifi.set("available", v.wifi.available)?;
    wifi.set("busy", v.wifi.busy)?;
    wifi.set("status", v.wifi.status.as_str())?;
    wifi.set("hotspot", v.wifi.hotspot)?;
    wifi.set("hotspot_name", v.wifi.hotspot_name.as_str())?;
    wifi.set("hotspot_password", v.wifi.hotspot_password.as_str())?;
    wifi.set("address", v.wifi.address.as_str())?;
    wifi.set("ssh_available", v.wifi.ssh_available)?;
    wifi.set("ssh", v.wifi.ssh)?;
    wifi.set("ssh_password", v.wifi.ssh_password.as_str())?;
    wifi.set("files_available", v.wifi.files_available)?;
    wifi.set("files", v.wifi.files)?;
    wifi.set("files_port", v.wifi.files_port)?;
    wifi.set("files_password", v.wifi.files_password.as_str())?;
    wifi.set("paired", lua.create_sequence_from(v.wifi.paired.iter().map(String::as_str))?)?;
    let nets = lua.create_table()?;
    for n in &v.wifi.networks {
        let nt = lua.create_table()?;
        nt.set("ssid", n.ssid.as_str())?;
        nt.set("signal", n.signal)?;
        nt.set("secure", n.secure)?;
        nt.set("in_use", n.in_use)?;
        nt.set("saved", n.saved)?;
        nets.push(nt)?;
    }
    wifi.set("networks", nets)?;
    t.raw_set("wifi", wifi)?;
    let folders = lua.create_table()?;
    folders.set("root", v.folders.root.as_str())?;
    folders.set("path", v.folders.path.as_str())?;
    folders.set("top", v.folders.top)?;
    folders.set("from", v.folders.from.as_deref())?;
    let entries = lua.create_table()?;
    for e in &v.folders.entries {
        let et = lua.create_table()?;
        et.set("name", e.name.as_str())?;
        et.set("folder", e.folder)?;
        entries.push(et)?;
    }
    folders.set("entries", entries)?;
    t.raw_set("folders", folders)?;
    t.raw_set("notice", v.notice.as_deref())?;
    let naming = lua.create_table()?;
    naming.set("taken", v.naming.taken.as_str())?;
    naming.set("saved", v.naming.saved)?;
    naming.set("error", v.naming.error.as_str())?;
    t.raw_set("naming", naming)?;
    match &v.ask {
        Some(a) => {
            let at = lua.create_table()?;
            at.set("question", a.question.as_str())?;
            at.set("revert", a.revert)?;
            t.raw_set("ask", at)?;
        }
        None => t.raw_set("ask", Value::Nil)?,
    }
    match &v.bounce {
        Some(b) => {
            let bt = lua.create_table()?;
            bt.set("progress", b.progress)?;
            t.raw_set("bounce", bt)?;
        }
        None => t.raw_set("bounce", Value::Nil)?,
    }
    t.raw_set("scene_name", v.scene_name.as_str())?;
    t.raw_set("scene_palette", v.scene_color)?;
    t.raw_set("lfo_focus", v.lfo_focus)?;
    t.raw_set("scene", v.scene + 1)?;
    t.raw_set("playing_scene", v.playing_scene.map(|s| s + 1))?;
    t.raw_set("queued_scene", v.queued_scene.map(|s| s + 1))?;
    t.raw_set("song_view", v.song_view)?;
    t.raw_set("section", v.section.map(|s| s + 1))?;
    t.raw_set("pattern", v.pattern + 1)?;
    t.raw_set("pattern_start", v.pattern_start)?;
    t.raw_set("pattern_length", v.pattern_length)?;
    t.raw_set("pattern_auto", v.pattern_auto)?;
    t.raw_set("pattern_position", v.pattern_position)?;
    t.raw_set("tempo", v.tempo)?;
    t.raw_set("swing", v.swing)?;
    t.raw_set(
        "variation",
        match &v.variation {
            None => mlua::Value::Nil,
            Some(x) => {
                let t2 = lua.create_table()?;
                t2.set("mode", x.mode)?;
                t2.set("velocity_lo", x.velocity_lo)?;
                t2.set("velocity_hi", x.velocity_hi)?;
                t2.set("time_shift", x.time_shift)?;
                t2.set("probability", x.probability)?;
                t2.set("note_lo", x.note_lo)?;
                t2.set("note_hi", x.note_hi)?;
                t2.set("note_count", x.note_count)?;
                t2.set("steps", x.steps)?;
                t2.set("dist_note_count", x.dist_note_count)?;
                t2.set("dist_notes", x.dist_notes)?;
                t2.set("dist_note_length", x.dist_note_length)?;
                t2.set("euclid_steps", x.euclid_steps)?;
                t2.set("fills", x.fills)?;
                t2.set("rotate", x.rotate)?;
                t2.set("division", x.division)?;
                t2.set("keyboard", x.keyboard)?;
                mlua::Value::Table(t2)
            }
        },
    )?;

    t.raw_set("volume", v.master_volume)?;
    t.raw_set("volume_db", v.master_db)?;
    t.raw_set("master_meter", lua.create_sequence_from([db(v.master_meter.0), db(v.master_meter.1)])?)?;
    t.raw_set("cpu", v.cpu_load)?;
    t.raw_set("cue_meter", lua.create_sequence_from([db(v.cue_meter.0), db(v.cue_meter.1)])?)?;
    t.raw_set("cue_level", v.cue_level)?;
    let inputs = lua.create_table()?;
    for m in v.input_meters {
        inputs.push(lua.create_sequence_from([db(m.0), db(m.1)])?)?;
    }
    t.raw_set("input_meters", inputs)?;
    t.raw_set("input_levels", lua.create_sequence_from(v.input_levels)?)?;
    t.raw_set("playing", v.playing)?;
    // The desktop library panel is open: the strip is hidden, so a script declines an
    // ENCODER press there rather than setting an edit nobody can see.
    t.raw_set("browser_open", v.browser_open)?;
    // The controller's page, which a page change closes a static OSO with.
    t.raw_set("surface_page", v.page.as_str())?;
    t.raw_set("recording", v.recording)?;
    t.raw_set("looping", v.looping)?;
    t.raw_set("metronome", v.metronome)?;
    t.raw_set("auto_write", v.auto_write)?;
    t.raw_set("strip_position", v.strip_position)?;
    t.raw_set("touch_auto_write", v.touch_auto_write)?;
    t.raw_set("keep_focus", v.keep_focus)?;
    t.raw_set("focus_pinned", v.focus_pinned)?;
    t.raw_set("relative_strips", v.relative_strips)?;
    t.raw_set("fixed_velocity", v.fixed_velocity)?;
    t.raw_set("velocity", v.velocity)?;
    let scale = lua.create_table()?;
    scale.set("bank", v.scale_bank + 1)?;
    scale.set("kind", v.scale_kind + 1)?;
    scale.set("root", v.scale_root)?;
    scale.set("fold", v.scale_fold)?;
    t.raw_set("scale", scale)?;
    t.raw_set("follow", v.follow)?;
    let grid = lua.create_table()?;
    grid.set("perform", v.grid.perform)?;
    grid.set("arrange", v.grid.arrange)?;
    grid.set("arrange_snap", v.grid.arrange_snap)?;
    grid.set("quick", v.grid.quick)?;
    grid.set("step", v.grid.step)?;
    grid.set("step_snap", v.grid.step_snap)?;
    grid.set("step_ticks", v.grid.step_ticks)?;
    grid.set("nudge", v.grid.nudge)?;
    t.raw_set("grid", grid)?;
    t.raw_set("position", v.position)?;
    t.raw_set("progress", v.progress)?;
    t.raw_set("numerator", v.numerator)?;
    t.raw_set("denominator", v.denominator)?;
    t.raw_set("group", v.group + 1)?;
    t.raw_set("sound", v.sound + 1)?;
    Ok(())
}

/// `deckard.state()`'s part `part` (one of [`STATE_PARTS`]).
fn state_part(lua: &Lua, v: &Rc<View>, part: &str) -> mlua::Result<Value> {
    let rgb = |c: [u8; 3]| lua.create_sequence_from(c);
    let t = match part {
        "ni" => {
            let n = lua.create_table()?;
            n.set("available", v.ni.available)?;
            n.set("busy", v.ni.busy)?;
            n.set("restart", v.ni.restart)?;
            n.set("status", v.ni.status.as_str())?;
            n.set("account", v.ni.account.as_str())?;
            n.set("code", v.ni.code.as_str())?;
            n.set("address", v.ni.address.as_str())?;
            n.set("qr", lua.create_sequence_from(v.ni.qr.iter().map(String::as_str))?)?;
            let products = lua.create_table()?;
            for p in &v.ni.products {
                let t = lua.create_table()?;
                t.set("title", p.title.as_str())?;
                t.set("tag", p.tag.as_str())?;
                products.push(t)?;
            }
            n.set("products", products)?;
            n
        }
        "jam_share" => {
            let j = lua.create_table()?;
            j.set("on", v.jam_share.on)?;
            j.set("address", v.jam_share.address.as_str())?;
            j.set("code", v.jam_share.code.as_str())?;
            j.set("connected", v.jam_share.connected)?;
            j.set("note", v.jam_share.note.as_str())?;
            j.set("qr", lua.create_sequence_from(v.jam_share.qr.iter().map(String::as_str))?)?;
            j
        }
        "scenes" => {
            let scenes = lua.create_table()?;
            for (i, sc) in v.scenes.iter().enumerate() {
                let st = lua.create_table()?;
                st.set("name", sc.name.as_str())?;
                st.set("palette", sc.color)?;
                st.set("color", rgb(sc.rgb)?)?;
                st.set("default_color", sc.default_color)?;
                // (By group: the pattern, or `false`.)
                let patterns = lua.create_table()?;
                for (g, p) in sc.patterns.iter().enumerate() {
                    patterns.set(g + 1, p.map_or(Value::Boolean(false), |p| Value::Integer(p as i64 + 1)))?;
                }
                st.set("patterns", patterns)?;
                scenes.set(i + 1, st)?;
            }
            scenes
        }
        "lfos" => {
            let lfos = lua.create_table()?;
            for (i, l) in v.lfos.iter().enumerate() {
                let lt = lua.create_table()?;
                lt.set("pad", l.pad)?;
                lt.set("shape", l.shape.as_str())?;
                lt.set("sync", l.sync)?;
                lt.set("rate", l.rate.as_str())?;
                lt.set("phase", l.phase)?;
                lt.set("level", l.level)?;
                lt.set("quantize", l.quantize)?;
                lt.set("trigger", l.trigger.as_str())?;
                lt.set("fade", l.fade)?;
                lt.set("muted", l.muted)?;
                lt.set("env", l.env)?;
                lt.set("attack", l.attack.as_str())?;
                lt.set("decay", l.decay.as_str())?;
                lt.set("release", l.release.as_str())?;
                lt.set("sustain", l.sustain)?;
                lt.set("retrigger", l.retrigger)?;
                lt.set("name", l.name.as_str())?;
                lt.set("points", lua.create_sequence_from(l.points.iter().copied())?)?;
                lt.set("lo", lua.create_sequence_from(l.lo.iter().copied())?)?;
                lt.set("hi", lua.create_sequence_from(l.hi.iter().copied())?)?;
                lt.set("blur", l.blur)?;
                lt.set("marks", lua.create_sequence_from(l.marks.iter().copied())?)?;
                lt.set("note_off", l.note_off)?;
                lfos.set(i + 1, lt)?;
            }
            lfos
        }
        "mod_slots" => {
            let slots = lua.create_table()?;
            for (i, m) in v.mod_slots.iter().enumerate() {
                let rows = lua.create_sequence_from(m.rows.iter().map(String::as_str))?;
                rows.set("midi", m.midi)?;
                rows.set("cv", m.cv)?;
                slots.set(i + 1, rows)?;
            }
            slots
        }
        "sections" => {
            let sections = lua.create_table()?;
            for (i, sec) in v.sections.iter().enumerate() {
                let st = lua.create_table()?;
                st.set("scene", sec.scene.map(|s| s + 1))?;
                st.set("start", sec.start)?;
                st.set("length", sec.length)?;
                st.set("auto", sec.auto)?;
                sections.set(i + 1, st)?;
            }
            sections
        }
        "notes" => {
            let notes = lua.create_table()?;
            let span = v.pattern_start..v.pattern_start + v.pattern_length;
            for (i, n) in v.notes.iter().enumerate() {
                let nt = lua.create_table()?;
                nt.set("sound", n.sound + 1)?;
                nt.set("position", n.position)?;
                nt.set("length", n.length)?;
                nt.set("pitch", n.pitch)?;
                nt.set("velocity", n.velocity)?;
                nt.set("probability", n.probability)?;
                nt.set("ratchet", n.ratchet.repeats)?;
                nt.set("ratchet_shape", deckard_model::ratchet::Shape::ALL.iter().position(|&x| x == n.ratchet.shape).unwrap_or(0))?;
                nt.set("ratchet_floor", n.ratchet.floor)?;
                nt.set("ratchet_ceiling", n.ratchet.ceiling)?;
                nt.set("selected", n.selected)?;
                let tail = n.ratchet.loop_tail(n.position, n.length, span.clone());
                if tail > 0 {
                    nt.set("loop_tail", tail)?;
                }
                notes.set(i + 1, nt)?;
            }
            notes
        }
        "browser" => browser(lua, &v.browser, None)?,
        "browser_window" => browser(lua, &v.browser, Some(7))?,
        "recent" => lua.create_sequence_from(v.recent.iter().map(String::as_str))?,
        "settings" => {
            let settings = lua.create_table()?;
            settings.set("values", lua.create_table_from(v.settings.values.iter().map(|(k, v)| (k.as_str(), v.as_str())))?)?;
            for (key, ports) in [("midi_inputs", &v.settings.midi_inputs), ("midi_outputs", &v.settings.midi_outputs)] {
                let list = lua.create_table()?;
                for (name, on) in ports {
                    let p = lua.create_table()?;
                    p.set("name", name.as_str())?;
                    p.set("on", *on)?;
                    list.push(p)?;
                }
                settings.set(key, list)?;
            }
            settings.set("audio_status", lua.create_sequence_from(v.settings.audio_status.iter().map(String::as_str))?)?;
            let devices = lua.create_table()?;
            for d in &v.settings.audio_devices {
                let t = lua.create_table()?;
                t.set("name", d.name.as_str())?;
                t.set("ins", d.ins)?;
                t.set("outs", d.outs)?;
                devices.push(t)?;
            }
            settings.set("audio_devices", devices)?;
            settings.set("link", v.settings.link)?;
            settings.set("link_peers", v.settings.link_peers)?;
            settings
        }
        "lock" => {
            let lock = lua.create_table()?;
            lock.set("active", v.lock.active)?;
            // (Slots and the bank from 1, as the pages count.)
            lock.set("slots", lua.create_table_from(v.lock.slots.iter().map(|s| (s + 1, true)))?)?;
            lock.set("focus", v.lock.focus.map(|f| f + 1))?;
            lock.set("bank", v.lock.bank + 1)?;
            lock.set("banks", v.lock.banks)?;
            lock.set("morph", v.lock.morph)?;
            lock.set("mode", v.lock.mode)?;
            lock.set("time", v.lock.time)?;
            lock.set("grid", v.lock.grid)?;
            lock
        }
        "sampling" => sampling(lua, &v.sampling)?,
        "note_repeat" => {
            let nr = lua.create_table()?;
            let settings = lua.create_table()?;
            for k in &v.note_repeat.settings {
                let st = lua.create_table()?;
                st.set("name", k.name.as_str())?;
                st.set("text", k.text.as_str())?;
                st.set("value", k.value)?;
                st.set("min", k.min)?;
                st.set("max", k.max)?;
                st.set("step", k.step)?;
                st.set("turn", k.turn)?;
                settings.set(k.key.as_str(), st)?;
            }
            nr.set("settings", settings)?;
            nr.set("presets", lua.create_sequence_from(v.note_repeat.presets.iter().map(String::as_str))?)?;
            // (The preset from 1, as the display buttons count.)
            nr.set("preset", v.note_repeat.preset + 1)?;
            nr.set("hold", v.note_repeat.hold)?;
            nr.set("locked", v.note_repeat.locked)?;
            nr.set("active", v.note_repeat.active)?;
            nr
        }
        "groups" => {
            let groups = lua.create_table()?;
            for i in 0..v.groups.len() {
                groups.set(i + 1, group(lua, v, i)?)?;
            }
            groups
        }
        "control" => control(lua, &v.control)?,
        _ => return Ok(Value::Nil),
    };
    Ok(Value::Table(t))
}

/// Group `i`'s table: its values now, its patterns and sounds ([`GROUP_PARTS`]) when
/// first read.
fn group(lua: &Lua, v: &Rc<View>, i: usize) -> mlua::Result<Table> {
    let g = &v.groups[i];
    let gt = lua.create_table()?;
    gt.set("name", g.name.as_str())?;
    gt.set("color", lua.create_sequence_from(g.rgb)?)?;
    gt.set("palette", g.color)?;
    gt.set("muted", g.muted)?;
    gt.set("default_color", g.default_color)?;
    gt.set("playing", g.playing)?;
    if let Some((touched, pos)) = g.perform {
        let pt = lua.create_table()?;
        pt.set("touched", touched)?;
        pt.set("pos", pos)?;
        if let Some((mode, name)) = &g.perform_mode {
            pt.set("mode", mode + 1)?;
            pt.set("name", name.as_str())?;
        }
        gt.set("perform", pt)?;
    }
    mix(lua, &gt, &g.mix)?;
    gt.set("scene_pattern", g.scene_pattern.map(|i| i + 1))?;
    gt.set("progress", g.progress)?;
    gt.set("playing_progress", g.playing_progress)?;
    attach_lazy(lua, &gt, v.clone(), Some(i), "deckard.group_mt")?;
    Ok(gt)
}

/// Group `g`'s part `part` (one of [`GROUP_PARTS`]).
fn group_part(lua: &Lua, g: &crate::GroupView, part: &str) -> mlua::Result<Value> {
    let rgb = |c: [u8; 3]| lua.create_sequence_from(c);
    let t = match part {
        "patterns" => {
            let patterns = lua.create_table()?;
            for (i, pt) in g.patterns.iter().enumerate() {
                let t = lua.create_table()?;
                t.set("name", pt.name.as_str())?;
                t.set("palette", pt.color)?;
                t.set("color", rgb(pt.rgb)?)?;
                t.set("default_color", pt.default_color)?;
                t.set("bars", pt.bars)?;
                t.set("slot", pt.slot + 1)?;
                patterns.set(i + 1, t)?;
            }
            patterns
        }
        "sounds" => {
            let sounds = lua.create_table()?;
            for (j, s) in g.sounds.iter().enumerate() {
                let st = lua.create_table()?;
                st.set("name", s.name.as_str())?;
                st.set("color", rgb(s.rgb)?)?;
                st.set("palette", s.color)?;
                st.set("muted", s.muted)?;
                st.set("used", s.used)?;
                st.set("playing", s.playing)?;
                st.set("hits", lua.create_sequence_from(s.hits.iter().copied())?)?;
                st.set("held", lua.create_sequence_from(s.held.iter().copied())?)?;
                st.set("hit_vels", lua.create_sequence_from(s.hit_vels.iter().copied().map(|v| v as i64))?)?;
                st.set("held_notes", lua.create_sequence_from(s.held_notes.iter().copied())?)?;
                st.set("choke_group", s.choke_group)?;
                st.set("choke_mode", s.choke_mode)?;
                st.set("link_group", s.link_group)?;
                st.set("link_mode", s.link_mode)?;
                st.set("base_key", s.base_key)?;
                st.set("default_color", s.default_color)?;
                st.set("prob_locked", s.prob_locked)?;
                st.set("selected", s.selected)?;
                st.set("loop_mode", s.loop_mode)?;
                st.set("loop_playing", s.loop_playing)?;
                if let Some(a) = &s.audio {
                    let at = lua.create_table()?;
                    // (Flat: min, max, min, max, …; a column a pixel or two.)
                    at.set("peaks", lua.create_sequence_from(a.peaks.iter().flat_map(|&(lo, hi)| [lo, hi]))?)?;
                    at.set("ticks", a.ticks)?;
                    at.set("offset", a.offset)?;
                    at.set("on", a.on)?;
                    at.set("gate", a.gate)?;
                    st.set("audio", at)?;
                }
                let touch = lua.create_table()?;
                touch.set("mode", s.touch_mode)?;
                touch.set("cc", s.touch_cc)?;
                touch.set("curve", s.touch_curve)?;
                touch.set("min", s.touch_min)?;
                touch.set("max", s.touch_max)?;
                st.set("touch", touch)?;
                mix(lua, &st, &s.mix)?;
                sounds.set(j + 1, st)?;
            }
            sounds
        }
        _ => return Ok(Value::Nil),
    };
    Ok(Value::Table(t))
}

/// `deckard.state().control`.
fn control(lua: &Lua, c: &crate::ControlView) -> mlua::Result<Table> {
    let ct = lua.create_table()?;
    ct.set("level", c.level + 1)?;
    ct.set("plugins", c.modules_visible)?;
    ct.set("quick_browse", c.quick_browse)?;
    ct.set("page_group", c.page_group + 1)?;
    ct.set("page_groups", c.page_groups)?;
    ct.set("slot", c.slot.as_deref())?;
    ct.set("slots", c.slot_count)?;
    ct.set("slot_index", c.slot_index.map(|i| i + 1))?;
    let chain = lua.create_table()?;
    for (i, slot) in c.chain.iter().enumerate() {
        let st = lua.create_table()?;
        st.set("name", slot.name.as_str())?;
        st.set("instrument", slot.instrument)?;
        st.set("active", slot.active)?;
        st.set("plugin", slot.plugin)?;
        st.set("picture", slot.picture.as_deref())?;
        chain.set(i + 1, st)?;
    }
    ct.set("chain", chain)?;
    ct.set("pages", lua.create_sequence_from(c.pages.iter().map(String::as_str))?)?;
    ct.set("page", c.page + 1)?;
    // The built-in EQ's or Filter's curve, for the right screen. The same on both pages.
    for (name, curve) in [("eq", &c.eq), ("filter", &c.filter), ("picture", &c.picture)] {
        let Some(curve) = curve else { continue };
        let t = lua.create_table()?;
        t.set("points", lua.create_sequence_from(curve.points.iter().copied())?)?;
        for (key, points) in ["spectrum_in", "spectrum_out"].into_iter().zip(&curve.spectrum) {
            if !points.is_empty() {
                t.set(key, lua.create_sequence_from(points.iter().copied())?)?;
            }
        }
        let bands = lua.create_table()?;
        for (i, (x, y)) in curve.bands.iter().enumerate() {
            let b = lua.create_table()?;
            b.set("x", *x)?;
            b.set("y", *y)?;
            bands.set(i + 1, b)?;
        }
        t.set("bands", bands)?;
        if !curve.extent.is_empty() {
            t.set("extent", lua.create_sequence_from(curve.extent.iter().copied())?)?;
        }
        if !curve.lfo.is_empty() {
            t.set("lfo", lua.create_sequence_from(curve.lfo.iter().copied())?)?;
        }
        if !curve.side.is_empty() {
            t.set("side", lua.create_sequence_from(curve.side.iter().copied())?)?;
            t.set("side_live", curve.side_live)?;
        }
        if !curve.kind.is_empty() {
            t.set("kind", curve.kind.as_str())?;
        }
        if curve.dim {
            t.set("dim", true)?;
        }
        if curve.preview {
            t.set("preview", true)?;
        }
        ct.set(name, t)?;
    }
    // The focused Zhora's tuner, buttons and bar.
    if let Some(z) = &c.zhora {
        let t = lua.create_table()?;
        t.set("note", z.note.as_deref())?;
        t.set("cents", z.cents)?;
        t.set("in_tune", z.in_tune)?;
        t.set("status", z.status.as_str())?;
        t.set("right", z.right.as_str())?;
        t.set("tune", z.tune)?;
        t.set("check", z.check)?;
        t.set("live", z.live)?;
        t.set("hold", z.hold)?;
        t.set("message", z.message.as_deref())?;
        t.set("input", z.input.as_str())?;
        if !z.env.is_empty() {
            t.set("env", lua.create_sequence_from(z.env.iter().copied())?)?;
            t.set("env_note_off", z.env_note_off)?;
        }
        ct.set("zhora", t)?;
    }
    // The focused Tuner effect's dial.
    if let Some(tv) = &c.tuner {
        let t = lua.create_table()?;
        t.set("note", tv.note.as_deref())?;
        t.set("cents", tv.cents)?;
        t.set("in_tune", tv.in_tune)?;
        t.set("reference", format!("A4 = {}", tv.reference))?;
        t.set("muted", tv.muted)?;
        ct.set("tuner", t)?;
    }
    // The focused synth's preview: the wave's low/high columns and the note's envelope.
    if let Some(s) = &c.scope {
        let t = lua.create_table()?;
        t.set("wave", lua.create_sequence_from(s.wave.iter().flat_map(|(lo, hi)| [*lo, *hi]))?)?;
        t.set("env", lua.create_sequence_from(s.envelope.iter().copied())?)?;
        ct.set("scope", t)?;
    }
    // The Generate page's Euclidean circle.
    if let Some(e) = &c.euclid {
        let t = lua.create_table()?;
        t.set("hits", lua.create_sequence_from(e.hits.iter().copied())?)?;
        t.set("fills", e.fills)?;
        t.set("rotate", e.rotate)?;
        t.set("position", e.position)?;
        ct.set("euclid", t)?;
    }
    // The Generate page's Random notes.
    if let Some(r) = &c.random {
        let t = lua.create_table()?;
        t.set("steps", r.steps)?;
        t.set("beat", r.beat)?;
        let notes = lua.create_table()?;
        for (i, &(step, pitch, velocity)) in r.notes.iter().enumerate() {
            let nt = lua.create_table()?;
            nt.set("step", step)?;
            nt.set("pitch", pitch)?;
            nt.set("velocity", velocity)?;
            notes.set(i + 1, nt)?;
        }
        t.set("notes", notes)?;
        t.set("position", r.position)?;
        t.set("probability", r.probability)?;
        t.set("velocity_amount", r.velocity_amount)?;
        t.set("distribution", r.distribution)?;
        t.set("low", r.range.0)?;
        t.set("high", r.range.1)?;
        ct.set("random", t)?;
    }
    let knobs = lua.create_table()?;
    for k in 0..8 {
        let kt = match c.knobs.get(k) {
            Some(Some(knob)) => {
                let kt = lua.create_table()?;
                kt.set("name", knob.name.as_str())?;
                kt.set("section", knob.section.as_str())?;
                kt.set("text", knob.text.as_str())?;
                kt.set("value", knob.value)?;
                kt.set("modulatable", knob.modulatable)?;
                kt.set("mod_position", knob.mod_position)?;
                kt.set("id", knob.param_id)?;
                if !knob.choices.is_empty() {
                    kt.set("choices", lua.create_sequence_from(knob.choices.iter().map(String::as_str))?)?;
                }
                kt.set("mod_text", knob.mod_text.as_deref())?;
                kt.set("step_mod", knob.step_mod.as_deref())?;
                kt.set("auto_mod", knob.auto_mod.as_deref())?;
                kt.set("macro", knob.in_macro)?;
                kt.set("modulated", knob.modulated)?;
                Value::Table(kt)
            }
            _ => Value::Boolean(false),
        };
        knobs.set(k + 1, kt)?;
    }
    ct.set("knobs", knobs)?;
    let modules = lua.create_table()?;
    for (i, m) in c.modules.iter().enumerate() {
        let mt = lua.create_table()?;
        mt.set("name", m.name.as_str())?;
        mt.set("instrument", m.instrument)?;
        mt.set("format", m.format.as_str())?;
        mt.set("vendor", m.vendor.as_str())?;
        modules.set(i + 1, mt)?;
    }
    ct.set("modules", modules)?;
    Ok(ct)
}

struct StatePrev(Rc<View>);

struct LazyEntry {
    view: Rc<View>,
    group: Option<usize>,
    made: std::cell::Cell<u32>,
}

impl mlua::UserData for LazyEntry {}

fn mix_static_eq(old: &crate::MixView, new: &crate::MixView) -> bool {
    // Every field is named, with no `..`: a field added to the struct doesn't build until it's
    // put with the compared ones (a change rebuilds the table) or the patched ones (`_`, which
    // patch_state_in_place updates), so the cached table can't silently keep a stale value.
    let crate::MixView { level, pan, plugins, aux, swing, tune, meter: _, headroom: _ } = old;
    *level == new.level && *pan == new.pan && *plugins == new.plugins && *aux == new.aux && *swing == new.swing && *tune == new.tune
}

fn sound_static_eq(old: &crate::SoundView, new: &crate::SoundView) -> bool {
    // Every field is named, with no `..`: a field added to the struct doesn't build until it's
    // put with the compared ones (a change rebuilds the table) or the patched ones (`_`, which
    // patch_state_in_place updates), so the cached table can't silently keep a stale value.
    let crate::SoundView {
        name,
        rgb,
        color,
        muted,
        used,
        choke_group,
        choke_mode,
        link_group,
        link_mode,
        base_key,
        default_color,
        touch_mode,
        touch_cc,
        touch_curve,
        touch_min,
        touch_max,
        prob_locked,
        selected,
        audio,
        loop_mode,
        loop_playing,
        mix,
        playing: _,
        hits: _,
        held: _,
        hit_vels: _,
        held_notes: _,
    } = old;
    *name == new.name
        && *rgb == new.rgb
        && *color == new.color
        && *muted == new.muted
        && *used == new.used
        && *choke_group == new.choke_group
        && *choke_mode == new.choke_mode
        && *link_group == new.link_group
        && *link_mode == new.link_mode
        && *base_key == new.base_key
        && *default_color == new.default_color
        && *touch_mode == new.touch_mode
        && *touch_cc == new.touch_cc
        && *touch_curve == new.touch_curve
        && *touch_min == new.touch_min
        && *touch_max == new.touch_max
        && *prob_locked == new.prob_locked
        && *selected == new.selected
        && *audio == new.audio
        && *loop_mode == new.loop_mode
        && *loop_playing == new.loop_playing
        && mix_static_eq(mix, &new.mix)
}

fn group_static_eq(old: &crate::GroupView, new: &crate::GroupView) -> bool {
    // Every field is named, with no `..`: a field added to the struct doesn't build until it's
    // put with the compared ones (a change rebuilds the table) or the patched ones (`_`, which
    // patch_state_in_place updates), so the cached table can't silently keep a stale value.
    let crate::GroupView {
        name,
        rgb,
        color,
        muted,
        default_color,
        perform,
        perform_mode,
        scene_pattern,
        patterns,
        mix,
        sounds,
        playing: _,
        progress: _,
        playing_progress: _,
    } = old;
    *name == new.name
        && *rgb == new.rgb
        && *color == new.color
        && *muted == new.muted
        && *default_color == new.default_color
        && *perform == new.perform
        && *perform_mode == new.perform_mode
        && *scene_pattern == new.scene_pattern
        && *patterns == new.patterns
        && mix_static_eq(mix, &new.mix)
        && sounds.len() == new.sounds.len()
        && sounds.iter().zip(&new.sounds).all(|(x, y)| sound_static_eq(x, y))
}

/// What of `deckard.state()`'s table `new` makes stale, `old` having made it: its values
/// (`top`), parts by bit ([`STATE_PARTS`]; `groups` is never set here: a group is made again
/// on its own, see `patch_state_in_place`), or the whole table (`None`: the groups were
/// added or removed).
///
/// The invariant: a `View` field either marks what it's shown in here (so a change to it
/// remakes that) or is written by `patch_state_in_place` below. A field in neither is a
/// value the scripts keep reading at its old setting — the Variation page's mode was one,
/// and its page never left Humanize. **A new `View` field goes here** unless it is patched.
fn stale_state(old: &View, new: &View) -> Option<Stale> {
    const fn bit(part: &str) -> u32 {
        part_bit(STATE_PARTS, part)
    }
    // Every field is named, with no `..`: a field added to the struct doesn't build until it's
    // put with the compared ones (a change remakes what shows it) or the patched ones (`_`,
    // which patch_state_in_place updates), so the cached table can't silently keep a stale
    // value.
    let View {
        project,
        tempo,
        swing,
        variation,
        master_volume,
        master_db,
        playing,
        recording,
        looping,
        metronome,
        auto_write,
        strip_position,
        touch_auto_write,
        keep_focus,
        focus_pinned,
        relative_strips,
        fixed_velocity,
        velocity,
        cue_level,
        input_levels,
        scale_root,
        scale_bank,
        scale_kind,
        scale_fold,
        user_chords,
        follow,
        grid,
        recent,
        ask,
        bounce,
        project_file,
        naming,
        folders,
        notice,
        wifi,
        jam_share,
        ni,
        settings,
        lock,
        lfos,
        lfo_focus,
        mod_slots,
        note_repeat,
        numerator,
        denominator,
        scene_name,
        scene_color,
        scenes,
        scene,
        playing_scene,
        queued_scene,
        song_view,
        sections,
        section,
        pattern,
        pattern_start,
        pattern_length,
        pattern_auto,
        notes,
        group,
        sound,
        control,
        browser,
        browser_open,
        page,
        sampling,
        loading,
        groups,
        pad_pictures: _,
        master_meter: _,
        cpu_load: _,
        cue_meter: _,
        input_meters: _,
        position: _,
        progress: _,
        pattern_position: _,
    } = old;
    if groups.len() != new.groups.len() {
        return None;
    }
    // (`user_chords` and `loading` aren't in the table; a change to them costs no more
    // than its values written again.)
    let top = *project != new.project
        || *tempo != new.tempo
        || *swing != new.swing
        || *variation != new.variation
        || *master_volume != new.master_volume
        || *master_db != new.master_db
        || *playing != new.playing
        || *recording != new.recording
        || *looping != new.looping
        || *metronome != new.metronome
        || *auto_write != new.auto_write
        || *strip_position != new.strip_position
        || *touch_auto_write != new.touch_auto_write
        || *keep_focus != new.keep_focus
        || *focus_pinned != new.focus_pinned
        || *relative_strips != new.relative_strips
        || *fixed_velocity != new.fixed_velocity
        || *velocity != new.velocity
        || *cue_level != new.cue_level
        || *input_levels != new.input_levels
        || *scale_root != new.scale_root
        || *scale_bank != new.scale_bank
        || *scale_kind != new.scale_kind
        || *scale_fold != new.scale_fold
        || *user_chords != new.user_chords
        || *follow != new.follow
        || *grid != new.grid
        || *ask != new.ask
        || *bounce != new.bounce
        || *project_file != new.project_file
        || *naming != new.naming
        || *folders != new.folders
        || *notice != new.notice
        || *wifi != new.wifi
        || *lfo_focus != new.lfo_focus
        || *numerator != new.numerator
        || *denominator != new.denominator
        || *scene_name != new.scene_name
        || *scene_color != new.scene_color
        || *scene != new.scene
        || *playing_scene != new.playing_scene
        || *queued_scene != new.queued_scene
        || *song_view != new.song_view
        || *section != new.section
        || *pattern != new.pattern
        || *pattern_start != new.pattern_start
        || *pattern_length != new.pattern_length
        || *pattern_auto != new.pattern_auto
        || *group != new.group
        || *sound != new.sound
        || *browser_open != new.browser_open
        || *page != new.page
        || *loading != new.loading;
    let mut parts = 0;
    for (changed, part) in [
        (*scenes != new.scenes, bit("scenes")),
        (*lfos != new.lfos, bit("lfos")),
        (*mod_slots != new.mod_slots, bit("mod_slots")),
        (*sections != new.sections, bit("sections")),
        // (A note's loop tail is cut at the pattern's end.)
        (*notes != new.notes || *pattern_start != new.pattern_start || *pattern_length != new.pattern_length, bit("notes")),
        (*browser != new.browser, bit("browser") | bit("browser_window")),
        (*recent != new.recent, bit("recent")),
        (*jam_share != new.jam_share, bit("jam_share")),
        (*ni != new.ni, bit("ni")),
        (*settings != new.settings, bit("settings")),
        (*lock != new.lock, bit("lock")),
        (*sampling != new.sampling, bit("sampling")),
        (*note_repeat != new.note_repeat, bit("note_repeat")),
        (*control != new.control, bit("control")),
    ] {
        if changed {
            parts |= part;
        }
    }
    Some(Stale { top, parts })
}

/// What [`stale_state`] found.
struct Stale {
    top: bool,
    parts: u32,
}

fn patch_meter_pair(t: &Table, key: &str, m: (f32, f32)) -> mlua::Result<()> {
    let pair: Table = t.raw_get(key)?;
    pair.raw_set(1, db(m.0))?;
    pair.raw_set(2, db(m.1))
}

fn patch_mix_telemetry(t: &Table, old: &crate::MixView, new: &crate::MixView) -> mlua::Result<()> {
    if old.meter != new.meter {
        patch_meter_pair(t, "meter", new.meter)?;
    }
    if old.headroom != new.headroom {
        t.raw_set("headroom", db(new.headroom))?;
    }
    Ok(())
}

const fn part_bit(parts: &[&str], target: &str) -> u32 {
    let tb = target.as_bytes();
    let mut i = 0;
    while i < parts.len() {
        let pb = parts[i].as_bytes();
        if pb.len() == tb.len() {
            let mut j = 0;
            let mut eq = true;
            while j < pb.len() {
                if pb[j] != tb[j] {
                    eq = false;
                    break;
                }
                j += 1;
            }
            if eq {
                return 1 << i;
            }
        }
        i += 1;
    }
    panic!("missing part name")
}

/// `deckard.state()`'s table for `new`, from `t` made for `old`. With only moving values
/// changed (play position, meters, notes just started), `t` itself with them written in.
/// Otherwise a new table (one kept from before still reads the view it was made for)
/// that takes over every part already made whose values `stale` doesn't name, and every
/// group whose own values are the same: a change makes again only what shows it, not the
/// whole table (trace 2026-12-08: remade every frame for each controller, ~36 ms/s).
fn patch_state_in_place(lua: &Lua, t: &Table, old: &Rc<View>, new: &Rc<View>, stale: &Stale) -> mlua::Result<Table> {
    const GROUPS_BIT: u32 = part_bit(STATE_PARTS, "groups");
    const SOUNDS_BIT: u32 = part_bit(GROUP_PARTS, "sounds");

    let lazy_map: Table = lua.named_registry_value("deckard.lazy")?;
    let entry = |t: &Table| match lazy_map.raw_get::<Option<mlua::AnyUserData>>(t.clone())? {
        Some(ud) => Ok(ud),
        None => Err(mlua::Error::runtime("missing lazy entry")),
    };
    let remade: Vec<bool> = old.groups.iter().zip(&new.groups).map(|(o, n)| !group_static_eq(o, n)).collect();
    let was_made = entry(t)?.borrow::<LazyEntry>()?.made.get();
    let t = if stale.top || stale.parts & was_made != 0 || (was_made & GROUPS_BIT != 0 && remade.contains(&true)) {
        let fresh = lua.create_table()?;
        state_top(lua, &fresh, new)?;
        attach_lazy(lua, &fresh, new.clone(), None, "deckard.state_mt")?;
        let mut kept = 0;
        for (i, part) in STATE_PARTS.iter().enumerate() {
            let bit = 1 << i;
            if was_made & bit == 0 || stale.parts & bit != 0 {
                continue;
            }
            // (Only a part as made: one a script set or cleared is made again.)
            let Value::Table(value) = t.raw_get::<Value>(*part)? else { continue };
            if bit == GROUPS_BIT && remade.contains(&true) {
                let groups = lua.create_table()?;
                for (g, again) in remade.iter().enumerate() {
                    if *again {
                        groups.raw_set(g + 1, group(lua, new, g)?)?;
                    } else {
                        groups.raw_set(g + 1, value.raw_get::<Value>(g + 1)?)?;
                    }
                }
                fresh.raw_set(*part, groups)?;
            } else {
                fresh.raw_set(*part, value)?;
            }
            kept |= bit;
        }
        entry(&fresh)?.borrow::<LazyEntry>()?.made.set(kept);
        fresh
    } else {
        entry(t)?.borrow_mut::<LazyEntry>()?.view = new.clone();
        t.clone()
    };
    let t = &t;
    let made = entry(t)?.borrow::<LazyEntry>()?.made.get();
    if old.position != new.position {
        t.raw_set("position", new.position)?;
    }
    if old.progress != new.progress {
        t.raw_set("progress", new.progress)?;
    }
    if old.pattern_position != new.pattern_position {
        t.raw_set("pattern_position", new.pattern_position)?;
    }
    if old.master_meter != new.master_meter {
        patch_meter_pair(t, "master_meter", new.master_meter)?;
    }
    if old.cpu_load != new.cpu_load {
        t.raw_set("cpu", new.cpu_load)?;
    }
    if old.cue_meter != new.cue_meter {
        patch_meter_pair(t, "cue_meter", new.cue_meter)?;
    }
    if old.input_meters != new.input_meters {
        let inputs: Table = t.raw_get("input_meters")?;
        for k in 0..2 {
            if old.input_meters[k] != new.input_meters[k] {
                let pair: Table = inputs.raw_get(k + 1)?;
                pair.raw_set(1, db(new.input_meters[k].0))?;
                pair.raw_set(2, db(new.input_meters[k].1))?;
            }
        }
    }

    if (made & GROUPS_BIT) != 0 {
        let groups: Table = t.raw_get("groups")?;
        for (i, (og, ng)) in old.groups.iter().zip(&new.groups).enumerate() {
            if remade[i] {
                continue;
            }
            let Value::Table(gt) = groups.raw_get::<Value>(i + 1)? else { continue };
            let g_made = if let Some(gud) = lazy_map.raw_get::<Option<mlua::AnyUserData>>(gt.clone())? {
                let mut ge = gud.borrow_mut::<LazyEntry>()?;
                ge.view = new.clone();
                ge.made.get()
            } else {
                0
            };
            if og.playing != ng.playing {
                gt.raw_set("playing", ng.playing)?;
            }
            if og.progress != ng.progress {
                gt.raw_set("progress", ng.progress)?;
            }
            if og.playing_progress != ng.playing_progress {
                gt.raw_set("playing_progress", ng.playing_progress)?;
            }
            patch_mix_telemetry(&gt, &og.mix, &ng.mix)?;
            if (g_made & SOUNDS_BIT) != 0 {
                let mut sounds_tbl: Option<Table> = None;
                for (j, (os, ns)) in og.sounds.iter().zip(&ng.sounds).enumerate() {
                    if os.playing == ns.playing
                        && os.hits == ns.hits
                        && os.held == ns.held
                        && os.mix.meter == ns.mix.meter
                        && os.mix.headroom == ns.mix.headroom
                    {
                        continue;
                    }
                    let sounds = match &sounds_tbl {
                        Some(s) => s,
                        None => {
                            sounds_tbl = Some(gt.raw_get("sounds")?);
                            sounds_tbl.as_ref().unwrap()
                        }
                    };
                    let st: Table = sounds.raw_get(j + 1)?;
                    if os.playing != ns.playing {
                        st.raw_set("playing", ns.playing)?;
                    }
                    if os.hits != ns.hits {
                        st.raw_set("hits", lua.create_sequence_from(ns.hits.iter().copied())?)?;
                        st.raw_set("hit_vels", lua.create_sequence_from(ns.hit_vels.iter().copied().map(|v| v as i64))?)?;
                        st.raw_set("held_notes", lua.create_sequence_from(ns.held_notes.iter().copied())?)?;
                    }
                    if os.held != ns.held {
                        st.raw_set("held", lua.create_sequence_from(ns.held.iter().copied())?)?;
                    }
                    patch_mix_telemetry(&st, &os.mix, &ns.mix)?;
                }
            }
        }
    }
    Ok(t.clone())
}

fn install_lazy(lua: &Lua) -> mlua::Result<()> {
    let weak_mt = lua.create_table()?;
    weak_mt.raw_set("__mode", "k")?;
    let lazy_map = lua.create_table()?;
    lazy_map.set_metatable(Some(weak_mt))?;
    lua.set_named_registry_value("deckard.lazy", lazy_map.clone())?;
    let next: Function = lua.named_registry_value("deckard.next")?;
    lua.set_named_registry_value("deckard.state_mt", make_lazy_mt(lua, &lazy_map, &next, STATE_PARTS, false)?)?;
    lua.set_named_registry_value("deckard.group_mt", make_lazy_mt(lua, &lazy_map, &next, GROUP_PARTS, true)?)?;
    Ok(())
}

fn attach_lazy(lua: &Lua, t: &Table, view: Rc<View>, group: Option<usize>, mt_key: &str) -> mlua::Result<()> {
    let lazy_map: Table = lua.named_registry_value("deckard.lazy")?;
    let entry = lua.create_any_userdata(LazyEntry { view, group, made: std::cell::Cell::new(0) })?;
    lazy_map.raw_set(t.clone(), entry)?;
    let mt: Table = lua.named_registry_value(mt_key)?;
    t.set_metatable(Some(mt))
}

fn lazy_part_value(lua: &Lua, view: &Rc<View>, group: Option<usize>, part: &str) -> mlua::Result<Value> {
    match group {
        Some(i) => group_part(lua, &view.groups[i], part),
        None => state_part(lua, view, part),
    }
}

/// Shared metatable for `deckard.state()` (`STATE_PARTS`) and each group (`GROUP_PARTS`).
/// Parts are built on first read (or `pairs`), and the table behaves as a plain table if
/// a script sets or clears a key.
fn make_lazy_mt(lua: &Lua, lazy_map: &Table, next: &Function, parts: &'static [&'static str], _is_group: bool) -> mlua::Result<Table> {
    debug_assert!(parts.len() <= 32);
    let place = |key: &Value| match key {
        Value::String(s) => s.to_str().ok().and_then(|k| parts.iter().position(|p| k.as_bytes() == p.as_bytes())),
        _ => None,
    };
    let mt = lua.create_table()?;
    {
        let lazy_map = lazy_map.clone();
        mt.raw_set(
            "__index",
            lua.create_function(move |lua, (t, key): (Table, Value)| {
                let Some(i) = place(&key) else { return Ok(Value::Nil) };
                let Some(ud) = lazy_map.raw_get::<Option<mlua::AnyUserData>>(t.clone())? else {
                    return Ok(Value::Nil);
                };
                let (view, group) = {
                    let e = ud.borrow::<LazyEntry>()?;
                    let m = e.made.get();
                    if m & (1 << i) != 0 {
                        return Ok(Value::Nil);
                    }
                    e.made.set(m | (1 << i));
                    (e.view.clone(), e.group)
                };
                let value = lazy_part_value(lua, &view, group, parts[i])?;
                t.raw_set(key, &value)?;
                Ok(value)
            })?,
        )?;
    }
    {
        let lazy_map = lazy_map.clone();
        mt.raw_set(
            "__newindex",
            lua.create_function(move |_, (t, key, value): (Table, Value, Value)| {
                if let Some(i) = place(&key)
                    && let Some(ud) = lazy_map.raw_get::<Option<mlua::AnyUserData>>(t.clone())?
                    && let Ok(e) = ud.borrow::<LazyEntry>()
                {
                    e.made.set(e.made.get() | (1 << i));
                }
                t.raw_set(key, value)
            })?,
        )?;
    }
    {
        let lazy_map = lazy_map.clone();
        let next = next.clone();
        mt.raw_set(
            "__pairs",
            lua.create_function(move |lua, t: Table| {
                if let Some(ud) = lazy_map.raw_get::<Option<mlua::AnyUserData>>(t.clone())? {
                    let (view, group) = {
                        let e = ud.borrow::<LazyEntry>()?;
                        (e.view.clone(), e.group)
                    };
                    for (i, part) in parts.iter().enumerate() {
                        let fresh = {
                            let e = ud.borrow::<LazyEntry>()?;
                            let m = e.made.get();
                            let f = m & (1 << i) == 0;
                            if f {
                                e.made.set(m | (1 << i));
                            }
                            f
                        };
                        if fresh && t.raw_get::<Value>(*part)?.is_nil() {
                            t.raw_set(*part, lazy_part_value(lua, &view, group, part)?)?;
                        }
                    }
                }
                Ok((next.clone(), t, Value::Nil))
            })?,
        )?;
    }
    Ok(mt)
}

/// The Sampling page's view (tabs, pages, slices and zones from 1; frames from 0).
fn sampling(lua: &Lua, v: &crate::SamplingView) -> mlua::Result<Table> {
    let t = lua.create_table()?;
    t.set("tab", v.tab + 1)?;
    let knob = |k: &crate::SamplingKnob| -> mlua::Result<Table> {
        let kt = lua.create_table()?;
        kt.set("key", k.key.as_str())?;
        kt.set("name", k.name.as_str())?;
        kt.set("text", k.text.as_str())?;
        kt.set("value", k.value)?;
        kt.set("min", k.min)?;
        kt.set("max", k.max)?;
        kt.set("step", k.step)?;
        kt.set("turn", k.turn)?;
        Ok(kt)
    };
    let tabs = lua.create_table()?;
    for (i, pages) in v.pages.iter().enumerate() {
        let pt = lua.create_table()?;
        for (j, p) in pages.iter().enumerate() {
            let page = lua.create_table()?;
            page.set("name", p.name.as_str())?;
            page.set("knobs", lua.create_sequence_from(p.knobs.iter().map(knob).collect::<mlua::Result<Vec<_>>>()?)?)?;
            pt.set(j + 1, page)?;
        }
        tabs.set(i + 1, pt)?;
    }
    t.set("pages", tabs)?;
    let slice = lua.create_table()?;
    for (i, k) in v.slice.iter().enumerate() {
        let kt = knob(k)?;
        kt.set("index", i + 1)?;
        slice.set(k.key.as_str(), kt)?;
    }
    t.set("slice", slice)?;
    if let Some(s) = &v.sample {
        let st = lua.create_table()?;
        st.set("name", s.name.as_str())?;
        st.set("frames", s.frames)?;
        st.set("rate", s.rate)?;
        st.set("view", lua.create_sequence_from([s.view.0, s.view.1])?)?;
        st.set("play", lua.create_sequence_from([s.play.0, s.play.1])?)?;
        st.set("looped", s.looped.map(|(a, b)| lua.create_sequence_from([a, b])).transpose()?)?;
        st.set("selection", s.selection.map(|(a, b)| lua.create_sequence_from([a, b])).transpose()?)?;
        st.set("slices", lua.create_sequence_from(s.slices.iter().copied())?)?;
        st.set("kept", lua.create_sequence_from(s.kept.iter().map(|i| i + 1))?)?;
        st.set("focus_slice", s.focus_slice.map(|i| i + 1))?;
        st.set("playhead", s.playhead)?;
        let zones = lua.create_table()?;
        for (i, ((kl, kh), (vl, vh))) in s.zones.iter().enumerate() {
            zones.set(i + 1, lua.create_sequence_from([*kl, *kh, *vl, *vh])?)?;
        }
        st.set("zones", zones)?;
        st.set("focus_zone", s.focus_zone + 1)?;
        st.set("palette", s.color)?;
        st.set("take", s.take)?;
        let lanes = lua.create_table()?;
        for (i, l) in s.lanes.iter().enumerate() {
            let lt = lua.create_table()?;
            lt.set("lane", l.lane + 1)?;
            lt.set("name", l.name.as_str())?;
            lt.set("mute", l.mute)?;
            lt.set("solo", l.solo)?;
            lt.set("heard", l.heard)?;
            lanes.set(i + 1, lt)?;
        }
        st.set("lanes", lanes)?;
        let layers = lua.create_table()?;
        for (i, l) in s.layers.iter().enumerate() {
            let lt = lua.create_table()?;
            lt.set("name", l.name.as_str())?;
            lt.set("mute", l.mute)?;
            lt.set("solo", l.solo)?;
            lt.set("heard", l.heard)?;
            lt.set("gain", l.gain)?;
            lt.set("level", l.level.as_str())?;
            lt.set("window", lua.create_sequence_from(l.window)?)?;
            lt.set("envelope", lua.create_sequence_from(l.envelope)?)?;
            lt.set("head", l.head)?;
            if let Some((a, b)) = l.loop_points {
                lt.set("loop", lua.create_sequence_from([a, b])?)?;
            }
            layers.set(i + 1, lt)?;
        }
        st.set("layers", layers)?;
        st.set("layer", s.layer + 1)?;
        st.set("layered", s.layered)?;
        if let Some(m) = s.morph {
            let mt = lua.create_table()?;
            mt.set("on", m.on)?;
            mt.set("position", m.position)?;
            mt.set("round", m.round)?;
            mt.set("power", m.power)?;
            st.set("morph", mt)?;
        }
        t.set("sample", st)?;
    }
    let r = lua.create_table()?;
    r.set("levels", lua.create_sequence_from([v.record.levels.0, v.record.levels.1])?)?;
    r.set("mode", v.record.mode)?;
    r.set("threshold", v.record.threshold)?;
    r.set("waiting", v.record.waiting)?;
    r.set("recording", v.record.recording)?;
    t.set("record", r)?;
    t.set("takes", v.takes)?;
    let waves = lua.create_table()?;
    for (i, w) in v.take_waves.iter().enumerate() {
        waves.set(i + 1, lua.create_sequence_from(w.iter().flat_map(|&(lo, hi)| [lo, hi]))?)?;
    }
    t.set("take_waves", waves)?;
    t.set("take", v.take.map(|i| i + 1))?;
    t.set("layer_pending", v.layer_pending)?;
    let mode = |m: u8| ["original", "advanced", "layers"].get(usize::from(m)).copied();
    t.set("sampler", v.sampler.and_then(mode))?;
    t.set("sampler_ask", v.sampler_ask.and_then(mode))?;
    if let Some(s) = v.stems {
        let st = lua.create_table()?;
        st.set("focused", s.focused)?;
        st.set("progress", s.progress)?;
        t.set("stems", st)?;
    }
    if let Some(n) = &v.no_sample {
        let ns = lua.create_table()?;
        ns.set("title", n.title.as_str())?;
        ns.set("detail", n.detail.as_str())?;
        t.set("no_sample", ns)?;
    }
    Ok(t)
}
