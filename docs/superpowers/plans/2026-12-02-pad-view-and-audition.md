# Pad View and Sound Audition Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Add Maschine's Audition (speaker) and Pad View buttons under the group name in the pattern editor, with the pad grid and its Key, Choke, Link and On Focus settings.

**Architecture:** Three switches in the app's `Settings` (`audition`, `pad_view`, `focus_pinned`). A new `layout/pad_view.rs` draws the title buttons, the 4×4 grid and the settings, and sends acts the app already understands plus one new `Act::Pad`. `focus_pinned` reaches the controller scripts through the surface `View` and a new `Action::FocusPinned`, replacing the Lua-only `pads.focus_pinned`. Choke, link and base-key playback are untouched: the engine does them already.

**Tech Stack:** Rust, egui, egui_kittest (UI tests), mlua (controller scripts). Run everything through mise: `mise run test`, `mise run lint`.

**Spec:** `docs/superpowers/specs/2026-12-02-pad-view-and-audition-design.md`

## Global Constraints

- `apps/viewer/src/main.rs` has about 65 lines of room and `apps/viewer/src/layout.rs` about 260 (`scripts/file-size-limits.txt`). Never raise a limit. Each addition to either file is the single line this plan names; everything else goes in the new files.
- No tests inline in `main.rs`, `layout.rs` or a crate's `lib.rs`. App tests go in `apps/viewer/src/pad_view_tests.rs`.
- Don't move or reformat code you aren't changing.
- Audition must never block a drag (spec, Anti-goals).
- Moving sounds by dragging is out of scope (spec, Non-goals).
- The NI-script emulation in `crates/lua-host` (`FocusSoundOnPadEvent`) is not touched.
- Lists, exactly: groups `None, 1, 2, 3, 4, 5, 6, 7, 8` (values 0–8); modes `Send, Receive` (0, 1); focus `On Trigger, Pinned`; key 0–127 shown as a note name with C3 = 60.
- Sizes from `docs/ui-layout.md` §6: button strip 24 high starting 32 below the column's top; grid 4×4, 2px spacing, 1px margin; settings text font 11, labels `white(142)`, values `white(245)`.
- Commit after each task, on a branch (`pad-view`), not on `main`.

## Review Focus

1. A group with fewer than 16 sounds, or none: empty pads draw off, clicking one does nothing, no panic.
2. A project with no document open (`app.doc == None`): the buttons still toggle and nothing panics.
3. Audition off must not silence the piano roll's keyboard keys (`layout.rs:6962`): they are an instrument, not a preview.
4. A settings file written before this change: `audition` reads as on, `pad_view` and `focus_pinned` as off.
5. Several sounds selected, Key dragged past the range: each sound clamps to 0–127 on its own and it is still one undo step.

Each has a test in the task that owns it (marked **RF1–RF5**).

## File Structure

| File | Responsibility |
|---|---|
| `apps/viewer/src/settings.rs` (modify) | the three switches, parsed and saved |
| `apps/viewer/src/pad_view.rs` (create) | `PadAct`, `impl App { pad_act, pad_setting_shown }`: what the buttons and settings do |
| `apps/viewer/src/layout/pad_view.rs` (create) | drawing: title buttons, pad grid, settings rows, the audition press |
| `apps/viewer/src/pad_view_tests.rs` (create) | all app-side tests |
| `apps/viewer/src/layout.rs` (modify) | `mod pad_view;`, `Act::Pad`, its `apply_acts` arm, four call sites in `group_panel` |
| `apps/viewer/src/main.rs` (modify) | two `mod` lines, one `surface_view` field, one `surface_act` arm |
| `crates/surface/src/lib.rs`, `api.rs` (modify) | `View::focus_pinned`, `Action::FocusPinned`, `deckard.focus_pinned(on)` |
| `crates/surface/lua/{global.lua,lib/pads.lua,pages/pad_mode.lua}` (modify) | read and set the shared value |
| `docs/FEATURES.md`, `docs/PARITY.md`, `docs/controller-api.md` (modify) | document it |

---

### Task 1: The three switches in Settings

**Files:**
- Modify: `apps/viewer/src/settings.rs` (struct near line 152, `Default` near 454, `parse` near 657, `to_text` near 947, tests module near 1705)

