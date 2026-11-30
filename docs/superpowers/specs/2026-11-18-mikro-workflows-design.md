# Maschine Mikro MK3 Core Workflows & Library Browse Design

**Date:** 2026-11-18
**Status:** Approved
**Target:** Clean-room Maschine Mikro MK3 controller layer in Deckard (`crates/surface`, `apps/viewer`)

---

## 1. Intent & Why

The Maschine Mikro MK3 USB HID driver (`crates/mikro`) and core transport/surface controls have been physically verified on hardware. The next step toward full Maschine Mikro MK3 parity for the upcoming Deckard release is wiring up the core production workflow buttons and library browsing so a user can build patterns, manage scenes, dial velocities, vary grooves, duplicate material, navigate Deckard's views, and browse/load samples from the controller without reaching for the mouse.

This work also establishes a modular Lua structure under `crates/surface/lua/devices/maschine_mikro_mk3/` so upcoming features (including the new sampler in PR #175, Note Repeat, Lock, and Plug-in control) can be added as clean, isolated modules without merge conflicts or a monolithic `main.lua`.

---

## 2. Goals, Non-Goals & Anti-Goals

### Goals
1. Wire up all seven requested workflow areas cleanly on the Maschine Mikro MK3:
   - **Fixed Velocity** (`FIXED VEL`) & **16 Velocities** (`SHIFT + FIXED VEL`)
   - **Library Browse** (`BROWSE` toggle) with push-encoder scrolling/prehear/loading and dedicated **`STAR`** Favorites controls
   - **Scene** (`SCENE`) selection, creation, banking, deletion, and duplication
   - **Pattern** (`PATTERN`) selection, creation, banking, length editing, deletion, and duplication
   - **Events** (`EVENTS`) selection and note parameter editing (Position/Nudge, Pitch, Velocity, Length, Probability)
   - **Variation** (`VARIATION`) Groove Variation/Generate parameter editing and direct hardware Apply/Generate via a minimal `deckard.groove_apply()` Rust hook
   - **Navigate** (`SHIFT + VARIATION`) using Deckard's existing view, bank, octave, and page controls
   - **Duplicate** (`DUPLICATE`) source→destination cloning for Sounds, Groups, Patterns, and Scenes, plus **Double** (`SHIFT + DUPLICATE`) to double the focused pattern
2. Keep the push encoder context-sensitive so library browsing works reliably whenever `BROWSE` is toggled on, and temporary modifier/overlay overrides cleanly return the encoder to browsing when released/exited.
3. Support both **hold-to-use** and **tap-to-pin** ergonomics for pad-overlay buttons (`SCENE`, `PATTERN`, `EVENTS`, `DUPLICATE`) since the Mikro MK3 has no dedicated hardware Pin button.
4. Suppress fast-path pad audio triggers (`M.pads()`) whenever a pad-consuming overlay or modifier (`SCENE`, `PATTERN`, `EVENTS`, `NAVIGATE`, `DUPLICATE`, `GROUP`, `MUTE`, `SOLO`, `SELECT`, `ERASE`) is active, while keeping pads playable in `BROWSE` and `VARIATION` for auditioning.
5. Structure the Mikro MK3 Lua scripts modularly to support upcoming full-parity features (PR #175 sampler, Sampling, Note Repeat, Lock, Plug-in control).

### Deferred to Follow-Up Milestones (Out of Scope for This Pass)
- **Desktop GUI element for Fixed Velocity** (deferred by user for a later pass).
- **Desktop Pattern Editor / Arranger zoom/scroll plumbing** for Navigate (deferred until discussed with the other Deckard devs).
- **Changes to `crates/mikro` USB HID report decoding or LED register mappings** (already physically verified on hardware; untouched unless physical testing finds an issue).
- **Sampling (`SAMPLING`), Plug-in/Channel (`PLUG-IN`), Note Repeat (`NOTE REPEAT`), Lock (`LOCK`), and Auto (`AUTO`)** — all exist in Deckard's surface API and will be implemented next as dedicated follow-up modules in this modular architecture once this batch is verified on hardware.

### Anti-Goals
- Do **not** break or regress any existing physically verified controls (Transport, Pad/Keyboard/Chords/Step modes, Smart Strip, Group/Mute/Solo, Tempo/Volume/Swing encoder overrides).
- Do **not** permanently hijack the encoder away from `BROWSE` when an overlay exits.
- Do **not** reproduce, copy, or adapt any proprietary Native Instruments code, SDK headers, decompiled binaries, or copyrighted documentation.

---

## 3. Constraints

1. **Clean-Room Policy:** All Rust and Lua code must be written from scratch using only Deckard's existing clean-room `deckard` Lua API, open-source community HID specs already in `crates/mikro`, and original logic.
2. **Existing Hardware Protocol:** Button names emitted by `crates/mikro/src/lib.rs` (e.g., `BUTTON_FIX_VELOCITY`, `BUTTON_SCENE`, `BUTTON_PATTERN`, `BUTTON_EVENTS`, `BUTTON_VARIATION`, `BUTTON_DUPLICATE`, `BUTTON_BROWSE`, `BUTTON_STAR`, `BUTTON_ENCODER_PRESS`) and LED names in `crates/mikro/src/leds.rs` must remain unchanged. Existing unit tests in `crates/surface/src/mikro_tests.rs` also send short button names (`"KEYBOARD"`, `"MOD"`), so the script must accept both prefixed and unprefixed names.
3. **OLED Resolution:** The Mikro MK3 display is 128×32 1-bit monochrome with a 5×7 font (6 px advance → ~21 characters per line; 10 px top status bar + rows 11–31 content area). All OLED layouts must fit cleanly in 128×32 pixels.
4. **Shipped Scripts Registry:** Any new Lua module under `crates/surface/lua/devices/maschine_mikro_mk3/` must be added to `SHIPPED` in `crates/surface/src/sources.rs`.

---

## 4. Approaches Considered

### Approach A: Single-File `devices/maschine_mikro_mk3/main.lua` + `groove_apply()`
Keep all Mikro MK3 workflow logic inside `main.lua` (matching `maschine_jam/main.lua`), adding only `Action::GrooveApply` in Rust.
- **Tradeoffs:** Zero changes to `sources.rs` and single-file user overrides, but `main.lua` would rapidly bloat past 2,000+ lines as Sampling (PR #175), Note Repeat, Lock, and Plug-ins are added next, increasing merge-conflict risk.

### Approach B (Chosen): Modular Lua Architecture under `devices/maschine_mikro_mk3/` + `groove_apply()`
Split the Mikro MK3 script into focused modules registered in `crates/surface/src/sources.rs`, plus `Action::GrooveApply` in Rust.
- **Tradeoffs:** Small upfront wiring in `sources.rs` and explicit shared state table passed between modules, in exchange for clean boundaries that let upcoming PR #175 Sampling, Note Repeat, Lock, and Plug-in modules drop in cleanly.
- **Why chosen:** The user's goal is full Maschine Mikro MK3 parity for the upcoming release (including integration with the new sampler in PR #175). Modularizing now prevents rewrite churn later.

---

## 5. Architecture & Detailed Design

### 5.1 Module Layout

```text
crates/surface/lua/devices/maschine_mikro_mk3/
├── device.lua       # unchanged manifest (VID 0x17CC, PID 0x1700)
├── main.lua         # entry point, state table, button normalization, base pad modes,
│                    # transport, strip, encoder router, pads/leds dispatch
├── browse.lua       # BROWSE toggle, library encoder/filter/load, STAR favorites
├── overlays.lua     # SCENE, PATTERN, EVENTS, VARIATION, NAVIGATE, DUPLICATE/DOUBLE,
│                    # FIXED VEL / 16 VEL
└── screen.lua       # 128×32 OLED rendering for base modes, overlays, browse & popups
```

Each module is loaded via `require("browse")`, `require("overlays")`, `require("screen")` (which `Sources::for_device` resolves to `devices/maschine_mikro_mk3/<name>.lua`). All modules operate on the single shared state table `st` owned by `main.lua` and passed as the first argument to module functions.

`crates/surface/src/sources.rs` adds the three new files to `SHIPPED`:
- `devices/maschine_mikro_mk3/browse.lua`
- `devices/maschine_mikro_mk3/overlays.lua`
- `devices/maschine_mikro_mk3/screen.lua`

### 5.2 Button Name Normalization & Hold Helpers

`main.lua` defines canonical short button names by stripping an optional `"BUTTON_"` prefix and mapping aliases:
- `TRANSPORT_PLAY` → `PLAY`
- `TRANSPORT_RECORD` / `RECORD` → `REC`
- `TRANSPORT_STOP` → `STOP`
- `TRANSPORT_LOOP` → `RESTART`
- `TRANSPORT_ERASE` → `ERASE`
- `FIX_VELOCITY` / `FIXED_VELOCITY` / `FIX_VEL` → `FIXED_VEL`

A shared helper `st.held(canon)` checks whether any known raw alias for `canon` is currently in `deckard.held(...)` (e.g., `deckard.held("SHIFT") or deckard.held("BUTTON_SHIFT")`, and for `FIXED_VEL` checks `BUTTON_FIX_VELOCITY`, `FIX_VELOCITY`, `FIXED_VEL`, `BUTTON_FIXED_VEL`).

### 5.3 Shared State (`st`) & Mode / Overlay Lifecycle

```lua
st = {
  -- Base pad mode
  mode = "pad",              -- "pad" | "keyboard" | "chords" | "step"
  sixteen_vel = false,       -- SHIFT + FIXED VEL sub-mode (pad mode 16 velocities)
  strip_mode = "pitch",      -- "pitch" | "mod" | "perform" | "notes"
  octave = 0,                -- -3 .. +3

  -- Toggled modes
  browse = false,            -- BROWSE toggle (opens/closes Deckard library panel)
  browse_field = 6,          -- active filter column: 1=Kind, 2=Product, 3=Type, 4=SubType, 5=Char, 6=Results
  browse_prehear = true,     -- prehear results when scrolling

  -- Active pad overlay: nil | "scene" | "pattern" | "events" | "variation" | "navigate"
  overlay = nil,
  overlay_pinned = false,    -- true when pinned (tap-to-pin or toggle overlays)
  overlay_used = false,      -- true if a pad/encoder/button action occurred while holding overlay button

  -- Orthogonal DUPLICATE state (composes cleanly with Pad mode, GROUP, PATTERN, and SCENE)
  dup_active = false,
  dup_pinned = false,
  dup_used = false,
  dup = nil,                 -- { kind = "sound"|"group"|"pattern"|"scene", group = g, at = n }
  dup_flash = nil,           -- { kind, group, at, until_at }

  -- Per-overlay sub-state
  scene_bank = 1,            -- 1-based bank of 16 scenes
  pattern_bank = 1,          -- 1-based bank of 16 patterns
  events_param = 1,          -- 1=POS, 2=PITCH, 3=VEL, 4=LEN, 5=PROB, 6=EVENT
  variation_knob = 1,        -- 1..8 selected active knob index on Groove page
  mixer_view = false,        -- tracked toggle for Navigate's Mixer pad

  -- Modifier holds (non-pinned)
  held_group = false,
  held_select = false,
  held_solo = false,
  held_mute = false,
  held_erase = false,
  held_fixed_vel = false,
  fixed_vel_used = false,    -- true if encoder turned while holding FIXED VEL (suppresses toggle on release)

  -- Strip & temporary OLED popup
  strip_pos = 0.0,
  strip_active = false,
  popup_text = "",
  popup_sub = "",
  popup_until = 0,
}
```

#### Hold-to-Use vs. Tap-to-Pin Rules
For **`SCENE`, `PATTERN`, `EVENTS`**:
- **Button Down:**
  - If `st.overlay == target and st.overlay_pinned` → close immediately (`st.overlay = nil, st.overlay_pinned = false`).
  - Otherwise → set `st.overlay = target`, `st.overlay_pinned = false`, `st.overlay_used = false` (clearing `st.dup` if switching target kind).
- **While Held:** Any pad press, encoder turn, encoder push, or `LEFT`/`RIGHT` action sets `st.overlay_used = true`.
- **Button Up:**
  - If `st.overlay == target` and `not st.overlay_pinned`:
    - If `st.overlay_used` → close overlay (`st.overlay = nil`).
    - If `not st.overlay_used` → pin it (`st.overlay_pinned = true`)!

For **`DUPLICATE`** *(design call — orthogonal state)*:
- Stored separately (`st.dup_active`, `st.dup_pinned`, `st.dup_used`) so it composes bidirectionally with `SCENE`, `PATTERN`, and `GROUP` (whether held or tap-to-pinned, in either order):
  - **Button Down (without Shift):** if `st.dup_active and st.dup_pinned` → clear `st.dup_active = false, st.dup_pinned = false, st.dup = nil`; else set `st.dup_active = true, st.dup_pinned = false, st.dup_used = false, st.dup = nil`.
  - **While Held:** any source/destination pad tap sets `st.dup_used = true` (and `st.overlay_used = true` if inside a held `SCENE`/`PATTERN` overlay).
  - **Button Up:** if `st.dup_active and not st.dup_pinned`: if `st.dup_used` → close (`st.dup_active = false, st.dup = nil`), else pin (`st.dup_pinned = true`).

- **Auto-exit:** Pressing any base pad mode button (`PAD_MODE`, `KEYBOARD`, `CHORDS`, `STEP`) closes any pinned overlay, clears pinned `DUPLICATE`, and exits `sixteen_vel`. Pressing `BROWSE` to turn browse on closes any pinned overlay and clears pinned `DUPLICATE` so the user immediately sees the browser on the OLED and owns the encoder.

For **`VARIATION`** and **`NAVIGATE` (`SHIFT + VARIATION`)**:
- Pure **toggle** on button down:
  - `VARIATION` (no shift): if `st.overlay == "variation"`, set `st.overlay = nil, st.overlay_pinned = false`; else set `st.overlay = "variation", st.overlay_pinned = true` and call `deckard.groove_page(2)` (opens Sound's Groove page, defaulting to Variation).
  - `SHIFT + VARIATION`: if `st.overlay == "navigate"`, set `st.overlay = nil, st.overlay_pinned = false`; else set `st.overlay = "navigate", st.overlay_pinned = true`.

For **`BROWSE`**:
- Pure **toggle** on button down:
  - Flip `st.browse = not st.browse`, call `deckard.library(st.browse)`.
  - When turning `st.browse` on, close any pinned overlay (`st.overlay = nil, st.overlay_pinned = false`) and default `st.browse_field = 6` (Results) so turning the encoder immediately scrolls samples/presets.
  - Note: Pressing `SCENE` / `PATTERN` / `EVENTS` / `DUPLICATE` temporarily overrides the OLED/encoder while active; when that temporary overlay closes, if `st.browse` is still `true`, the encoder and OLED automatically return to Browse!

### 5.4 Encoder Priority Stack

When `M.encoder(steps)` fires:
1. **Held parameter buttons (highest priority):**
   - `TEMPO` held → adjust tempo (`±1.0` BPM, `SHIFT` `±0.1`) + popup.
   - `VOLUME` held → adjust master volume (`±5%`, `SHIFT` `±1%`) + popup.
   - `SWING` held → adjust swing (`±5%`, `SHIFT` `±1%`) + popup.
   - `FIXED_VEL` held → mark `st.fixed_vel_used = true`, adjust `deckard.velocity(clamp(s.velocity + steps * (shift and 1 or 5), 1, 127))` + popup (`FIXED VEL: <v>`).
2. **Active overlay:**
   - `PATTERN` → adjust focused pattern length in powers of two from half a bar up (matching MK3 `pages/pattern.lua`: half-bar, 1 bar, 2, 4, 8, 16 bars; with `SHIFT`, step by 1 bar) via `deckard.pattern_length(next)`, mark `st.overlay_used = true`.
   - `SCENE` → step focused scene `clamp(s.scene + steps, 1, #s.scenes)` via `deckard.focus_scene`, mark `st.overlay_used = true`.
   - `EVENTS` → edit selected notes on active `st.events_param`:
     - `1` (POS): `deckard.events(shift and "nudge_fine" or "nudge", steps)`
     - `2` (PITCH): `deckard.events("pitch", steps)`
     - `3` (VEL): `deckard.events("velocity", steps)`
     - `4` (LEN): `deckard.events(shift and "length_fine" or "length", steps)`
     - `5` (PROB): `deckard.events("probability", steps)`
     - `6` (EVENT): `deckard.events("select_step", steps)`
     Mark `st.overlay_used = true`.
   - `VARIATION` → step the currently selected active Groove knob (`deckard.step_knob(st.variation_knob, steps, shift)`), so discrete toggles/choices move 1 option per detent click and continuous percentages move 5% (1% with `SHIFT`).
   - `NAVIGATE` → step through scenes (in Ideas view) or sections (in Song view) / sounds.
3. **`BROWSE` active:**
   - Adjust active `st.browse_field` (skipping empty attribute columns cleanly):
     - `1` (Kind): `deckard.browse_kind(clamp(b.kind + steps, 1, 7))`
     - `2` (Product): step `b.product` (nil = All, `1..#b.products`) via `deckard.browse_product(...)`
     - `3` (Type): step `b.attributes[1]` via `deckard.browse_attribute(1, ...)`
     - `4` (Sub-Type): step `b.attributes[2]` via `deckard.browse_attribute(2, ...)`
     - `5` (Character): step `b.attributes[3]` via `deckard.browse_attribute(3, ...)`
     - `6` (Results): `deckard.browse_focus(steps * (shift and 7 or 1))`; if `st.browse_prehear` and `b.kind ~= 1` (not Projects) and `#b.results > 0`, also call `deckard.browse_prehear()`.
4. **Idle fallback (`BROWSE` off, no modifier/overlay active):**
   - Step focused Sound `1..16` (or Group `1..#s.groups` with `SHIFT`), preserving existing behavior.

When **`ENCODER_PRESS`** (`BUTTON_ENCODER_PRESS`) is pressed down:
1. If `st.overlay == "variation"` → call `deckard.groove_apply()` + popup (`APPLIED` / `GENERATED`).
2. Else if `st.overlay == "events"` → cycle `st.events_param` (1→6→1), or with `SHIFT` toggle `select_all` / `select_none` (if any note selected → `select_none`, else `select_all`).
3. Else if `st.overlay == "pattern"` → `deckard.pattern_edit("create")` (quick create pattern), mark `st.overlay_used = true`.
4. Else if `st.overlay == "scene"` → `deckard.scene_edit("create")`, mark `st.overlay_used = true`.
5. Else if `st.browse` → if `st.browse_field == 6` (Results), call `deckard.browse_load()` + popup (`LOADED`); otherwise jump `st.browse_field = 6` (Results) so pushing enters the results list!

### 5.5 Feature-by-Feature Behavior

#### A. Fixed Velocity (`FIXED_VEL`) & 16 Velocities (`SHIFT + FIXED_VEL`)
- **`FIXED_VEL` without Shift:**
  - On down: `st.held_fixed_vel = true`, `st.fixed_vel_used = false`.
  - If encoder turned while held: adjusts `deckard.velocity(1..127)` and sets `st.fixed_vel_used = true`.
  - On up: `st.held_fixed_vel = false`. If `not st.fixed_vel_used`:
    - If `st.sixteen_vel` is on → turn off `st.sixteen_vel = false` (exits 16 Velocities back to normal Pad mode).
    - Else → toggle `deckard.fixed_velocity(not s.fixed_velocity)` + popup (`FIXED VEL: ON/OFF`).
- **`SHIFT + FIXED_VEL` (on down):**
  - Toggle `st.sixteen_vel = not st.sixteen_vel`. If enabling, ensure `st.mode = "pad"` and close any pinned pad overlay (`st.overlay = nil, st.overlay_pinned = false`) + popup (`16 VELOCITIES: ON/OFF`).
- **`M.pads()` routing:**
  - Always set `map.velocity = s.velocity or 100` and `map.fixed_velocity = (s.fixed_velocity == true)`.
  - If a pad-consuming overlay/modifier is active (`SCENE`, `PATTERN`, `EVENTS`, `NAVIGATE`, `dup_active`, `held_group`, `held_mute`, `held_solo`, `held_select`, `held_erase`), return `map` with **no pad entries** (silent pads).
  - **Base-mode `ERASE` & `SELECT` pad behavior** *(design call — matching MK3 `global.lua`)*:
    - With `held_erase` in base modes (`pad`/`step`): `deckard.erase_sound(pad)` (or `deckard.reset_sound(pad)` when `SHIFT` is also held); in `keyboard`/`chords`: `deckard.events("erase_pitch", pitch)`.
    - With `held_select` in base modes (`pad`/`step`/`keyboard`/`chords`): silently focuses that sound (`deckard.focus_sound(pad)`) without triggering audio or toggling a step.
  - If `st.sixteen_vel` and `st.mode == "pad"`:
    - All 16 pads map to `{ s.group, s.sound, 60, velocity = vel_for_pad(i) }` where `vel_for_pad(i) = math.floor(i * 127 / 16 + 0.5)` (16 evenly spaced velocities from `8` on Pad 1 up to `127` on Pad 16).
    - Pressing a pad in `sixteen_vel` does **not** change `s.sound` (focused sound stays locked).
  - Otherwise: existing `pad`, `keyboard`, `chords` mappings (and `step` has no fast-path note triggers).
- **LEDs:**
  - `LED_FIX_VELOCITY`: `"on"` if `s.fixed_velocity` or `st.sixteen_vel`, else `"dim"`.
  - In `sixteen_vel`: all 16 pads light in the focused sound's palette colour (pads 1–8 `"dim"`, pads 9–16 `"on"` to convey velocity gradient, with Pad 16 bright).

#### B. Browse Toggle & Favorites (`BROWSE`, `STAR`)
- **`BROWSE` button:** Toggles `st.browse`, calls `deckard.library(st.browse)`.
- **`STAR` button (when `st.browse` is active):**
  - Without Shift: `deckard.browse_favorites()` (toggle Favorites filter).
  - With Shift: `deckard.browse_set_favorite()` (star/unstar focused result).
- **`LEFT` / `RIGHT` (when `st.browse` is active and no overlay is active):**
  - Move `st.browse_field` backward/forward across fields `1..6` (`KIND`, `PRODUCT`, `TYPE`, `SUB-TYPE`, `CHAR`, `RESULTS`), skipping any attribute column (`3..5`) whose `values` table is empty (and skipping `2` if `#b.products == 0`), always allowing `1` (Kind) and `6` (Results).
- **`SHIFT + BROWSE`:** Toggle `st.browse_prehear = not st.browse_prehear` + popup (`PREHEAR: ON/OFF`).
- **LEDs:**
  - `LED_BROWSE`: `"on"` when `st.browse`, else `"dim"`.
  - `LED_STAR`: when `st.browse`, `"on"` if `s.browser.favorites` is true else `"dim"`; when not browsing, `"off"`.
  - `LED_LEFT` / `LED_RIGHT`: `"dim"` when a previous/next browse field exists.

#### C. Scene (`SCENE`)
- Hold-to-use / tap-to-pin overlay (`st.overlay = "scene"`).
- **Pads 1–16:** slot `at = (st.scene_bank - 1) * 16 + pad`.
  - If `st.held_erase`: if `s.scenes[at]` and `#s.scenes > 1`, `deckard.delete_scene(at)`.
  - Else if `st.dup_active`: two-step source→dest `deckard.copy_scene(from, at)` (allowed onto existing scenes or `#s.scenes + 1`).
  - Else if `s.scenes[at]`: `deckard.focus_scene(at)` (which launches next while playing, matching MK3 `pages/scene.lua`).
  - Else if `at == #s.scenes + 1`: `deckard.scene_edit("create")`.
- **`LEFT` / `RIGHT`:** decrement/increment `st.scene_bank` (min 1).
- **LEDs:** `LED_SCENE` = `"on"`; existing scenes lit in `sc.palette` (`"on"` for `at == s.scene`, `"dim"` for others); `#s.scenes + 1` lit dim white (`WHITE`, `"dim"`); rest off.

#### D. Pattern (`PATTERN`)
- Hold-to-use / tap-to-pin overlay (`st.overlay = "pattern"`).
- **Pads 1–16:** slot `at = (st.pattern_bank - 1) * 16 + pad`. Look up pattern `i` in `s.groups[s.group].patterns` where `p.slot == at`.
  - If `st.held_erase`: if `i`, `deckard.delete_pattern(s.group, i)`.
  - Else if `st.dup_active`: two-step source→dest `deckard.copy_pattern(s.group, from_slot, at)` (verified against `crates/doc/src/sounds.rs:240`: `copy_pattern` matches `p.slot == from` and `p.slot == to`, so 1-based slot numbers `at` are passed).
  - Else if `i`: `deckard.pick_pattern(i)`.
  - Else: `deckard.new_pattern(s.group, at)`.
- **Encoder:** adjusts pattern length (powers of 2 from ½ bar, or ±1 bar with `SHIFT`) via `deckard.pattern_length(ticks)`.
- **`LEFT` / `RIGHT`:** decrement/increment `st.pattern_bank` (min 1).
- **LEDs:** `LED_PATTERN` = `"on"`; occupied slots lit in `p.palette` (`"on"` for `i == s.pattern`, `"dim"` for others); empty slots off.

#### E. Events (`EVENTS`)
- Hold-to-use / tap-to-pin overlay (`st.overlay = "events"`).
- **Pads 1–16:**
  - In `pad` / `step` mode:
    - If `st.held_erase`: `deckard.erase_sound(pad)`.
    - Else: `deckard.events("select_sound", pad)`.
  - In `keyboard` / `chords` mode:
    - Compute pad pitch `60 + st.octave * 12 + (pad - 1)` (clamped `0..127`).
    - If `st.held_erase`: `deckard.events("erase_pitch", pitch)`.
    - Else: `deckard.events("select_pitch", pitch)`.
- **`LEFT` / `RIGHT`:** cycle `st.events_param` across `1..6`: `POS`, `PITCH`, `VEL`, `LEN`, `PROB`, `EVENT`.
- **Encoder turn:** edits selected notes along `st.events_param` (`SHIFT` = fine for POS/LEN).
- **Encoder push:** cycles `st.events_param` (or with `SHIFT`, toggles `select_all` / `select_none`).
- **LEDs:** `LED_EVENTS` = `"on"`; pads with notes in the pattern are lit in sound colour (`"on"` if all notes for that sound/pitch are selected or `ERASE` is held, `"dim"` otherwise); pads without notes off.

#### F. Variation (`VARIATION`)
- Toggle overlay (`st.overlay = "variation"`). Entering calls `deckard.groove_page(2)` (Sound ▸ Channel ▸ Groove, defaulting to Variation) and snaps `st.variation_knob` to the first populated knob in `s.control.knobs`.
- **`LEFT` / `RIGHT`:**
  - Without Shift: move `st.variation_knob` to previous/next non-false knob in `s.control.knobs` (`1..8`).
  - With Shift: switch Groove sub-page (`deckard.previous_page()` / `deckard.next_page()` between Swing ↔ Variation ↔ Generate) and reset `st.variation_knob` to first populated knob.
- **Encoder turn:** `deckard.step_knob(st.variation_knob, steps, shift)`.
- **Encoder push:** `deckard.groove_apply()` (triggers `ApplyVariation` on Variation page or `Generate` on Generate page) + brief OLED confirmation popup.
- **Pads:** Remain playable (base pad mode routing stays active so the user can audition the sound while varying).
- **LEDs:** `LED_VARIATION` = `"on"`; `LED_LEFT`/`LED_RIGHT` = `"dim"` when another knob/page exists.

#### G. Navigate (`SHIFT + VARIATION`)
- Toggle overlay (`st.overlay = "navigate"`). Uses Deckard's existing view, bank, octave, and page actions (no new desktop zoom/scroll plumbing in this milestone).
- **16-Pad Navigation Map** (4×4 grid, bottom-left = Pad 1, top-right = Pad 16):
  - **Row 4 (top, Pads 13–16) — Views & Follow:**
    - Pad 13: Toggle **Ideas / Song (Arranger) View** (`deckard.song_view(not s.song_view)`) — lit `"on"` when Song view active.
    - Pad 14: Toggle **Mixer View** (tracked toggle via `st.mixer_view`, calls `deckard.mixer_view(st.mixer_view)`).
    - Pad 15: Toggle **Follow** (`deckard.follow(not s.follow)`) — lit `"on"` when `s.follow`.
    - Pad 16: Toggle **Plug-ins / Channel** (`deckard.show_plugins(not s.control.plugins)`).
  - **Row 3 (Pads 9–12) — Focus Navigation:**
    - Pad 9 / 10: Previous / Next **Group** (`deckard.focus_group`).
    - Pad 11 / 12: Previous / Next **Sound** (`deckard.focus_sound`).
  - **Row 2 (Pads 5–8) — Scene & Pattern Navigation:**
    - Pad 5 / 6: Previous / Next **Scene** (`deckard.focus_scene`).
    - Pad 7 / 8: Previous / Next **Pattern** (`deckard.pick_pattern`).
  - **Row 1 (bottom, Pads 1–4) — Page & Octave Navigation:**
    - Pad 1 / 2: Previous / Next **Control Page** (`deckard.previous_page()` / `deckard.next_page()`).
    - Pad 3 / 4: **Octave Down / Up** (`st.octave - 1` / `+ 1`).
- **Encoder:** steps Scenes (or Sections when `s.song_view` is true) via `focus_scene` / `focus_section`.
- **`LEFT` / `RIGHT`:** `deckard.previous_page()` / `deckard.next_page()`.
- **LEDs:** `LED_VARIATION` = `"on"` (since Navigate shares the button); active toggle pads (Song, Mixer, Follow, Plugins) bright white, directional pads dim white.

#### H. Duplicate (`DUPLICATE`) & Double (`SHIFT + DUPLICATE`)
- **Double (`SHIFT + DUPLICATE` on down):**
  - Immediately calls `deckard.pattern_edit("double")` and shows brief OLED popup (`PATTERN DOUBLED`). Does not open the Duplicate overlay.
- **Duplicate (`DUPLICATE` without Shift):**
  - Orthogonal hold-to-use / tap-to-pin state (`st.dup_active`, `st.dup_pinned`) that composes cleanly with `GROUP`, `PATTERN`, and `SCENE` in any order (held or pinned).
  - **Two-step Source → Destination workflow** (matching `maschine_jam/main.lua`):
    - First pad tap selects the source (`st.dup = { kind, group, at }`).
    - Each subsequent tap on a different pad copies source → destination, updates `st.dup.at = dest` (allowing rapid chained copies), and sets a brief `st.dup_flash` highlight:
      - With `GROUP` held: `kind = "group"` → `deckard.copy_group(from, to)` (pads `1..#s.groups + 1`, capped at 16).
      - With `PATTERN` active: `kind = "pattern"` → `deckard.copy_pattern(s.group, from_slot, to_slot)`.
      - With `SCENE` active: `kind = "scene"` → `deckard.copy_scene(from, to)`.
      - Otherwise (Pad mode default): `kind = "sound"` → `deckard.copy_sound(from, to)`.
  - Releasing/exiting `DUPLICATE` clears `st.dup`.
- **LEDs:** `LED_DUPLICATE` = `"on"` when `st.dup_active`; selected source pad bright white; valid target pads dim in their colour.

### 5.6 Minimal Rust Additions (`crates/surface` & `apps/viewer`)

Three small, focused Rust changes (~35 lines total):
1. **`Action::GrooveApply` (`crates/surface/src/lib.rs`, `api.rs`, `apps/viewer/src/main.rs`):**
   - Exposes `deckard.groove_apply()`.
   - In `App::surface_act`: queries `layout::channel_page(self, &doc.borrow()).and_then(|(_, _, pg)| pg.button)` and calls `self.groove(b)` (triggers `ApplyVariation` on Variation page or `Generate` on Generate page).
2. **`Action::StepKnob { knob: usize, steps: i64, fine: bool }` (`crates/surface/src/lib.rs`, `api.rs`, `apps/viewer/src/main.rs`)** *(design call for Mikro's detent encoder)*:
   - Exposes `deckard.step_knob(knob, steps, fine)` for controllers with detent push-encoders (instead of continuous touch-knobs).
   - For discrete controls (`Edit::Toggle`, `Edit::Choice`, `Edit::Int`, `Edit::PluginChoice`, `Edit::MidiInputParam`), 1 click moves **1 exact step** immediately (avoiding the 3–5 click accumulation lag of continuous `Turn`).
   - For continuous `Edit::Param` controls, 1 click moves `±0.05` (5%) normally or `±0.01` (1%) when `fine = true` (`SHIFT`), snapping Groove whole-number percentages cleanly.
3. **Browser View Refresh for Mikro (`apps/viewer/src/main.rs:5437`):**
   - Extend the `v.browser` population guard from `self.jam_device.is_some() && self.browser.open` to `(self.jam_device.is_some() || self.mikro_device.is_some()) && self.browser.open` so Mikro receives live library results whenever `BROWSE` is toggled open.

### 5.7 OLED 128×32 Screen Layouts (`screen.lua`)

Top status bar (rows 0–9): left = active mode/overlay title, right = tempo or compact state indicator (`FV`, `16V`, bank `#`, etc.).
Content area (rows 11–31):
- **Popup overlay (1.5s timeout):** Framed centered box for recent parameter edits (`TEMPO`, `VOLUME`, `SWING`, `FIXED VEL`, `PATTERN LEN`, `DOUBLED`, `APPLIED`, `LOADED`).
- **`BROWSE`:** Status `BROWSE` | `<KIND>` (or `FAV`); Row 13 = active filter field label + chosen value (e.g. `> TYPE: Kicks` or `> RESULTS (42)`); Row 23 = focused result name (truncated to 20 chars) + `*` if favorite.
- **`SCENE`:** Status `SCENE` | `BNK <n>`; Row 13 = `SCN <n>: <name>`; Row 23 = `<count> SCENES` + `PIN` if pinned.
- **`PATTERN`:** Status `PATTERN` | `BNK <n>`; Row 13 = `PTN <n>: <name>`; Row 23 = `LEN: <bars>B` + `PIN` if pinned.
- **`EVENTS`:** Status `EVENTS` | `<param>`; Row 13 = `<selected_count> SEL / <total>`; Row 23 = current param name & value (e.g. `VEL: 100` or `VEL: *` or `-`).
- **`VARIATION`:** Status `<PAGE_NAME>` (VARIATION / GENERATE / SWING) | `PUSH:GO`; Row 13 = knob name (e.g. `VEL AMOUNT`); Row 23 = knob value text (e.g. `25 %`) + progress bar.
- **`NAVIGATE`:** Status `NAVIGATE` | `SONG`/`IDEAS`; Row 13 = `GRP <g> SND <s>`; Row 23 = `SCN <sc> PTN <p> OCT <o>`.
- **`DUPLICATE`:** Status `DUPLICATE` | `<KIND>`; Row 13 = `SRC: <n>` (or `TAP SOURCE`); Row 23 = `TAP DEST TO COPY`.
- **Base modes (`PAD`, `16 VEL`, `KEYBOARD`, `CHORDS`, `STEP`):** Preserves current clean layouts and adds `FV` / `16V` badge when active.

### 5.8 Testing Strategy

All tests remain 100% hardware-free:
1. **Surface unit tests (`crates/surface/src/mikro_tests.rs`):**
   - Module loading & zero Lua errors on open/close.
   - `FIXED_VEL` toggle, hold + encoder velocity adjust, `SHIFT + FIXED_VEL` 16 Velocities pad map (`pad_velocities` monotonically increasing 8..127, all pads target focused sound, pressing pad doesn't change sound).
   - `BROWSE` toggle (`Action::Library`), encoder scrolling + prehear, encoder push load, `LEFT`/`RIGHT` field switching, `STAR` & `SHIFT + STAR` favorites.
   - `SCENE` hold-to-use vs tap-to-pin, pad focus/create, `ERASE` delete, `LEFT`/`RIGHT` bank switch, silent `pad_map`.
   - `PATTERN` hold-to-use vs tap-to-pin, pad pick/create, encoder length change, `ERASE` delete, silent `pad_map`.
   - `EVENTS` pad selection, `LEFT`/`RIGHT` param switch, encoder edit (`nudge`, `velocity`, etc.), `SHIFT` fine edit, `ERASE` clear.
   - `VARIATION` toggle (`GroovePage`), `LEFT`/`RIGHT` knob selection, encoder turn (`Turn`), encoder push (`GrooveApply`), pads remain playable.
   - `NAVIGATE` (`SHIFT + VARIATION`) toggle, pad actions (`SongView`, `MixerView`, `Follow`, focus/page/octave), silent `pad_map`.
   - `DUPLICATE` two-step source→dest copy for Sound/Group/Pattern/Scene, and `SHIFT + DUPLICATE` (`PatternEdit("double")`).
   - Encoder priority: held parameter button overrides overlay, overlay overrides Browse, releasing returns cleanly to Browse.
2. **Viewer integration tests (`apps/viewer/src/mikro_tests.rs`):**
   - End-to-end `mikro_events` tests verifying `FixedVelocity` & `16 Velocities` affect `mikro_io::hit()` velocity output.
   - End-to-end `SHIFT + DUPLICATE` doubles a real pattern's length and notes in `App`.
   - End-to-end `VARIATION` + `BUTTON_ENCODER_PRESS` invokes `Action::GrooveApply` and varies real notes in `App`.
   - End-to-end `BROWSE` toggles `app.browser.open` and `SCENE` / `PATTERN` create and switch real scenes/patterns in `App`.

---

## 6. Left to the Builder

- Exact pixel coordinates and string truncation helpers inside `screen.lua` (as long as everything fits cleanly in 128×32).
- Exact helper function names and internal Lua table layout inside `browse.lua` and `overlays.lua`.
- Whether `DUPLICATE` flash uses a 0.35s timer matching `maschine_jam/main.lua` or simple bright highlight.
