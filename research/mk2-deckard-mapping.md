# Maschine Mikro MK2 -> Deckard mapping (draft)

Based on MK2 Getting Started manual (`research/MASCHINE_MIKRO_MK2_2.7.6_Getting_Started_English.txt`) and existing Mikro MK3 integration. **Draft: validate on hardware.**

## Goal

Make MK2 feel natural to Maschine users while fitting Deckard's model (Groups/Sounds/Patterns/Scenes/Transport/Browser/Plugins/Sampling). Reuse Mikro MK3 concepts where they match; adapt where MK2 hardware differs.

## MK2 controls (manual) -> Deckard action

| MK2 control | Manual behavior | Deckard mapping (proposed) |
|---|---|---|
| Pads 1-16 | Play sounds in Group; in Keyboard mode play chromatic pitches; 16 Velocities / Fixed Vel; select groups in Group mode; navigate/select in other modes | Same as Mikro MK3: pad notes from PadMap; mode overlays for scene/pattern/group/step/etc. |
| SHIFT | Secondary functions | `SHIFT` modifier (held state). |
| CONTROL | Return to Control mode; pin mode (mode + CONTROL) | Control/default mode; use for mode pinning like MK3 overlay pin behavior where sensible. |
| F1/F2/F3 | Contextual display buttons; SHIFT+F1 MIDI mode, SHIFT+F2 Instance mode | Map to display soft buttons / page tabs. MIDI/Instance mode: likely not needed in Deckard (or map to settings/debug). |
| Main encoder turn | Adjust selected field/value; browse lists; in control mode with SHIFT can record automation while pattern plays | Encoder turn -> parameter/value/nav. SHIFT+turn automation record only if supported safely. |
| Encoder push | Load selected browser entry / confirm | Push to select/load/confirm. |
| NAV | With arrows navigate parameter pages; hold in Control mode + F2/F3 + pads for property/plug-in slots | Page navigation / parameter page select; map to plugin/channel navigation. |
| Arrow Left/Right | Navigate left/right in display; with NAV previous/next page | UI left/right / page prev-next. |
| MAIN | Main mode: volume/swing/tempo (F1/F2/F3), tune when pad/group held | Mode for volume/swing/tempo/tune. |
| GROUP | Hold + pads 9-16 select group; SHIFT+GROUP step mode; with MUTE/SOLO mute/solo groups | Group select overlay; SHIFT+GROUP -> step mode. |
| BROWSE | Browser; SHIFT+BROWSE plug-in menu | Browser toggle / plugin loader. |
| SAMPLING | Sample editor; SHIFT+SAMPLING save project | Sampling page; SHIFT+SAMPLING save (confirm UX). |
| NOTE REPEAT | Hold + pad repeats at selected rate; F1-F3 rate select; tap NOTE REPEAT while holding SHIFT sets tempo (tap tempo) | Note repeat overlay/rate; SHIFT tap = tap tempo. |
| RESTART | Restart from beginning of loop range | Restart/loop restart. |
| Step Backward | Skip back bar; SHIFT+Step Backward step backward | Transport bar/step back. |
| Step Forward | Skip forward bar; SHIFT+Step Forward step forward | Transport bar/step forward. |
| GRID | Grid mode (step grid/pattern length/scene transition resolution); SHIFT+GRID recording settings; SHIFT+PLAY metronome related? (manual: metronome via SHIFT+PLAY) | Grid/quantize settings mode. SHIFT+GRID -> recording/count-in/metronome settings if mapped. |
| PLAY | Play/stop; SHIFT+PLAY metronome on/off | Play/stop; SHIFT play toggles metronome. |
| REC | Record on/off; hold for pattern preset; SHIFT+REC count-in record | Record; SHIFT+REC count-in. |
| ERASE | Hold + pads erase events; ERASE+SELECT+pad erase all events for pad/pitch | Erase mode. |
| SCENE | Scene/Section mode; SHIFT+SCENE toggles Ideas/Arranger view | Scene mode; SHIFT+SCENE toggles song/ideas/arranger view. |
| PATTERN | Pattern mode | Pattern mode. |
| PAD MODE | Pad mode selection (keyboard/16 vel/fixed vel etc.); SHIFT+PAD MODE keyboard toggle | Pad mode overlay. |
| VIEW | View mode for software navigation (scene/pattern/mix/browser/control lane/zoom/scroll via pads) | View/navigation overlay; map pads to useful Deckard view actions. |
| DUPLICATE | Duplicate mode for sound/pattern/group/scene | Duplicate mode. |
| SELECT | Select mode; SHIFT+SELECT+pad selects events; ERASE+SELECT+pad erases events | Select/focus mode. |
| SOLO | Solo sounds/groups | Solo mode. |
| MUTE | Mute sounds/groups | Mute mode. |

## SHIFT+pad shortcuts (manual mentions)

| Shortcut | Manual meaning | Deckard mapping |
|---|---|---|
| SHIFT+pad 1 | Undo | Undo |
| SHIFT+pad 2 | Redo | Redo |
| SHIFT+pad 5 | Quantize | Quantize (confirm scope) |
| SHIFT+pad 6 | Half quantize (stated in manual text) | Quantize 50% / partial quantize |
| SHIFT+pads 3-16 | Various editing functions (see full manual) | Need full manual/control reference; map to Deckard equivalents where possible |

## Differences vs Mikro MK3 (important)

- MK2 has **GRID** button; MK3 Mikro has different layout. MK2 uses GRID for grid/recording settings.
- MK2 has explicit **transport arrows** and **RESTART** labels/positions; map to Deckard transport.
- MK2 has **F1-F3 + CONTROL + NAV + arrows + MAIN** around smaller display; MK3 Mikro has different control cluster.
- MK2 has **no touch strip** (community sources indicate pads/buttons/encoder/display only) - unlike MK3 Mikro touch strip.
- MK2 display is 128x64 1-bit (community reported) but protocol differs from MK3 Mikro; must verify.
- MK2 IDs: VID `0x17CC`, PID `0x1200` (community reported).
- Button report appears 32-bit field (4 bytes) + encoder byte in report 0x01 (community reported), different from MK3 Mikro 48-bit/6-byte field.

## Deckard implementation notes

- Prefer a **separate MK2 driver crate** (`crates/mikro-mk2`) unless protocol proves close enough to share safely.
- Prefer a **separate device script** (`crates/surface/lua/devices/maschine_mikro_mk2/`) cloned/adapted from MK3 Mikro script, with MK2-specific button names and no touch strip.
- Add a **new app IO module** (`apps/viewer/src/mikro_mk2_io.rs`) modeled on `mikro_io.rs`.
- Add setting `mikro_mk2_enabled` (avoid collision with MK3 `mikro_enabled`).
- `device.rs` currently special-cases MK3 Mikro by id/VID/PID; add clean MK2 detection/dispatch.
- Reuse existing Deckard actions (play/record/undo/redo/browser/scene/pattern/mute/solo/duplicate/select/note repeat/sampling) through surface actions.

## Immediate next step (hardware present)

1. Capture USB descriptors and raw HID reports (`lsusb -v`, `hid-recorder`).
2. Run `research/mk2-mapping-workbook.md` Pass A-D.
3. Confirm report IDs/sizes/bit maps against `research/web-research-mk2.md`.
4. Build a tiny debug probe for live event logging + safe LED/screen test writes.