**Interfaces:**
- Produces: `Settings::audition: bool` (default `true`), `Settings::pad_view: bool` (default `false`), `Settings::focus_pinned: bool` (default `false`). File keys `audition`, `pad_view`, `focus_pinned`.

- [ ] **Step 1: Write the failing test** beside `the_focus_follows_unless_switched_off`:

```rust
/// **RF4**
#[test]
fn audition_is_on_and_the_pad_view_and_pinned_focus_off_unless_set() {
    let mut s = Settings::default();
    assert!(s.audition && !s.pad_view && !s.focus_pinned);
    let old = Settings::parse("");
    assert!(old.audition && !old.pad_view && !old.focus_pinned, "a settings file from before");
    (s.audition, s.pad_view, s.focus_pinned) = (false, true, true);
    let back = Settings::parse(&s.to_text());
    assert!(!back.audition && back.pad_view && back.focus_pinned);
}
```

- [ ] **Step 2: Run** `mise run test -- -p deckard-viewer audition_is_on` (check `mise.toml` for how the task passes arguments). Expected: FAIL, no field `audition`.
- [ ] **Step 3: Add the fields**, following `focus_follows` line for line. `audition` parses as `v != "false"`; the other two as `v == "true"`.
- [ ] **Step 4: Run the test.** Expected: PASS.
- [ ] **Step 5: Commit** `feat: settings for audition, pad view and pinned focus`.

---

### Task 2: On Focus shared with the controllers

**Files:**
- Modify: `crates/surface/src/lib.rs` (`View` near line 66, `Action` near 895), `crates/surface/src/api.rs` (lines near 331, 1416, 2012, 2077)
- Modify: `crates/surface/lua/global.lua:311`, `crates/surface/lua/lib/pads.lua:16-18`, `crates/surface/lua/pages/pad_mode.lua:76,148`
- Modify: `apps/viewer/src/main.rs` (`surface_view` near 6907, `surface_act` near 7604, `mod` lines near 172)
- Create: `apps/viewer/src/pad_view.rs`, `apps/viewer/src/pad_view_tests.rs`
- Modify: `docs/controller-api.md`

**Interfaces:**
- Consumes: `Settings::focus_pinned` (Task 1).
- Produces:
  - `deckard_surface::View::focus_pinned: bool`; in Lua, `deckard.state().focus_pinned`.
  - `deckard_surface::Action::FocusPinned(bool)`; in Lua, `deckard.focus_pinned(on)`.
  - `apps/viewer/src/pad_view.rs`:
    ```rust
    #[derive(Debug, Clone, Copy, PartialEq)]
    pub(crate) enum PadAct { Audition(bool), Open(bool), FocusPinned(bool), Setting(&'static str, i64), KeyBy(i64) }
    impl App { pub(crate) fn pad_act(&mut self, a: PadAct) }
    ```
    This task implements `Audition`, `Open` and `FocusPinned` (set the switch, then `self.settings.save()` unless `cfg!(test)`); Task 4 implements the other two (leave them as an empty arm with a comment naming Task 4).

- [ ] **Step 1: Write the failing tests** in `apps/viewer/src/pad_view_tests.rs` (build an `App` the way `apps/viewer/src/jam_tests.rs` does near line 377):

```rust
#[test]
fn pinned_focus_is_one_value_for_the_window_and_the_controllers() {
    let mut app = app();
    assert!(!app.surface_view().focus_pinned, "On Trigger by default");
    app.pad_act(PadAct::FocusPinned(true));
    assert!(app.surface_view().focus_pinned, "the window's choice reaches the controller");
    app.surface_act(deckard_surface::Action::FocusPinned(false));
    assert!(!app.settings.focus_pinned, "the controller's knob reaches the window");
}
```

  And in `crates/surface/src/tests.rs`' style (a topic file if the crate has one; read how `keep_focus` is tested in `crates/surface/src/jam_tests.rs:1075`): with `v.focus_pinned = true`, a pad hit on a sound other than the focused one sends no `Action::FocusSound`; with it `false`, it does. Turning PAD MODE page 2's knob 4 right sends `Action::FocusPinned(true)`, left `FocusPinned(false)`, and the page shows `Pinned` when `v.focus_pinned`.

