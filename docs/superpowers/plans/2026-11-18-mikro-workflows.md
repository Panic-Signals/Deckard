# Maschine Mikro MK3 Core Workflows & Library Browse Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Implement Fixed Velocity / 16 Velocities, Library Browse (`BROWSE` + `STAR` + push encoder), Scene, Pattern, Events, Variation (`VARIATION` + `GrooveApply`/`StepKnob`), Navigate (`SHIFT + VARIATION`), and Duplicate / Double on the Maschine Mikro MK3 using a modular clean-room Lua architecture.

**Architecture:** Split `crates/surface/lua/devices/maschine_mikro_mk3/` into four focused modules (`main.lua`, `browse.lua`, `overlays.lua`, `screen.lua`) registered in `crates/surface/src/sources.rs`, sharing a single state table `st`. Add three small Rust hooks (`Action::GrooveApply`, `Action::StepKnob`, and including `mikro_device` in `v.browser` refresh) so Variation and Browse work seamlessly with the Mikro's detent push-encoder.

**Tech Stack:** Rust (`deckard-surface`, `deckard` viewer, `mlua`), Lua 5.4, `cargo test`

**Spec:** [2026-11-18-mikro-workflows-design.md](file:///home/zanpa/Documents/Deckard-main/docs/superpowers/specs/2026-11-18-mikro-workflows-design.md)

## Global Constraints

- **Clean-room policy:** Zero proprietary code, SDK headers, decompiled binaries, or copyrighted vendor documentation; original idiomatic Rust and Lua only.
- **No HID regressions:** Do not modify `crates/mikro/src/lib.rs` button bit indices or `crates/mikro/src/leds.rs` register mappings.
- **Button name compatibility:** Accept both `BUTTON_*` HID names from `crates/mikro` and unprefixed short names used by `crates/surface/src/mikro_tests.rs`.
- **OLED bounds:** All `screen.lua` output must fit within 128×32 pixels (top status bar rows 0–9, content rows 11–31, 5×7 font with 6 px char advance).
- **Shipped registry:** Every new `.lua` file under `crates/surface/lua/devices/maschine_mikro_mk3/` must be listed in `SHIPPED` in `crates/surface/src/sources.rs`.
- **Workspace note:** This workspace is not initialized as a git repository; skip `git commit` steps and verify with `cargo test` after every task.

## Review Focus

1. **Holding `FIXED VEL` + turning encoder must not toggle Fixed Velocity on release** (and tapping `FIXED VEL` while 16 Velocities is on exits 16 Velocities cleanly) → pinned in Task 2.
2. **Pressing `LEFT`/`RIGHT` in `BROWSE` when `products` or `attributes` are empty must skip empty columns cleanly without sticking or infinite-looping** → pinned in Task 3.
3. **`SHIFT + DUPLICATE` (Double) while `SCENE` or `PATTERN` is pinned must double the focused pattern without leaving `dup_active` stuck on** → pinned in Task 4.
4. **Temporarily holding `SCENE`/`PATTERN`/`EVENTS` while `BROWSE` is toggled ON must restore encoder and OLED control to `BROWSE` upon release** → pinned in Task 5.
5. **In `VARIATION`, sparse `s.control.knobs` (slots 5 and 6 are `false` on Variation) must be skipped by `LEFT`/`RIGHT` and initial selection so `step_knob` never targets an empty slot** → pinned in Task 5.

---

### Task 1: Rust Surface & Viewer Hooks (`GrooveApply`, `StepKnob`, Mikro Browser Guard)

**Files:**
- Modify: `crates/surface/src/lib.rs` (`Action` enum)
- Modify: `crates/surface/src/api.rs` (`deckard.groove_apply`, `deckard.step_knob`)
- Modify: `apps/viewer/src/main.rs` (`surface_act`, `step_knob` helper, `surface_view` browser guard at line 5437)
- Test: `apps/viewer/src/mikro_tests.rs`

**Interfaces:**
- Consumes: `App::groove`, `layout::channel_page`, `App::control_request`, `App::surface_view`
- Produces:
  - `Action::GrooveApply` → Lua `deckard.groove_apply()`
  - `Action::StepKnob { knob: usize, steps: i64, fine: bool }` → Lua `deckard.step_knob(knob, steps, fine)` (1-based `knob` 1..=8, integer `steps`, optional bool `fine`)
  - `View::browser` populated when `self.mikro_device.is_some() && self.browser.open`

- [ ] **Step 1: Write failing integration tests in `apps/viewer/src/mikro_tests.rs`**

Add tests:
- `mikro_step_knob_moves_discrete_and_continuous_groove_params`: opens `GroovePage(1)` (Variation), asserts 1 click (`Action::StepKnob { knob: 7, steps: 1, fine: false }`) flips `Live` from Off to On immediately, 1 click on `knob: 6` steps `Distribution` immediately, and 1 click on `knob: 0` (`Amount`) moves from `0 %` to `5 %` (and with `fine: true` moves by `1 %`).
- `mikro_groove_apply_triggers_variation`: adds notes to focused sound, sets Variation `velocity_amount > 0`, dispatches `Action::GrooveApply`, asserts notes were updated without error.
- `mikro_browser_view_populated_when_open`: sets `app.browser.open = true` with `app.mikro_device.is_some()`, asserts `app.surface_view().browser.kind == app.browser.kind` and `products`/`results` mirror `app.browser.view()`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p deckard -- mikro_step_knob mikro_groove_apply mikro_browser_view`
Expected: FAIL to compile (`Action::GrooveApply` and `Action::StepKnob` do not exist).

- [ ] **Step 3: Add `Action::GrooveApply` and `Action::StepKnob` in `crates/surface/src/lib.rs` and `crates/surface/src/api.rs`**

- In `crates/surface/src/lib.rs` (`pub enum Action`):
  - Add `GrooveApply`
  - Add `StepKnob { knob: usize, steps: i64, fine: bool }`
- In `crates/surface/src/api.rs` (`install`):
  - Add `request!("groove_apply", () => Action::GrooveApply);`
  - Add `deckard.step_knob(knob: usize, steps: i64, fine: Option<bool>)`: validate `1..=8`, emit `Action::StepKnob { knob: index(knob, "a knob")?, steps, fine: fine.unwrap_or(false) }`.

- [ ] **Step 4: Handle `GrooveApply`, `StepKnob`, and Mikro browser guard in `apps/viewer/src/main.rs`**

- At `apps/viewer/src/main.rs:5437`, change browser guard to:
  `if self.surface.page() == "browse" || ((self.jam_device.is_some() || self.mikro_device.is_some()) && self.browser.open)`
- In `surface_act`:
  - `A::GrooveApply`: look up `layout::channel_page(self, &doc.borrow()).and_then(|(_, _, pg)| pg.button)` and if `Some(b)`, call `self.groove(b)`.
  - `A::StepKnob { knob, steps, fine }`: implement `fn step_knob(&mut self, pos: usize, steps: i64, fine: bool)`:
    - Return early if `steps == 0` or `doc` is `None`.
    - Fetch `(knobs, routes)` identically to `R::Turn` (channel page when `self.channel`, else focused slot page).
    - Resolve `Some(Some((_, _, value, Some(edit)))) = knobs.get(pos).cloned()`.
    - Reset `self.knob_acc[pos.min(7)] = 0.0` and set `self.knob_turned[pos.min(7)] = Some(Instant::now())`.
    - Dispatch by `edit` variant:
      - `Edit::Route(cur)`: advance index in `routes` by `steps` clamped to `0..sets.len()` and apply `Act::SetRoute`.
      - `Edit::Toggle(..)`: compute `next = (value >= 0.5)` shifted by `steps.signum()` (or `steps > 0` → `1.0`, `steps < 0` → `0.0`? Better: clamp `(i64::from(value >= 0.5) + steps).clamp(0, 1) as f32` so clockwise turns on and counter-clockwise turns off cleanly) and apply `edit.to_act(to)`.
      - `Edit::Choice(_, _, options, cur, _)`: `to = (cur as i64 + steps).clamp(0, (options.len().saturating_sub(1)) as i64)` → `edit.to_act(to as f32 / (options.len().max(2) - 1) as f32)`.
      - `Edit::Int(_, _, lo, hi, _)`: `cur = (lo + value as f64 * (hi - lo)).round()`, `to = (cur + steps as f64).clamp(lo, hi)` → `edit.to_act(((to - lo) / (hi - lo).max(1.0)) as f32)`.
      - `Edit::PluginChoice(slot, id, count, cur, _)`: if `zhora_offered` returns channels, use `zhora_ui::step_choice(cur, steps, &channels)`, else `(cur as i64 + steps).clamp(0, count as i64) as usize` → `Act::PluginParam(slot, id, to as f64 / count.max(1) as f64)`.
      - `Edit::MidiInputParam(_, _, _, _, count, _)`: if `count >= 2`, step index by `steps` clamped to `0..count-1` → `edit.to_act(to as f32 / (count - 1) as f32)`.
      - `Edit::Param(t, f, lo, hi, _)` where `(f.starts_with("sequence_") || f == "base_key") && hi - lo >= 2.0`: step by `steps as f64 * if fine { 1.0 } else if hi - lo >= 20.0 { 5.0 } else { 1.0 }` clamped to `lo..=hi` → `Act::SetParam(t, f, to.round())`.
      - Default continuous `Edit`: `to = (value as f64 + steps as f64 * if fine { 0.01 } else { 0.05 }).clamp(0.0, 1.0)` → `edit.to_act(to as f32)`.

- [ ] **Step 5: Run tests to verify pass**

Run: `cargo test -p deckard-surface -- mikro && cargo test -p deckard -- mikro`
Expected: All existing and new Task 1 tests PASS.

---

### Task 2: Modular Lua Skeleton, Button Normalization, Fixed Velocity / 16 Velocities & Base `ERASE`/`SELECT`

**Files:**
- Create: `crates/surface/lua/devices/maschine_mikro_mk3/browse.lua` (initial interface stub)
- Create: `crates/surface/lua/devices/maschine_mikro_mk3/overlays.lua` (Fixed Vel, 16 Vel, overlay/duplicate state helpers)
- Create: `crates/surface/lua/devices/maschine_mikro_mk3/screen.lua` (modular 128×32 OLED renderer with popup support & `FV`/`16V` badge)
- Modify: `crates/surface/src/sources.rs` (add `browse.lua`, `overlays.lua`, `screen.lua` to `SHIPPED`)
- Modify: `crates/surface/lua/devices/maschine_mikro_mk3/main.lua`
- Test: `crates/surface/src/mikro_tests.rs`, `apps/viewer/src/mikro_tests.rs`

**Interfaces:**
- Consumes: `deckard.fixed_velocity(bool)`, `deckard.velocity(v)`, `deckard.erase_sound(n)`, `deckard.reset_sound(n)`, `deckard.events("erase_pitch", pitch)`, `deckard.focus_sound(n)`
- Produces:
  - Shared state table `st` (schema from Spec §5.3) with helper methods:
    - `st.normalize(name) -> string`
    - `st.held(canon) -> bool`
    - `st.shift() -> bool`
    - `st.popup(text, sub)` (sets 1.5s OLED popup)
    - `st.pad_silenced() -> bool` (true when pad-consuming overlay/modifier active)
    - `st.clear_overlays()` (closes pinned overlays, `dup_active`, `dup`)
  - `browse` module interface: `browse.button(st, canon, down) -> bool`, `browse.encoder(st, steps) -> bool`, `browse.encoder_press(st) -> bool`, `browse.leds(st, s)`
  - `overlays` module interface: `overlays.button(st, canon, down) -> bool`, `overlays.pad(st, pad) -> bool`, `overlays.encoder(st, steps) -> bool`, `overlays.encoder_press(st) -> bool`, `overlays.leds(st, s)`
  - `screen` module interface: `screen.draw(st, s)`

- [ ] **Step 1: Write failing tests in `crates/surface/src/mikro_tests.rs` and `apps/viewer/src/mikro_tests.rs`**

In `crates/surface/src/mikro_tests.rs`:
- `mikro_fixed_velocity_toggle_and_encoder_adjust`:
  - Tap `BUTTON_FIX_VELOCITY` (with `v.fixed_velocity = false`) → emits `Action::FixedVelocity(true)` on release.
  - Hold `BUTTON_FIX_VELOCITY`, turn encoder `+2`, release → emits `Action::VelocityValue(110)` (from 100, +5 per click) and does **not** emit `Action::FixedVelocity` on release (Review Focus #1).
  - With `v.fixed_velocity = true`, `pad_map` has `fixed_velocity == true` and `velocity == 100`, and `LED_FIX_VELOCITY == ON`.
- `mikro_sixteen_velocities_mode`:
  - `SHIFT + BUTTON_FIX_VELOCITY` turns on 16 Velocities: `pad_map` maps all 16 pads to focused sound (`s.sound`), `pad_velocities` strictly increase from `8` (pad 1) to `127` (pad 16), `LED_FIX_VELOCITY == ON`.
  - Pressing pad 5 in 16 Velocities emits no `Action::FocusSound`.
  - Tapping `BUTTON_FIX_VELOCITY` (without Shift) while in 16 Velocities exits 16 Velocities cleanly without emitting `Action::FixedVelocity` (Review Focus #1).
- `mikro_erase_and_select_silence_pads_and_act`:
  - While `BUTTON_TRANSPORT_ERASE` held: `pad_map` has 0 mapped pads; pressing pad 2 emits `Action::EraseSound(1)`; with `SHIFT` also held emits `Action::ResetSound(1)`.
  - While `BUTTON_SELECT` held: `pad_map` has 0 mapped pads; in Step mode pressing pad 3 emits `Action::FocusSound(2)` and does **not** emit `Action::StepToggle`.

In `apps/viewer/src/mikro_tests.rs`:
- `mikro_fixed_velocity_and_sixteen_levels_drive_hit_velocity`: verifies `mikro_io::hit()` returns fixed velocity when on, pressure velocity when toggled off, and stepped velocities `8..127` in 16 Velocities mode.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p deckard-surface -- mikro_fixed_velocity mikro_sixteen_velocities mikro_erase_and_select`
Expected: FAIL.

- [ ] **Step 3: Register modules in `crates/surface/src/sources.rs` and create `browse.lua`, `overlays.lua`, `screen.lua`, and refactored `main.lua`**

- Add the three new `SHIPPED` entries to `crates/surface/src/sources.rs`.
- Implement `main.lua` with canonical normalization, `st` table, `M.pads()` forwarding `s.fixed_velocity`/`s.velocity` + silencing pads when `st.pad_silenced()` + 16 Velocities formula `math.floor(i * 127 / 16 + 0.5)`, base-mode `ERASE` / `SHIFT + ERASE` / `SELECT` pad handling, and delegation to `overlays`, `browse`, `screen`.
- Implement `FIXED_VEL` hold/tap/Shift handling in `overlays.lua`.
- Implement modular `screen.lua` preserving all existing base-mode drawings plus popup box and `FV`/`16V` indicators.
- Create minimal stub `browse.lua` returning `false` from handlers (filled in Task 3).

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test -p deckard-surface -- mikro && cargo test -p deckard -- mikro`
Expected: All existing and Task 2 tests PASS.

---

### Task 3: Library Browse Toggle (`BROWSE`), Push Encoder & `STAR` Favorites

**Files:**
- Modify: `crates/surface/lua/devices/maschine_mikro_mk3/browse.lua`
- Modify: `crates/surface/lua/devices/maschine_mikro_mk3/main.lua` (wire `browse` priority in `button`/`encoder`/`leds`)
- Modify: `crates/surface/lua/devices/maschine_mikro_mk3/screen.lua` (Browse OLED view)
- Test: `crates/surface/src/mikro_tests.rs`, `apps/viewer/src/mikro_tests.rs`

**Interfaces:**
- Consumes: `st` (`browse`, `browse_field`, `browse_prehear`, `clear_overlays`, `shift`, `popup`), `deckard.library`, `deckard.browse_kind`, `deckard.browse_product`, `deckard.browse_attribute`, `deckard.browse_focus`, `deckard.browse_prehear`, `deckard.browse_load`, `deckard.browse_favorites`, `deckard.browse_set_favorite`
- Produces: Complete `browse.lua` module + OLED browse rendering in `screen.lua`

- [ ] **Step 1: Write failing tests in `crates/surface/src/mikro_tests.rs` and `apps/viewer/src/mikro_tests.rs`**

In `crates/surface/src/mikro_tests.rs`:
- `mikro_browse_toggle_scroll_prehear_and_load`:
  - Tap `BUTTON_BROWSE` → emits `Action::Library(true)`, `LED_BROWSE == ON`, OLED renders non-blank browse screen.
  - Encoder `+1` on default field 6 (Results) → emits `Action::Browse(Browse::Focus(1))` and `Action::Browse(Browse::Prehear)`.
  - `SHIFT` + encoder `+1` → emits `Action::Browse(Browse::Focus(7))`.
  - `BUTTON_ENCODER_PRESS` on Results → emits `Action::Browse(Browse::Load)`.
  - Tap `BUTTON_BROWSE` again → emits `Action::Library(false)`, `LED_BROWSE == DIM`.
- `mikro_browse_star_favorites_and_filter_field_skipping`:
  - With `BROWSE` active and `v.browser` having empty `products` and empty `attributes[2]` (Type/Char non-empty):
  - `BUTTON_STAR` → emits `Action::Browse(Browse::Favorites)`.
  - `SHIFT + BUTTON_STAR` → emits `Action::Browse(Browse::SetFavorite)`.
  - `BUTTON_LEFT` from Results (6) skips empty columns cleanly and lands on the previous non-empty field; repeating `BUTTON_LEFT` stops at Kind (1) without looping (Review Focus #2).
  - `BUTTON_ENCODER_PRESS` on a non-Results field jumps `browse_field` to Results (6) without loading.
  - `SHIFT + BUTTON_BROWSE` toggles prehear off so subsequent encoder scroll omits `Browse::Prehear`.

In `apps/viewer/src/mikro_tests.rs`:
- `mikro_browse_toggles_app_browser_panel`: presses `BUTTON_BROWSE` twice through `mikro_events`, asserting `app.browser.open` flips `false → true → false`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p deckard-surface -- mikro_browse`
Expected: FAIL.

- [ ] **Step 3: Implement `browse.lua` and Browse rendering in `screen.lua`**

- Field order `1..6`: `1 = KIND`, `2 = PRODUCT`, `3 = TYPE`, `4 = SUB-TYPE`, `5 = CHAR`, `6 = RESULTS`.
- `field_available(b, f)`: true for `1` and `6`; `#b.products > 0` for `2`; `#b.attributes[f - 2].values > 0` for `3..5`.
- `BROWSE` down (no Shift): toggle `st.browse`, call `deckard.library(st.browse)`; on enable call `st.clear_overlays()` and set `st.browse_field = 6`.
- `SHIFT + BROWSE` down: toggle `st.browse_prehear`, popup `PREHEAR: ON/OFF`.
- `STAR` down (when `st.browse`): `SHIFT` → `deckard.browse_set_favorite()`, else `deckard.browse_favorites()`.
- `LEFT`/`RIGHT` down (when `st.browse` and no overlay active): step `st.browse_field` to previous/next `field_available` column.
- `encoder(st, steps)`: step active field (`Kind` 1..7, `Product` nil..#products, `Attribute` nil..#values, `Results` ±1 or ±7 with `SHIFT` + `browse_prehear()` when `st.browse_prehear` and `b.kind ~= 1` and `#b.results > 0`).
- `encoder_press(st)`: if `st.browse_field == 6`, call `deckard.browse_load()` + popup `LOADED`; else set `st.browse_field = 6`.
- `leds`: `LED_BROWSE` (`on`/`dim`), `LED_STAR` (`on` if `b.favorites` else `dim` when browsing, `off` otherwise), `LED_LEFT`/`LED_RIGHT` when prev/next available field exists.
- `screen.lua`: draw `BROWSE` | `<KIND>` (or `FAV`), active filter field + value on row 13, focused result name (+ `*` if favorite) on row 23.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test -p deckard-surface -- mikro && cargo test -p deckard -- mikro`
Expected: All Task 3 tests PASS.

---

### Task 4: `SCENE`, `PATTERN`, and Orthogonal `DUPLICATE` / `DOUBLE` Overlays

**Files:**
- Modify: `crates/surface/lua/devices/maschine_mikro_mk3/overlays.lua`
- Modify: `crates/surface/lua/devices/maschine_mikro_mk3/main.lua` (delegate `GROUP` + `dup_active`, `M.pads()` silence check)
- Modify: `crates/surface/lua/devices/maschine_mikro_mk3/screen.lua` (Scene, Pattern, Duplicate OLED views)
- Test: `crates/surface/src/mikro_tests.rs`, `apps/viewer/src/mikro_tests.rs`

**Interfaces:**
- Consumes: `deckard.focus_scene`, `deckard.scene_edit`, `deckard.delete_scene`, `deckard.copy_scene`, `deckard.pick_pattern`, `deckard.new_pattern`, `deckard.pattern_length`, `deckard.pattern_edit`, `deckard.delete_pattern`, `deckard.copy_pattern`, `deckard.copy_sound`, `deckard.copy_group`
- Produces: Complete Scene, Pattern, and orthogonal Duplicate/Double handlers in `overlays.lua` + OLED layouts in `screen.lua`

- [ ] **Step 1: Write failing tests in `crates/surface/src/mikro_tests.rs` and `apps/viewer/src/mikro_tests.rs`**

In `crates/surface/src/mikro_tests.rs`:
- `mikro_scene_hold_and_tap_to_pin`:
  - Hold `BUTTON_SCENE`, press pad 2 → emits `Action::FocusScene(1)`, `pad_map` empty while held; release `BUTTON_SCENE` → overlay closes (LED_SCENE dim).
  - Quick tap `BUTTON_SCENE` (down + up with no action) → stays pinned (`LED_SCENE == ON`), pressing pad 3 (`#scenes + 1`) emits `Action::SceneEdit("create")`; tapping `BUTTON_SCENE` again unpins and closes.
  - With `BUTTON_TRANSPORT_ERASE` held in Scene, pad 1 emits `Action::DeleteScene(0)`.
  - `BUTTON_RIGHT` / `BUTTON_LEFT` steps `scene_bank`; encoder turn emits `FocusScene`; encoder press emits `SceneEdit("create")`.
- `mikro_pattern_hold_pin_length_and_crud`:
  - Tap-to-pin `BUTTON_PATTERN`: pad 1 emits `PickPattern(0)`, empty pad 4 emits `NewPatternAt { group: 0, slot: 3 }`, `pad_map` empty.
  - Encoder `+1` doubles pattern length (`PatternLength(4 * 3840)` from `2 * 3840`), `SHIFT` + encoder `+1` adds 1 bar (`PatternLength(3 * 3840)`).
  - `ERASE` + pad 1 emits `DeletePattern { group: 0, pattern: 0 }`.
- `mikro_duplicate_orthogonal_and_double`:
  - `SHIFT + BUTTON_DUPLICATE` emits `Action::PatternEdit("double")`, even when `PATTERN` is pinned, and leaves `dup_active == false` (`LED_DUPLICATE != ON`) (Review Focus #3).
  - Hold `BUTTON_DUPLICATE` in Pad mode: pad 1 (source) then pad 4 (dest) emits `Action::CopySound { from: 0, to: 3 }`; releasing closes `dup_active`.
  - Tap-to-pin `BUTTON_PATTERN`, then tap-to-pin `BUTTON_DUPLICATE`: pad 1 then pad 5 emits `Action::CopyPattern { group: 0, from: 0, to: 4 }`.
  - Tap-to-pin `BUTTON_DUPLICATE` first, then hold `BUTTON_SCENE`: pad 1 then pad 2 emits `Action::CopyScene { from: 0, to: 1 }`.
  - Hold `BUTTON_GROUP` + `BUTTON_DUPLICATE`: pad 1 then pad 3 emits `Action::CopyGroup { from: 0, to: 2 }`.

In `apps/viewer/src/mikro_tests.rs`:
- `mikro_shift_duplicate_doubles_real_pattern`: adds a note at tick 0 in a 1-bar pattern, presses `SHIFT + BUTTON_DUPLICATE`, verifies pattern length doubled and a second note exists in the second half.
- `mikro_scene_and_pattern_create_in_app`: creates a new scene via `SCENE` + pad 2 and a new pattern via `PATTERN` + pad 2 in a live `App`.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p deckard-surface -- mikro_scene mikro_pattern mikro_duplicate`
Expected: FAIL.

- [ ] **Step 3: Implement Scene, Pattern, and Orthogonal Duplicate/Double in `overlays.lua`, `main.lua`, and `screen.lua`**

- Implement shared hold-to-use / tap-to-pin helper for `SCENE`, `PATTERN`, `EVENTS` (`st.overlay`, `st.overlay_pinned`, `st.overlay_used`) and separate orthogonal lifecycle for `DUPLICATE` (`st.dup_active`, `st.dup_pinned`, `st.dup_used`, `st.dup`, `st.dup_flash`).
- `SHIFT + DUPLICATE`: immediately call `deckard.pattern_edit("double")` + popup `PATTERN DOUBLED`, without touching `st.dup_active`.
- Pattern length step helper: matches MK3 `pages/pattern.lua` (`bar = 960 * 4 // denom * numer`, half-bar powers of two normally; `±bar` clamped `>= bar` when `SHIFT`).
- `DUPLICATE` target resolution priority: `st.held_group` → `"group"`, `st.overlay == "pattern"` → `"pattern"` (1-based slot numbers `at`), `st.overlay == "scene"` → `"scene"`, otherwise `"sound"`.
- Render Scene, Pattern, and Duplicate LEDs and OLED views in `overlays.lua` and `screen.lua`.

- [ ] **Step 4: Run tests to verify pass**

Run: `cargo test -p deckard-surface -- mikro && cargo test -p deckard -- mikro`
Expected: All Task 4 tests PASS.

---

### Task 5: `EVENTS`, `VARIATION`, `NAVIGATE` (`SHIFT + VARIATION`) & Full Encoder Priority Verification

**Files:**
- Modify: `crates/surface/lua/devices/maschine_mikro_mk3/overlays.lua`
- Modify: `crates/surface/lua/devices/maschine_mikro_mk3/main.lua`
- Modify: `crates/surface/lua/devices/maschine_mikro_mk3/screen.lua` (Events, Variation, Navigate OLED views)
- Test: `crates/surface/src/mikro_tests.rs`, `apps/viewer/src/mikro_tests.rs`

**Interfaces:**
- Consumes: `deckard.events(...)`, `deckard.groove_page(2)`, `deckard.previous_page()`, `deckard.next_page()`, `deckard.step_knob(...)`, `deckard.groove_apply()`, `deckard.song_view`, `deckard.mixer_view`, `deckard.follow`, `deckard.show_plugins`
- Produces: Complete Events, Variation, and Navigate handlers in `overlays.lua` + OLED views in `screen.lua`

- [ ] **Step 1: Write failing tests in `crates/surface/src/mikro_tests.rs` and `apps/viewer/src/mikro_tests.rs`**

In `crates/surface/src/mikro_tests.rs`:
- `mikro_events_select_edit_and_erase`:
  - Tap-to-pin `BUTTON_EVENTS`: `pad_map` empty; pad 1 emits `Action::Events("select_sound", 0)`; with `ERASE` held emits `Action::EraseSound(0)`.
  - Encoder `+1` on default param 1 (POS) emits `Events("nudge", 1)`; with `SHIFT` emits `Events("nudge_fine", 1)`.
  - `BUTTON_RIGHT` twice moves param to VEL (3) → encoder `+1` emits `Events("velocity", 1)`.
  - `SHIFT + BUTTON_ENCODER_PRESS` emits `Events("select_all", 0)` when none selected, `Events("select_none", 0)` when notes are selected.
  - Pad LEDs light only pads that have notes in `v.notes`, bright when all selected.
- `mikro_variation_toggle_sparse_knobs_and_apply`:
  - Populate `v.control.knobs` with slots 1..4 populated, 5..6 `None`, 7..8 populated (matching real Variation page).
  - Press `BUTTON_VARIATION` → emits `Action::GroovePage(1)`, `LED_VARIATION == ON`, pads remain playable in `pad_map`.
  - Step `BUTTON_RIGHT` from slot 4 → skips empty slots 5 & 6 and lands on slot 7 (Review Focus #5); encoder `+1` emits `Action::StepKnob { knob: 6, steps: 1, fine: false }`.
  - `SHIFT + BUTTON_RIGHT` emits `Action::Page(true)`.
  - `BUTTON_ENCODER_PRESS` emits `Action::GrooveApply`.
  - Press `BUTTON_VARIATION` again → exits Variation overlay.
- `mikro_navigate_toggle_and_pads`:
  - `SHIFT + BUTTON_VARIATION` enters Navigate (`LED_VARIATION == ON`, `pad_map` empty).
  - Pad 13 → `Action::SongView(true)`, Pad 14 → `Action::MixerView(true)`, Pad 15 → `Action::Follow(true)`, Pad 16 → `Action::ModulesVisible(...)`, Pad 1/2 → `Action::Page(false/true)`, Pad 9/10 → `FocusGroup`, Pad 5/6 → `FocusScene`.
  - `SHIFT + BUTTON_VARIATION` again exits Navigate.
- `mikro_encoder_priority_returns_to_browse`:
  - Toggle `BUTTON_BROWSE` ON.
  - Hold `BUTTON_TEMPO` + encoder `+1` → adjusts Tempo (not Browse); release `BUTTON_TEMPO` → encoder `+1` scrolls Browse again.
  - Hold `BUTTON_SCENE` + encoder `+1` → changes Scene; release `BUTTON_SCENE` → `st.browse` is still ON and encoder `+1` scrolls Browse again (Review Focus #4).

In `apps/viewer/src/mikro_tests.rs`:
- `mikro_variation_encoder_and_apply_end_to_end`: adds notes to focused sound, presses `BUTTON_VARIATION`, turns encoder to raise Velocity Amount, presses `BUTTON_ENCODER_PRESS`, verifies notes were varied with no Lua error.

- [ ] **Step 2: Run tests to verify failure**

Run: `cargo test -p deckard-surface -- mikro_events mikro_variation mikro_navigate mikro_encoder_priority`
Expected: FAIL.

- [ ] **Step 3: Implement `EVENTS`, `VARIATION`, and `NAVIGATE` in `overlays.lua`, `main.lua`, and `screen.lua`**

- **`EVENTS`:**
  - `EVENTS_PARAMS = { "POS", "PITCH", "VEL", "LEN", "PROB", "EVENT" }`.
  - Pads select/erase by sound (in `pad`/`step`) or by pitch `clamp(60 + st.octave * 12 + (pad - 1), 0, 127)` (in `keyboard`/`chords`).
  - `LEFT`/`RIGHT` cycles `st.events_param` `1..6`; encoder edits selected notes; encoder press cycles param (with `SHIFT` toggles `select_all`/`select_none`).
  - Pad LEDs: light pads that have notes in the pattern span, bright if all selected or `ERASE` held.
- **`VARIATION`:**
  - Toggle on `VARIATION` (without Shift); on enter call `deckard.groove_page(2)` and snap `st.variation_knob` to the first non-false entry in `s.control.knobs`.
  - `next_active_knob(knobs, cur, dir)`: finds next/prev index in `1..8` where `knobs[i]` is a table (non-false); always ensure `st.variation_knob` points to an active knob before calling `deckard.step_knob(st.variation_knob, steps, shift)`.
  - `SHIFT + LEFT`/`RIGHT`: `deckard.previous_page()` / `deckard.next_page()`.
  - `ENCODER_PRESS`: `deckard.groove_apply()` + popup.
  - Pads stay playable (excluded from `st.pad_silenced()`).
- **`NAVIGATE` (`SHIFT + VARIATION`):**
  - Toggle on `SHIFT + VARIATION`; included in `st.pad_silenced()`.
  - 16-pad layout per Spec §5.5.G (Pads 13–16: Song/Ideas, Mixer, Follow, Plug-ins; 9–12: Group -/+, Sound -/+; 5–8: Scene -/+, Pattern -/+; 1–4: Page -/+, Octave -/+).
  - Encoder steps Scene (Ideas view) or Section (Song view). `LEFT`/`RIGHT` calls `previous_page`/`next_page`.
- **`screen.lua`:** Render Events, Variation (with `bar()` progress indicator), and Navigate OLED views.

- [ ] **Step 4: Run full Mikro and Surface test suites**

Run: `cargo test -p deckard-mikro && cargo test -p deckard-surface && cargo test -p deckard -- mikro`
Expected: ALL tests PASS with zero errors or warnings in touched files.
