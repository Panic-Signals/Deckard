# Pad view and sound audition in the pattern editor

## Intent

Maschine's pattern editor has two buttons under the group name: a speaker (Audition)
and a pad grid (Pad View). DECKARD's window has neither. This adds both, behaving as
Maschine's do, so a Maschine user finds base key, choke groups, link groups and the
pads' focus mode where they expect them.

Reference: Maschine 3 Software Manual, "The Pad view", "Auditioning Sounds",
"Adjusting the Sound trigger and playback", "Auditioning notes"; sizes and colours in
`docs/ui-layout.md` §6.

## Goals

- **Audition button** (speaker), in the 24-high strip under the group name.
  - On: focusing a sound by clicking it (sound list or pad view) plays it at its base
    key; selecting or creating a note in the event area plays it.
  - Off: neither plays. Pressing a sound's number in the list no longer plays it either.
  - On by default, so today's behaviour (notes play when clicked) is unchanged until
    it is turned off. Kept with the app's settings, not the project.
- **Pad View button**, beside it: swaps the sound list for the pad view. Shown in the
  pattern editor and in the Sampling view (both draw the sound list).
- **Pad grid**: 4×4, pad 1 bottom left, 2px spacing, 1px margin.
  - Pad colour: the sound's colour at 50%; full colour when focused or selected; the
    muted colour when muted; empty slots off. A pad lights while its sound plays, as
    its row does.
  - Click focuses; shift-click and cmd-click multi-select, as in the list.
  - Right-click opens the sound's context menu (the list's).
  - Dropping a sound or sample from the browser onto a pad loads it there, as on a row.
- **Settings under the grid**, for the selected sound(s), font 11:
  - Key: base key, drag or double-click to type (C-2…G8).
  - Choke: group (None, 1–8) and mode (Send, Receive).
  - Link: group (None, 1–8) and mode (Send, Receive).
  - On Focus: On Trigger, Pinned.
  - With several sounds selected a change applies to all of them in one undo step, and
    a value they don't share shows MULTI. Dragging MULTI on Key transposes them all
    and shows +/-n while dragging.
- **On Focus** is one value for the app, shared with the controllers: the MK3's PAD
  MODE Focus knob and the window show and set the same thing. On Trigger: a pad hit
  focuses its sound. Pinned: focus stays where it is.

## Non-goals

- Changing how choke and link groups play: the engine (`crates/engine/src/pads.rs`)
  already does it.
- Keyboard-mode or chord views of the pads.
- Moving sounds by dragging (rows or pads). DECKARD can't move a sound at all today:
  there is no row drag and no document operation for it. It needs one that carries a
  sound's notes, modulation and settings with it, so it is its own design and plan.

## Anti-goals

- Maschine refuses to reorder sounds while Audition is on. DECKARD won't copy that:
  when moving sounds is built, it works whether the speaker is on or off (decided
  with Josh, 2026-12-02). Nothing here may make Audition block a drag.

## Approaches

1. **A pad view file of its own, drawn in place of the list (chosen).** A new
   `apps/viewer/src/layout/pad_view.rs` draws the title buttons, the grid and the
   settings, and returns the same `Act`s the list already sends (`FocusSound`,
   `SetParam`, the move and context-menu acts). `group_panel` calls it once where it
   draws the list today. Reuses selection, undo and menus as they are.
2. **Extend the sound list code in `layout.rs`.** Less plumbing, but `layout.rs` is
   over its size cap and AGENTS.md rules it out.
3. **A floating Pad view window.** Easier to lay out, but it isn't where Maschine
   puts it, and the request is to match Maschine.

## Decided

- Audition defaults to on (my call: keeps current behaviour).
- On Focus isn't in the manual's Pad view text; it follows the controller's Focus
  setting (my call, from the user's description of Maschine).
- State is three switches in the app's `Settings` (`audition`, `pad_view`,
  `focus_pinned`), saved with it, as `focus_follows` is. The controller scripts read
  `focus_pinned` from the surface view and set it through `deckard.focus_pinned(on)`,
  in place of `pads.focus_pinned` in Lua.

## Left to the builder

- The icons (drawn like the strip's existing ones).
- How the settings rows lay out in the column's width.

## Testing

- Tests in `apps/viewer/src/pad_view_tests.rs`: the buttons toggle; audition off
  silences sound focus and note clicks; pad clicks focus and multi-select; a setting
  writes to every selected sound in one undo step; MULTI shows for mixed values; On Focus set in the window is what the
  controller page shows, and the reverse.
- Docs: `docs/FEATURES.md` and `docs/PARITY.md` updated.