- [ ] **Step 2: Run** `mise run test`. Expected: FAIL to compile (`focus_pinned`, `PadAct`).
- [ ] **Step 3: Surface crate.** Add the `View` field beside `keep_focus` and carry it through `api.rs` exactly where `keep_focus` appears (state table, the destructure, the equality check). Add `Action::FocusPinned(bool)` and `request!("focus_pinned", (on: bool) => Action::FocusPinned(on));`.
- [ ] **Step 4: Lua.** `global.lua:311` tests `not s.focus_pinned`; `pad_mode.lua:76` calls `deckard.focus_pinned(steps > 0)`; `pad_mode.lua:148` reads `deckard.state().focus_pinned`; delete the `focus_pinned` field and its comment from `lib/pads.lua`. Grep `focus_pinned` across `crates/surface/lua` afterwards: no `pads.focus_pinned` may remain.
- [ ] **Step 5: App.** Create `pad_view.rs` with `PadAct` and `pad_act`. In `main.rs` add only: `mod pad_view;`, `#[cfg(test)] mod pad_view_tests;`, `focus_pinned: self.settings.focus_pinned,` in `surface_view`, and `A::FocusPinned(on) => self.pad_act(pad_view::PadAct::FocusPinned(on)),` in `surface_act`.
- [ ] **Step 6: Run** `mise run test`. Expected: PASS, including the existing `crates/lua-host` Focus test (untouched).
- [ ] **Step 7: Document** `focus_pinned` in `docs/controller-api.md`: the state field in the table near line 203 and `deckard.focus_pinned(on)` in the table near line 304.
- [ ] **Step 8: Commit** `feat: the pads' focus mode is the app's, shared with the controllers`.

---

### Task 3: The Audition button

**Files:**
- Create: `apps/viewer/src/layout/pad_view.rs`
- Modify: `apps/viewer/src/layout.rs` (`mod` list near line 25; `Act` enum near 920; `apply_acts` near 1444; `group_panel`: the title near 6343, the number press at 6926-6930, the note preview at 7320-7326, the Sampling list near 6305-6337)
- Test: `apps/viewer/src/pad_view_tests.rs`

**Interfaces:**
- Consumes: `PadAct`, `App::pad_act` (Task 2); `Settings::audition`, `Settings::pad_view` (Task 1).
- Produces, in `layout/pad_view.rs`:
  ```rust
  /// The speaker and Pad View buttons in the 24-high strip under the group name.
  pub(super) fn title_buttons(ui: &mut Ui, app: &App, col: Rect, acts: &mut Vec<Act>)
  /// With Audition on: pressing `rect` plays `sound` at its base key while held.
  pub(super) fn audition_press(ui: &Ui, app: &App, p: &Project, rect: Rect, sound: usize, acts: &mut Vec<Act>)
  ```
  and in `layout.rs`: `Act::Pad(crate::pad_view::PadAct)` with the arm `Act::Pad(a) => app.pad_act(a),`.
- `title_buttons` draws two 24×24 buttons at `col.left() + 4` and `+ 28`, `col.top() + 32`, lit when on, with hover text `Audition: play a sound when you click it, and notes as you select them` and `Pad View`. It registers their rects with `note_rect(ui, "audition button", ..)` and `note_rect(ui, "pad view button", ..)` so tests can click them. Icons are drawn with the painter like `grid_icon` (`layout.rs:3123`): a speaker, and a 3×3 block of squares. Clicks push `Act::Pad(PadAct::Audition(!on))` and `Act::Pad(PadAct::Open(!on))`.
- `audition_press` does nothing when `!app.settings.audition`. Otherwise, on `primary_pressed` with the press origin inside `rect` (the test `layout.rs:6928` uses), it pushes `Act::HoldPitch(app.group, sound, base_key)` where `base_key` is `p.groups[app.group].sounds[sound].channel.base_key`. It only reads the pointer: it adds no widget, so it can't take a drag from anything.

- [ ] **Step 1: Write the failing tests** (kittest harness as in `apps/viewer/src/tests/mod.rs`; find rects through the `note_rect` names the way existing tests there do):

```rust
#[test]
fn the_speaker_button_switches_audition() { /* click "audition button": settings.audition false; click again: true */ }

#[test]
fn a_sound_plays_when_clicked_only_with_audition_on() {
    // audition on: press sound row 2's name (not its number) -> acts hold (group, 1, base_key of sound 2)
    // audition off: the same press, and a press on the number, hold nothing
}

#[test]
fn a_note_previews_only_with_audition_on() { /* press a note in the grid: held with audition on, not with it off */ }

/// **RF3**
#[test]
fn the_piano_rolls_keys_play_with_audition_off() { /* piano roll on, audition off: pressing a key still holds its pitch */ }

/// **RF2**
#[test]
fn the_buttons_work_with_no_project() { /* app.doc = None: both buttons toggle, no panic */ }
```

  "Holds" is asserted on `app.held` (`main.rs`, the field `hold_pitch` sets; read `hold_pitch` at `main.rs:8478` for its shape and how other tests assert it).

