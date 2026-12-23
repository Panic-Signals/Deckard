# Renaming on the controller

## Why

On the Maschine+ (or the MK3 without the window) there's no way to rename a pattern,
scene, group or sound: it needs the software. The user wants the hardware to do it the
way Maschine does, with SHIFT showing RENAME and the name typed on the keyboard page
DECKARD already has (Wi-Fi and SSH passwords, project names).

## What NI does

The Maschine+ manual documents, in Pad mode, SHIFT + display button 2 (RENAME) for the
focused group and SHIFT + display button 5 (RENAME) for the focused sound, then the
4-D encoder and ENTER on button 8. It documents nothing for patterns or scenes on the
hardware.

## Design (approved)

- **Pattern page** (PATTERN held or pinned): with SHIFT, display button 2 shows RENAME
  and renames the focused pattern.
- **Scene page** (SCENE held or pinned): the same for the focused scene.
- **Pad mode**: SHIFT + display 2 renames the focused group, SHIFT + display 5 the
  focused sound, as the Maschine+ manual says. SHIFT + 3/4 still move the group.
- Each opens `pages/name.lua`'s `name.text` with the current name; 8 SAVE, 7 CANCEL.
  An empty name isn't saved.
- After SAVE or CANCEL: back to the page it was opened from; from a held page that
  isn't pinned, the page under it (the button was let go while typing).
- New Lua call `deckard.rename(what, name)`, `what` one of pattern, scene, group,
  sound (as `set_color`). The name rides in the layer's shared state and
  `Action::Rename(ColorOf)` tells the app, as `channel_name` does; the app renames the
  focused one through the same undoable rename the window uses.

## Approaches considered

- Each page's own SHIFT layer (chosen): matches the Maschine+ for groups and sounds,
  and the request for patterns and scenes; no new buttons.
- A RENAME tab on the File page: one place, but far from what's being renamed and not
  how Maschine does it.

## Left to the builder

Labels and LEDs on the SHIFT layer; where the code goes (the app's handler in its own
file, main.rs being near its size limit).
