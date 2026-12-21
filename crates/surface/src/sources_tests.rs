//! Tests for `sources`: `require("builtin.<module>")` lets user scripts wrap DECKARD's
//! shipped scripts without copying them whole.

use std::time::Instant;

use deckard_mk3::Event;
use mlua::{Lua, LuaOptions, StdLib, Table};

use crate::sources::{Sources, install_require};
use crate::tests_support::view;
use crate::{Action, Surface};

fn fresh_lua(sources: Sources) -> Lua {
    let lua = Lua::new_with(StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8, LuaOptions::default()).unwrap();
    install_require(&lua, sources).unwrap();
    lua
}

#[test]
fn user_override_wraps_builtin_page_and_inherits_rest() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    std::fs::create_dir_all(dir.join("pages")).unwrap();
    std::fs::write(
        dir.join("pages/control.lua"),
        r#"
local base = require("builtin.pages.control")
local M = setmetatable({}, { __index = base })
function M.button(name, down)
  if name == "AUTO" and down then
    deckard.set_loop(true)
    return true
  end
  if base.button then return base.button(name, down) end
end
return M
"#,
    )
    .unwrap();

    let mut s = Surface::with_user_dir(Some(dir));
    assert_eq!(s.error(), None, "wrapper script should load cleanly");
    let v = view();

    // Our wrapped handler intercepts AUTO on the control page.
    let acts = s.event(&Event::Button("BUTTON_AUTO", true), &v, Instant::now());
    assert_eq!(s.error(), None);
    assert_eq!(acts, [Action::Loop(true)], "wrapper intercepted AUTO");

    // Inherited handlers from builtin.pages.control and global.lua still run.
    let acts = s.event(&Event::Button("BUTTON_TRANSPORT_PLAY", true), &v, Instant::now());
    assert_eq!(acts, [Action::Play], "shipped behaviour preserved");
    let _leds = s.leds(&v);
    assert_eq!(s.error(), None, "inherited leds ran cleanly");
}

#[test]
fn device_override_can_require_builtin_without_recursing() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    std::fs::create_dir_all(dir.join("devices/mk3/pages")).unwrap();
    std::fs::create_dir_all(dir.join("pages")).unwrap();
    // Both a shared user override and a device-specific user override exist.
    std::fs::write(dir.join("pages/control.lua"), "return { source = 'user-shared' }").unwrap();
    std::fs::write(
        dir.join("devices/mk3/pages/control.lua"),
        r#"
local base = require("builtin.pages.control")
return setmetatable({ wrapped = true }, { __index = base })
"#,
    )
    .unwrap();

    let sources = Sources::new(Some(dir));
    let (name, text) = sources.get_shipped("pages/control.lua").expect("shipped control.lua exists");
    assert_eq!(name, "@pages/control.lua");
    assert!(!text.contains("user-shared"));

    // Verify full Lua execution through Surface so deckard globals are present.
    let s = Surface::with_user_dir(Some(tmp.path().to_path_buf()));
    assert_eq!(s.error(), None);
    let ok: bool = s.eval(r#"local b = require("builtin.pages.control"); return type(b.draw) == "function" and b.source == nil"#).unwrap();
    assert!(ok, "builtin.pages.control loaded shipped module, skipping both user paths");
}

#[test]
fn midi_device_require_builtin_respects_isolation_and_skips_user() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    std::fs::create_dir_all(dir.join("devices/launchpad_pro_mk3")).unwrap();
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(dir.join("devices/launchpad_pro_mk3/main.lua"), "return { user = true }").unwrap();
    std::fs::write(dir.join("lib/util.lua"), "return { user = true }").unwrap();

    let sources = Sources::for_device(Some(dir), "launchpad_pro_mk3");
    let (name, text) = sources.get_shipped("main.lua").expect("shipped launchpad main.lua");
    assert_eq!(name, "@devices/launchpad_pro_mk3/main.lua");
    assert!(!text.contains("user = true"));

    let (lib_name, lib_text) = sources.get_shipped("lib/util.lua").expect("shipped lib/util.lua");
    assert_eq!(lib_name, "@lib/util.lua");
    assert!(!lib_text.contains("user = true"));

    // MIDI devices still cannot see MK3 pages even via builtin.
    assert!(sources.get_shipped("pages/control.lua").is_none());

    let lua = fresh_lua(sources);
    let util: Table = lua.load(r#"return require("builtin.lib.util")"#).eval().unwrap();
    assert_eq!(util.get::<Option<bool>>("user").unwrap(), None);
    let err = lua.load(r#"return require("builtin.pages.control")"#).eval::<mlua::Value>().unwrap_err();
    assert!(err.to_string().contains("no built-in script"), "unexpected error: {err}");
}

#[test]
fn builtin_never_falls_back_to_user_only_script_and_caches() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    std::fs::create_dir_all(dir.join("lib")).unwrap();
    std::fs::write(dir.join("lib/my_helper.lua"), "return { answer = 42 }").unwrap();
    std::fs::write(dir.join("lib/util.lua"), "return { overridden = true }").unwrap();

    let sources = Sources::new(Some(dir));
    let lua = fresh_lua(sources);

    // User-only script loads via normal require, fails via builtin.
    let helper: Table = lua.load(r#"return require("lib.my_helper")"#).eval().unwrap();
    assert_eq!(helper.get::<i64>("answer").unwrap(), 42);
    let err = lua.load(r#"return require("builtin.lib.my_helper")"#).eval::<mlua::Value>().unwrap_err();
    assert!(err.to_string().contains("no built-in script"), "unexpected error: {err}");

    // Normal require("lib.util") and require("builtin.lib.util") are cached independently.
    let same_builtin: bool = lua
        .load(
            r#"
local u = require("lib.util")
local b1 = require("builtin.lib.util")
local b2 = require("builtin.lib.util")
return u.overridden == true and b1.overridden == nil and b1 == b2
"#,
        )
        .eval()
        .unwrap();
    assert!(same_builtin);
}

#[test]
fn get_shipped_returns_stock_theme_even_when_user_overrides_it() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_path_buf();
    std::fs::create_dir_all(dir.join("themes")).unwrap();
    std::fs::write(dir.join("themes/palenight.lua"), "return { custom = true }").unwrap();

    let sources = Sources::new(Some(dir));
    let (user_name, user_text) = sources.get("themes/palenight.lua").unwrap();
    assert!(user_name.contains("palenight.lua") && user_text.contains("custom = true"));

    let (shipped_name, shipped_text) = sources.get_shipped("themes/palenight.lua").unwrap();
    assert_eq!(shipped_name, "@themes/palenight.lua");
    assert!(!shipped_text.contains("custom = true"));
}