- [ ] **Step 2: Run them.** Expected: FAIL (no buttons; the name press holds nothing).
- [ ] **Step 3: Implement** `layout/pad_view.rs` and wire it. In `layout.rs`: `mod pad_view;`; the `Act` variant and arm; `pad_view::title_buttons(ui, app, col, acts);` after each of the two group-name `label(...)` calls in `group_panel`; replace the number-press block at 6926-6930 with `pad_view::audition_press(ui, app, p, rr.intersect(list), r, acts);` (the whole row now plays, at the base key, not `app.scale.0`); add the same call in the Sampling list's loop; and add `&& app.settings.audition` to the note preview's condition at 7321. Leave `layout.rs:6962` alone.
- [ ] **Step 4: Run** `mise run test`. Expected: PASS. If an existing test relied on the number press playing `app.scale.0`, update it to the base key and say so in the commit.
- [ ] **Step 5: Commit** `feat: the pattern editor's Audition button`.

---

### Task 4: The Pad view

**Files:**
- Modify: `apps/viewer/src/layout/pad_view.rs`, `apps/viewer/src/pad_view.rs`
- Modify: `apps/viewer/src/layout.rs` (`group_panel`: where each of the two sound lists is drawn)
- Test: `apps/viewer/src/pad_view_tests.rs`

**Interfaces:**
- Consumes: everything above; from `layout.rs` (visible to a child module through `super::`): `sound_color`, `sound_menu`, `DROP_ROWS`, `note_rect`, `label`, `combo`, `white`, `Act::{ClickSound, FocusSelectedSound, KeyFocus, HoldPitch}`; `App::{is_sound_selected, selected_sounds_for, lit}`.
- Produces:
  ```rust
  // layout/pad_view.rs
  /// The pad grid and the selected sounds' settings, in place of the sound list.
  pub(super) fn panel(ui: &mut Ui, app: &App, p: &Project, rect: Rect, acts: &mut Vec<Act>)
  // pad_view.rs
  impl App {
      /// A setting of the selected sounds: `Some(v)` when they share it, `None` when they differ (MULTI).
      pub(crate) fn pad_setting_shown(&self, field: &str) -> Option<i64>
  }
  ```
  `field` is one of `base_key`, `choke_group`, `choke_mode`, `link_group`, `link_mode`. The selected sounds are `selected_sounds_for(group, sound, count)` or, when that is `None`, the focused sound alone.
- `PadAct::Setting(field, v)` calls `self.surface_act(deckard_surface::Action::SoundSetting(field, v))`: that arm (`main.rs:7855`) already writes every selected sound in one undo step.
- `PadAct::KeyBy(delta)` adds `delta` to each selected sound's `base_key`, each clamped to 0–127, with one `doc.set_many("Base Key", &edits)`.

**Layout of `panel`** (`rect` is the list's rect):
- Grid: a square `rect.width()` wide at the top. Pad `i` (0-based) sits in column `i % 4`, row `3 - i / 4` (pad 1 bottom left, 13 top left), 2px between pads, 1px margin. Each pad registers `note_rect(ui, &format!("pad {}", i + 1), r)`.
- Pad fill: the muted colour `group_row` uses (`layout.rs:3709`) when muted; `sound_color` at full when `is_sound_selected` or `app.lit.contains(&(group, i))`; `sound_color(..).gamma_multiply(0.5)` otherwise; `white(12)` for a slot with no name and no instrument or past the group's sounds. The pad number in font 11 at the bottom left.
- Pad input, for `i < group.sounds.len()` only: push the drop rect to `DROP_ROWS` and draw the drop highlight as `row_input` does (`layout.rs:3806-3817`); click pushes `Act::KeyFocus(KeyFocus::Sounds)` and `Act::ClickSound { sound: i, shift, toggle }`; right-click pushes `Act::FocusSelectedSound(i)` and opens `sound_menu`; then `audition_press(ui, app, p, r, i, acts)`. No mute box and no rename on double-click.
- Settings under the grid, four rows 20 high, label at the left:

  | Row | Label | Values |
  |---|---|---|
  | 1 | `Key` | note name, or `MULTI` |
  | 2 | `Choke` | group, then mode |
  | 3 | `Link` | group, then mode |
  | 4 | `On Focus` | `On Trigger` / `Pinned` |

  Group, mode and focus values are `combo(..)` menus over the lists in Global Constraints, showing `MULTI` when `pad_setting_shown` is `None`; picking sends `PadAct::Setting(field, index)` or `PadAct::FocusPinned(index == 1)`. Key is an `egui::DragValue`-style field: dragging vertically or double-clicking to type, sending `PadAct::Setting("base_key", v)`; while it shows `MULTI`, a drag sends `PadAct::KeyBy(steps)` and the field shows `+n` / `-n` for the drag so far. Note names: C3 = 60 (reuse the name function `arp_ui.rs:51` or `layout.rs` already has; don't write a third).

- [ ] **Step 1: Write the failing tests:**

```rust
#[test]
fn the_pad_view_button_swaps_the_list_for_the_pads() { /* click "pad view button": settings.pad_view; rect "pad 1" exists and is below-left of "pad 16" */ }

#[test]
fn clicking_pads_focuses_and_multi_selects() {
    // click "pad 3": app.sound == 2. shift-click "pad 5": selected_sounds_for(0, 2, 16) == Some(vec![2, 3, 4])
}

#[test]
fn a_setting_goes_to_every_selected_sound_in_one_undo_step() {
    // select sounds 1-3; pad_act(Setting("choke_group", 4)) -> all three have choke_group 4; one undo -> all three 0
}

#[test]
fn settings_the_selection_doesnt_share_show_multi() {
    // sound 1 choke_group 2, sound 2 choke_group 0, both selected: pad_setting_shown("choke_group") == None;
    // pad_setting_shown("link_group") == Some(0); with one sound focused: Some(2)
}

/// **RF5**
#[test]
fn transposing_several_keys_clamps_each_and_undoes_at_once() {
    // base keys 60 and 126 selected; pad_act(KeyBy(5)) -> 65 and 127; one undo -> 60 and 126
}

/// **RF1**
#[test]
fn empty_pads_do_nothing() { /* a group with 4 sounds, then with none: draw the pad view, click "pad 9": focus unchanged, no panic */ }

#[test]
fn a_pad_plays_its_sound_with_audition_on_and_a_right_click_opens_the_sounds_menu() { /* press "pad 2": held (group, 1, base key); right-click: a menu with "Rename" */ }

#[test]
fn on_focus_in_the_pad_view_is_the_controllers() { /* pad_act(FocusPinned(true)); surface_view().focus_pinned */ }
```

- [ ] **Step 2: Run them.** Expected: FAIL.
- [ ] **Step 3: Implement** `pad_setting_shown`, the two remaining `pad_act` arms, and `panel`. In `group_panel`, at each of the two places the list's rows are drawn (the Sampling branch near 6307 and the main list near 6906), draw `pad_view::panel(ui, app, p, list, acts)` instead of the rows when `app.settings.pad_view`. Keep each to an `if` around the existing loop; don't re-indent more than the loop itself, and don't touch the drum grid's rows.
- [ ] **Step 4: Run** `mise run test`. Expected: PASS.
- [ ] **Step 5: Look at it.** `mise run build`, run the app, open a kit, and check against `docs/ui-layout.md` §6: pad colours, the focused pad, MULTI, the menus. Fix what looks wrong.
- [ ] **Step 6: Commit** `feat: the Pad view, with Key, Choke, Link and On Focus`.

---

### Task 5: Docs and the gate

**Files:**
- Modify: `docs/FEATURES.md`, `docs/PARITY.md`

- [ ] **Step 1:** Add Audition and the Pad view to `docs/FEATURES.md` where the pattern editor is described. In `docs/PARITY.md` line 77, note what is now done and what still isn't (moving sounds by dragging; the `StateHelper.getIs*MultiSelection` stubs are a `lua-host` matter and stay listed).
- [ ] **Step 2: Run** `mise run lint` and `mise run test`. Expected: both pass, including the file-size check. If a file is over its limit, move code out of it; don't raise the limit.
- [ ] **Step 3: Commit** `docs: Audition and the Pad view`.
