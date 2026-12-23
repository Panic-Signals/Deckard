# Maschine Mikro MK3

DECKARD drives a Maschine Mikro MK3 over USB HID with no NI software. Every button press,
encoder turn, pad strike and touch-strip event is handled by its own clean-room driver
(`crates/mikro`) and Lua surface scripts
(`crates/surface/lua/devices/maschine_mikro_mk3/`). The integration point with the app is
`apps/viewer/src/mikro_io.rs`. All protocol knowledge comes from open-source community work
and independent USB capture analysis. No proprietary Native Instruments code or binaries are
used at any point.

**Status, 2026-11-28.** Full hardware parity for all pad modes, Note Repeat & Arpeggiator,
the step sequencer, the library browser, transport controls, parameter controls
(VOLUME / SWING / TEMPO and their SHIFT secondaries), Perform FX, Mute, Solo, Group
banking, keyboard and chords modes, and the OLED status screen. Known gaps are listed at the
end of this file.

---

## USB Device

VID `0x17CC`, PID `0x1700`. Unlike the full Maschine MK3, the Mikro has no built-in audio
interface and no secondary bulk display endpoint. All control and display I/O goes through
a single USB HID interface (Interface 4).

Under Linux, raw HID access (`/dev/hidraw*`) requires a udev rule:
`scripts/linux/50-deckard-maschine-mikro-mk3.rules`.

For the full byte-level protocol see [`docs/mikro-usb.md`](mikro-usb.md). The crate-level
rustdoc in `crates/mikro/src/lib.rs` has an inline summary.

---

## Crate: `deckard-mikro` (`crates/mikro`)

| File | Contents |
|---|---|
| `src/lib.rs` | Input decoder: report `0x01` (buttons / encoder / strip), report `0x02` (pad events). Button bitmask table, `BUTTONS` constant. |
| `src/leds.rs` | Output report `0x80` (81 bytes): 39 single-channel button LEDs, 16 palette-indexed pad LEDs, 25 touch-strip segment LEDs. Brightness levels (`off` → `dim` → `on`), colour palette lookup. |
| `src/screen.rs` | OLED output: two report-`0xe0` packets (265 bytes each) covering 128 × 32 pixels at 1 bpp, packed left-to-right, top-to-bottom. Primitives: pixels, horizontal/vertical lines, filled rectangles, text (5 × 7 bitmap font, standard size and 2× scaled), progress bars, scrolling marquee. |

### Input reports

**Report `0x01` (64 bytes) — buttons, encoder, touch strip**

| Bytes | Content |
|---|---|
| 1–6 | 48 button bits: `bit n` → `byte[1 + n/8]`, mask `1 << (n%8)` |
| 7 | Encoder relative delta — treat as `i8`, positive = clockwise |
| 10 | Touch strip: `0` = untouched, `1–200` = finger position left → right |

**Report `0x02` (64 bytes) — pad events**

Three-byte entries, terminated by an all-zero entry:
- byte 0: pad HID index (0–15)
- byte 1 high nibble: event type (`0x0`/`0x1` = press/NoteOn; `0x2`/`0x3` = release/NoteOff; `0x4` = aftertouch)
- byte 1 low nibble + byte 2: 12-bit pressure (0–4095)

### Output reports

**Report `0x80` (81 bytes) — all LEDs**

```
byte  0:     report id 0x80
bytes 1–39:  39 button LEDs  (single-channel brightness 0x00–0x7f)
bytes 40–55: 16 pad LEDs     (colour palette index 0x00–0x7f)
bytes 56–80: 25 strip LEDs   (single-channel brightness 0x00–0x7f)
```

**Reports `0xe0` × 2 (265 bytes each) — 128 × 32 OLED**

Each packet covers one half of the display (top/bottom 128 × 16 rows). The screen module
(`crates/mikro/src/screen.rs`) assembles a full 512-byte frame and splits it.

---

## Surface Scripts (`crates/surface/lua/devices/maschine_mikro_mk3/`)

| File | Responsibilities |
|---|---|
| `main.lua` | Top-level device definition, `M.open` / `M.button` / `M.pad` / `M.strip` / `M.encoder` / `M.pads` / `M.leds`. All mode transitions, transport controls, Group operations, quick-param (VOLUME / SWING / TEMPO), Mute, Solo, Erase, Select, keyboard/chords pad output, step sequencer paging. |
| `lock_overlay.lua` | Lock Snapshot workflow: quick `LOCK` snapshot/recall + `SHIFT + LOCK` Extended Lock overlay (64 slots across 4 Banks, `ERASE + Pad`, `UPDATE` / `DELETE`, Morph `Travel`/`Target` timing). |
| `note_repeat.lua` | Note Repeat & Arpeggiator overlay (`NOTE_REPEAT` hold/tap/lock, `SHIFT + NOTE_REPEAT` Arp latch, parameter browsing, encoder editing, Gate Reset / Hold shortcuts, 4-zone Touch Strip Rate Presets). |
| `notes_strip.lua` | Smart Strip `NOTES` strumming (`AUTO` pad/keyboard/chord-strings, `CHORD STRINGS`, `SCALE`), speed-sensitive velocity (with Fixed Velocity override), 25-segment zone LEDs, and `SHIFT + NOTES` setup overlay. |
| `overlays.lua` | Named overlay sub-states: `scene`, `pattern`, `events`, `grid`, `variation`, `navigate`, `plugin`, `macro`, `duplicate`, `perform`. Each overlay registers its own button, pad, encoder, and LED handlers that override `main.lua`'s while active. |
| `plugin.lua` | Plug-in / Macro overlay: eight knobs via encoder + LEFT / RIGHT, SHIFT + MACRO sets macro targets, unlatches `quick_param`. |
| `sampling.lua` | Full Sampling controller (`RECORD`, `EDIT`, `SLICE`, `ZONE`, plus New Sampler `LAYERS` & `TEMPO/PITCH`/`PLAYBACK`/`STEMS`), Smart Strip frame/parameter scrubbing, slice pad prehear/catch/apply export. |
| `screen.lua` | 128 × 32 OLED renderer. `S.draw()` dispatches to per-mode drawing routines: `draw_mode`, `draw_note_repeat`, `draw_notes`, `draw_lock`, `draw_browse`, `draw_quick_param`, `draw_perform`, `draw_sampling`, `draw_step`, `draw_events`, `draw_plugin`, `draw_navigate`, `draw_duplicate`, plus the idle/status bar. |
| `device.lua` | Manifest: device name, VID/PID, udev rule path. |

### State object (`st`)

The module-local `st` table persists across callbacks:

```
st.mode          -- "pad" | "keyboard" | "chords" | "step"
st.overlay       -- nil | "scene" | "pattern" | "events" | "grid" | "variation"
                 --      | "navigate" | "plugin" | "macro" | "duplicate" | "perform"
                 --      | "note_repeat" | "notes" | "lock"
st.nr_param      -- focused Note Repeat / Arp parameter index (1..5 or 1..15)
st.lock_param    -- focused Extended Lock parameter index (`BANK`, `MORPH`, `MODE`, `TIME`, `UPDATE`)
st.notes_strum   -- { mode = "auto"|"chord"|"scale", spread = 1|2, sounding, zone }
st.octave        -- integer –3..3  (keyboard / chords live octave offset)
st.kbd_param     -- 1 (SCALE: Bank+Scale) | 2 (ROOT: Root+Octave)
st.chord_mode    -- 1 (Harmonizer) | 2 (Chord Set) | 3 (User Chord)
st.chord_types   -- { chromatic, scale, set, user }
st.chord_position-- 1..19 (10 = Root; 1/19 = Auto)
st.chord_param   -- 1 (CHORD: Mode+Type) | 2 (POS) | 3 (SCALE) | 4 (ROOT)
st.step_segment  -- 0-based 16-step page in Step mode
st.quick_param   -- nil | "volume" | "swing" | "tempo" | "velocity" | "position" | "tune"
st.quick_target  -- nil | {kind="sound"|"group"|"master", ...}
```

---

## Pad Modes

### Pad Mode (default)

Pads 1–16 correspond to Sounds 1–16 in the focused Group.

| Interaction | Result |
|---|---|
| Strike | Play sound at recorded velocity (12-bit pressure → velocity curve) |
| Strike + hold | Sustain; aftertouch pressure sent as channel pressure |
| FIXED VEL | Force velocity to 100 regardless of strike pressure |
| Pad LED color | Normally the selected Sound is bright and the others dim. While any loaded Sound is muted, unmuted Sounds stay bright and muted Sounds stay dim, even after releasing MUTE. |
| Empty Sound | Stays dark. A strike selects the slot unless Focus is Pinned. |

### Keyboard Mode

Pads 1–16 lay out notes across the focused Sound's scale (`s.scale.bank` and
`s.scale.kind`, synced with Deckard via `deckard.scales` and `deckard.scale()`),
starting from `(s.scale.root or 60) + st.octave * 12`. Root-octave pads glow bright white;
other in-range pads glow `dim` in the Sound/Group color (flashing on hit); out-of-range
notes (`< 0` or `> 127`) remain off.

| Control | Page 1: `SCALE` | Page 2: `ROOT` |
|---|---|---|
| LEFT / RIGHT | Navigate to `SCALE` / `ROOT` | Navigate to `SCALE` / `ROOT` |
| Encoder (turn) | Scroll scales **continuously across all 8 Banks** (`Main` → `Modes` → `Jazz` …) | Step Root Note (`±1` semitone) |
| Encoder (press) | Jump straight to the next Scale Bank in place | Reset Octave to `0` |
| SHIFT + Encoder | Jump whole Scale Banks (`±1`) without leaving the page | Shift live Octave (`-3..+3`) |
| SHIFT + LEFT / RIGHT | Shift live Octave (`-3..+3`) from either page | Shift live Octave (`-3..+3`) |

Arrow LEDs: `dim` when another parameter page exists in that direction (`on` while held,
`off` at page bounds). Holding `SHIFT` switches arrow LEDs to indicate live Octave bounds.

### Chords Mode

Plays full polyphonic chords via `deckard.chord()` and shares the active Scale & Root
settings with Keyboard mode.

- **Harmonizer (`MODE: Harmonizer`, default):** Maps Pads 1–16 to scale degrees and
  builds chords using the active scale (`Major` / `1-3-5` triad by default).
- **Chord Set (`MODE: Chord Set`) & User Chord (`MODE: User Chord`):** Maps Pads 1–12
  to the chosen set's 12 chords (`Major 1–8`, `Minor 1–8`, `Set 1–16`); Pads 13–16 remain
  off and silent.
- **Inversions & Voice Leading (`POS`):** Supports `Auto`, `-8..-1`, `Root`, and `1..8`,
  advancing `Auto` state on pad hits.

| Control | Page 1: `CHORD` | Page 2: `POS` | Page 3: `SCALE` | Page 4: `ROOT` |
|---|---|---|---|---|
| LEFT / RIGHT | Flip pages 1–4 | Flip pages 1–4 | Flip pages 1–4 | Flip pages 1–4 |
| Encoder (turn) | Step Chord Type | Step Position (`Auto`, `-8..+8`, `Root`) | Scroll scales seamlessly across Banks | Step Root Note (`±1` semitone) |
| Encoder (press) | Switch Chord Mode (`Harm` / `Chd Set` / `User`) | Reset to `Root` | Jump whole Scale Bank in place | Reset Octave to `0` |
| SHIFT + Encoder | Switch Chord Mode (`±1`) | Step Position | Jump Scale Bank (`±1`) | Shift live Octave (`-3..+3`) |
| SHIFT + LEFT / RIGHT | Shift live Octave (`-3..+3`) from any page | Shift live Octave (`-3..+3`) | Shift live Octave (`-3..+3`) | Shift live Octave (`-3..+3`) |

### Step Sequencer Mode

Shows the focused Sound's steps for the current 16-step page of the focused Pattern.

| Pad state | LED |
|---|---|
| Empty step | `off` (completely dark — no pad should glow when there is no step) |
| Step with note | Group palette color (`grp.palette`), `on` |
| Playback position (while playing) | `WHITE`, full brightness (overrides step color) |

| Control | Result |
|---|---|
| Pad 1–16 | Toggle step on / off |
| LEFT / RIGHT | Page through 16-step segments; LED `on` while held |
| Encoder | Adjust step resolution (grid size) |

OLED shows current page, bar count, and step resolution.

---

## Overlays

Overlays are transient sub-states that stack on top of the current pad mode. Pressing an
overlay button again, or pressing a conflicting overlay, dismisses it.

### Scene

Pads 1–8 select / create Scenes. The focused Scene pad glows at full brightness; others
glow `dim`. Encoder scrolls the scene list when more than 8 exist.

### Pattern

Pads 1–16 select / create Patterns in the focused Group. Focused Pattern = `on`; others
in the scene = `dim`; empty slots = `off`.

### Events (note micro-editing)

Encoder turns adjust the event property selected by the top-row buttons:

| Button | Property |
|---|---|
| Pad 1 (POS) | Note position (nudge by grid) |
| Pad 2 (PITCH) | Note pitch (semitone) |
| Pad 3 (VEL) | Note velocity |
| Pad 4 (LEN) | Note length |
| Pad 5 (PROB) | Note probability (0–100 %) |
| Pad 6 (EVENT) | Event type selector |

LEFT / RIGHT move the selected event forward / backward by the grid.

### Grid

Hold GRID: encoder selects the step resolution. Pad 1–8 show common grid values (`1/1`
through `1/32T`). Releasing GRID confirms and returns.

### Variation

Encoder adjusts the Groove Variation amount for the focused Sound. OLED shows the
percentage.

### Navigate

4 × 4 color-coded matrix mapped to Groups A–P (up to 16 groups). Each pad glows in that
Group's palette color. Press to focus. Encoder scrolls if more than 16 groups.

### Plug-in / Macro

PLUG-IN opens the instrument and effect chain. Pads 1–8 select chain slots. Encoder with
LEFT / RIGHT steps through pages of plug-in parameters (8 per page). Encoder press
loads / opens the focused slot.

MACRO (SHIFT + PLUG-IN) enters Set Macro mode: touching a parameter knob while in Set
Macro assigns it to the focused Macro slot.

### Duplicate / Double

DUPLICATE + source Pad: sets the duplicate source. DUPLICATE + target Pad: copies source
to target. Source pad flashes the Group color during selection; target confirms with a
white flash. DOUBLE doubles the Pattern length, filling the new half with the existing
content.

### Note Repeat & Arpeggiator (`NOTE_REPEAT` / `SHIFT + NOTE_REPEAT`)

Drives DECKARD's sample-accurate engine `Repeater` (`crates/engine/src/repeat.rs`) directly
from the hardware, keeping all 16 pads playable while the overlay is open and forwarding
continuous pad aftertouch as `Live::RepeatPressure` velocity updates (respecting Fixed
Velocity and 16 Velocities overrides).

- **Momentary hold (`NOTE_REPEAT` + play pads / adjust):** repeats held pads on the
  selected rhythmic grid (`1 Bar`–`1/128`, Normal / Triplet / Dotted) and automatically turns
  Note Repeat off on release unless `LOCK` is enabled.
- **Tap-to-pin (`NOTE_REPEAT`):** pins the `NOTE REPEAT` / `ARPEGGIATOR` OLED view so you
  can edit settings hands-free; tapping `NOTE_REPEAT` again closes it.
- **Arp mode (`SHIFT + NOTE_REPEAT`):** engages `RepeatMode::Arp` (`deckard.keyboard_mode(true)`),
  locks the arpeggiator on so both hands stay free, and preserves **Chords** mode if
  already active (or switches from Pad/Step into **Keyboard** mode). Pressing
  `SHIFT + NOTE_REPEAT` a second time disables Arp Lock and closes the overlay.

| Control | Action (`NOTE_REPEAT` / `ARPEGGIATOR` overlay) |
|---|---|
| `LEFT` / `RIGHT` | Step Note Repeat parameters (`RATE`, `UNIT`, `GATE`, `HOLD`, `LOCK`) or Arp parameters (`TYPE`, `RATE`, `UNIT`, `SEQUENCE`, `OCTAVES`, `DYNAMIC`, `GATE`, `HOLD`, `LOCK`, `RETRIGGER`, `REPEAT`, `OFFSET`, `INVERSION`, `MIN. KEY`, `MAX. KEY`) |
| `SHIFT + LEFT` / `RIGHT` | Jump straight between Arp Main (`1`) and Advanced (`RETRIGGER`) pages |
| Encoder (turn) | Edit focused parameter (`5%` step for `GATE`/`DYNAMIC`; `1%` fine with `SHIFT`) |
| Encoder (press) | Toggle `LOCK` (or reset `GATE` to `100%` when focused on `GATE`) |
| `SHIFT` + Encoder (press) | Toggle `HOLD` latch |
| Touch Strip (4 LED blocks) | Tap or slide across the four lit zones to select Rate Presets 1–4 (`1/4`, `1/8`, `1/16`, `1/32`) live |

### Perform

PERFORM opens the Perform FX selector. SHIFT + PERFORM loads a new Perform FX (calling
`deckard.perform_fx()`) and opens the selector.

Pads 1–8 select the eight Perform FX types (Filter, Flanger, Burst Echo, Reso Echo, Ring,
Stutter, Tremolo, Scratcher). Encoder adjusts the focused FX parameter. Touch strip drives
the ENGAGE position for the active FX. LEFT / RIGHT scroll the parameter pages.

Strip LEDs show a 25-segment live position indicator while PERFORM is active.

### NOTES (Smart Strip Strumming)

`NOTES` switches the Smart Strip into polyphonic strumming mode (`deckard.strip_note()`).
Any active strummed note is cleanly released when lifting off the strip, sliding into a
new zone, switching strip/pad modes, or shutting down.

- **Pad / Step mode (`AUTO`):** Strums held pads in ascending order, or all 16 Sounds when
  no pads are held.
- **Keyboard mode (`AUTO`):** Strums held mapped keys, or all 16 scale degrees left-to-right.
- **Chords mode (`AUTO`):** Hold **1 pad** to split its chord into individual low-to-high
  guitar/harp strings across the strip; hold **0 or 2+ pads** to strum between full chords.
- **Dynamic vs. Fixed velocity:** Uses `s.velocity` when Fixed Velocity is enabled, and maps
  live strip swipe speed (`|Δpos| / Δt`) to velocity (`64..127`) during motion.
- **`SHIFT + NOTES` (Strum Setup overlay):** Opens the `NOTES STRIP` OLED setup (pads stay
  playable). Encoder switches strum mode (`AUTO` / `CHORD STRINGS` / `SCALE`), `LEFT` /
  `RIGHT` selects `MODE` or `SPREAD`, and Encoder press toggles `1 OCT` ↔ `2 OCT` chord
  string spread.
- **Strip LEDs:** Highlights the touched string/pad zone bright (`on`), dims available zone
  centers (`<= 8` zones) or low/mid/high anchors while idle.

### Extended Lock (`LOCK` / `SHIFT + LOCK`) & `AUTO`

- **`AUTO`:** Tap to toggle modulation Auto-Write (`LED_AUTO` `on` while armed); hold `AUTO`
  while turning the Encoder or dragging the Touch Strip (`MOD`/`PERFORM`/`PITCH`) to write
  temporary automation that disarms automatically on release.
- **`LOCK`:** Tap to take/update the focused Lock Snapshot (`deckard.lock("button")`); tap
  again to recall (or morph) it.
- **`SHIFT + LOCK` (Extended Lock overlay):** Silences pad audio and maps Pads 1–16 to Lock
  Snapshot slots across 4 Banks (64 slots total). Occupied pads glow white (`on` = focused,
  `dim` = saved, `off` = empty). Press an empty pad to save or a saved pad to recall; hold
  `ERASE + Pad` to delete a slot; `LEFT`/`RIGHT` + Encoder configures `BANK`, `MORPH`
  (`On`/`Off`), `MODE` (`Travel`/`Target`), `TIME`/`GRID`, and `UPDATE`; `SHIFT + Encoder Press`
  updates the focused snapshot (`ERASE + Encoder Press` deletes it). Press `LOCK` to close.

### Sampling (`SAMPLING` — Classic & New Sampler)

`SAMPLING` drives both Classic Sampler and Deckard's New Sampler (`Original` / `Advanced` /
`Layers`):

- **Navigation:** Hold `SAMPLING` + turn the **Encoder** (or press `SHIFT + LEFT` / `RIGHT`) to
  switch tabs (`RECORD`, `EDIT`, `SLICE`, `ZONE`, or `LAYERS` in place of `SLICE` on New
  Sampler `Layers` mode); tap `SAMPLING` without turning to toggle Sampling open/closed.
  `LEFT` / `RIGHT` step parameters and actions in the active tab. Opening `SAMPLING` on a sampled pad lands directly on `EDIT`
  `PLAY RANGE START` so duplicated pads (`DUPLICATE + Pad A -> Pad B`, `SELECT + Pad B`) can be
  trimmed immediately.
- **`EDIT` / `ZONE` / `LAYERS`:** Adjust `PLAY RANGE` (`START`/`END`), `SELECTION`, `LOOP`
  (`ACTIVE`/`START`/`END`/`XFADE`), New Sampler `TEMPO/PITCH`, `PLAYBACK`, `TAIL/MOTION`, `SYNC`,
  `STEMS`, `WARP`, and `LAYERS` focus/level/morph, plus destructive edits (`TRUNCATE`, `NORMALIZE`,
  `REVERSE`, `FADE IN`, `FADE OUT`, `AUTOLOOP`, `STEMS`, `CONVERT`, `ANALYZE`/`SYNC PROJ`). Encoder
  adjusts (`SHIFT + Encoder` for fine frame/cent stepping); Encoder press audits active range or
  runs the focused action. Pads stay playable.
- **`SLICE` (Chopping & Exporting):** Select `Slice.Mode` (`Split`, `Grid`, `Detect`, `Manual`,
  `Find`, `Random`), tune sensitivity/counts, hit **Pads 1–16** to select & prehear slices (or
  drop manual slices while playing), move individual **`SLICE START` / `SLICE END`** boundaries,
  pick `APPLY TO` (`Single` keyzones vs `Group` 16-pad export), and export via **`APPLY CHOPS`**
  (`SHIFT + Encoder Press` shortcut anywhere in `SLICE`) or **`KEY SHIFT`** (single chop → next
  empty pad).
- **`RECORD`:** Start/stop/cancel recording, adjust input/threshold/monitor/`TYPE`, and step or
  assign takes (`APPLY LAYER`).
- **Smart Strip inside Sampling:** Slide the 25-LED Touch Strip right/left to zoom the sample
  waveform in and out around the view center (`SHIFT + Strip` scrolls horizontally across the
  zoomed sample). The strip LEDs illuminate the active play/slice window (`dim`) and focused
  boundary (`on`).

---

## Transport & Hardware Controls

### PLAY / REC / STOP

| Button | LED (not held) | LED (held or active) | Action |
|---|---|---|---|
| PLAY | `dim` (always) | `on` while `s.playing` | Toggle playback |
| REC | `off` | `on` while `s.recording` | Arm / disarm recording |
| STOP | `off` | `dim` while `s.playing` | Stop playback; second press → move to start |
| RESTART | `dim` | `on` while `s.looping` | Toggle pattern loop |

> [!NOTE]
> The STOP LED is lit (`dim`) **while the transport is playing**, matching the hardware
> behavior documented in the Maschine Mikro MK3 manual. It is `off` when stopped.

### TAP Tempo

| State | LED |
|---|---|
| Idle | `dim` (always lit) |
| Held | `on` |
| Metronome active (`s.metronome`) | `on` |

Tapping sends a tempo tap event. SHIFT + TAP toggles the metronome.

### FOLLOW

FOLLOW LED is `on` when `s.follow` or while the Grid overlay is open (`st.overlay == "grid"`).

### Group Creation & Banking

| Interaction | Result |
|---|---|
| GROUP + empty Pad | Create new Group at that slot |
| GROUP alone | Enter group-bank mode; pads show bank A–D |
| SHIFT + GROUP + Pad | Jump to Group bank (A, B, C, D = banks of 8 Groups) |
| GROUP pad LED | Dim white for existing Groups; bright white for focused Group |

Arrow LEDs in GROUP bank mode: `on` while held and more banks exist in that direction.

---

## Parameter Controls (VOLUME / SWING / TEMPO and SHIFT variants)

### Tap-to-Latch

Each button toggles between *active* (latched) and *idle*:

- **First press** → mode becomes active, encoder now controls that parameter.
- **Second press** (same button) → mode returns to idle.
- **Press a different param button** → switches directly to the new mode.
- **SHIFT + VOLUME** → activates VELOCITY mode.
- **SHIFT + SWING** → activates POSITION mode.
- **SHIFT + TEMPO** → activates TUNE mode.

### LED States

| Mode state | LED |
|---|---|
| Active / latched | `on` |
| Inactive | `dim` |

### Context-Sensitive Targeting

| Held while turning encoder | Target |
|---|---|
| Nothing | Focused Sound (or Master for VOLUME) |
| Pad 1–16 | That Sound's volume or tune |
| GROUP + Pad 1–16 | That entire Group's volume or tune |

### OLED Status Screen (while active)

```
┌────────────────────────────────┐
│ TEMPO                          │
│ MASTER                         │
│ 124.0 BPM                      │
└────────────────────────────────┘
```

Header = parameter name (`TEMPO`, `VOLUME`, `TUNE`, `SWING`, `VELOCITY`, `POSITION`).
Line 2 = target (`SND 01`, `GRP A`, `MASTER`). Line 3 = formatted live value.

---

## Mute & Solo

### MUTE

MUTE + Pad: toggle Sound mute. Pad LED = `dim` when muted, `on` otherwise.
MUTE + GROUP + Pad: toggle Group mute.
MUTE LED = `on` while MUTE is held.

### SOLO

SOLO + Pad: solo that Sound — silence everything except that Sound.
SOLO + GROUP + Pad: solo that Group — silence all other Groups.
SOLO LED = `on` while SOLO is held.

> [!IMPORTANT]
> Solo silences **all other** Sounds or Groups (not just dims them). This is verified by
> `mikro_stop_led_and_solo_sound_and_group` in `crates/surface/src/mikro_tests.rs`.

---

## ERASE & SELECT

ERASE + Pad (in Step mode): clear all steps on that Sound.
ERASE + Pad (in Pad mode): reset that Sound to default.
SELECT + Pad: focus that Sound without playing it.

---

## SHIFT + Pads (Silkscreen Shortcuts)

| Pad | Silkscreen label | Action |
|---|---|---|
| 1 | UNDO | Undo one take (`undo`) |
| 2 | REDO | Redo one take (`redo`) |
| 3 | UNDO STEP | Undo one edit step (`undo_step`) |
| 4 | REDO STEP | Redo one edit step (`redo_step`) |
| 5 | QUANTIZE | Quantize pattern events (`quantize`) |
| 6 | QUANTIZE 50% | Quantize pattern events at 50 % strength (`quantize_half`) |
| 7 | NUDGE − | Nudge selected/shown events backward (`nudge_shown`, `-1`) |
| 8 | NUDGE + | Nudge selected/shown events forward (`nudge_shown`, `+1`) |
| 9 | CLEAR | Clear notes (`events("clear")`) |
| 10 | CLR MOD | Clear modulation (`edit("clear_modulation")`) |
| 11 | COPY | Copy (`edit("copy")`) |
| 12 | PASTE | Paste (`edit("paste")`) |
| 13 | SEMI − | Transpose recorded events −1 semitone |
| 14 | SEMI + | Transpose recorded events +1 semitone |
| 15 | OCT − | In Keyboard mode, lower the live octave. Otherwise transpose recorded events down an octave. |
| 16 | OCT + | In Keyboard mode, raise the live octave. Otherwise transpose recorded events up an octave. |

---

## Hardware I/O Performance & Clean Shutdown (`mikro_io.rs`)

- **Input-first HID polling:** The dedicated `DECKARD MIKRO` USB thread polls HID
  (`poll(1)` — `1 ms` timeout, paired with `controller_timing::Polling` on Windows) and
  dispatches `Live::NoteOn` / `Live::NoteRelease` before writing LED or OLED updates.
- **Pixel-diffed OLED writes:** `0xe0` OLED packets are sent only when the 512-byte
  framebuffer actually differs from the previously transmitted frame (`screen_seq` + pixel
  comparison), avoiding redundant 500 Hz USB HID transfers when idle or drumming.
- **Sub-frame Pad LED flash (`PadFlash`):** Lit playable pads (`!= 0` with active `PadMap`
  notes) flash `SHADE_FLASH` directly on the HID thread on `PadOn` and snap back to their
  pre-flash shade on `PadOff` without waiting for GUI VSync, while keeping empty pads dark.
- **Hardware-direct note & velocity I/O (`mikro_io.rs`):** On `PadOn` / `PadPressure` /
  `PadOff`, the HID thread dispatches `Live::NoteOn`, `Live::RepeatPressure` (modulating
  active Note Repeat / Arp velocity when not locked by Fixed Velocity or 16 Velocities), and
  `Live::NoteRelease` directly to the audio engine.
- **Clean shutdown / OLED blanking:** On exit (`App::on_exit` → `MikroIo::shut_down`) or
  disabling in Preferences ▸ MIDI, `Mikro::dark()` turns off all LEDs (`0x80`) and writes
  an all-dark (`0xff`) OLED frame (`Screen::new()`) so stale text is not left burned in,
  and releases any held notes.

---

## Library Browser

BROWSE opens the library browser overlay. The OLED shows:

```
┌────────────────────────────────┐
│ ★ MASCHINE  [category]         │
│ ▶ Preset Name                  │
│   Preset Name 2                │
└────────────────────────────────┘
```

| Control | Result |
|---|---|
| Encoder (turn) | Scroll preset list |
| Encoder (press) | Load focused preset (or prehear if held briefly) |
| STAR | Toggle Favourites filter |
| LEFT / RIGHT | Navigate folder hierarchy (up / down) |
| Pads | Inactive while browsing |

**Prehear:** a brief encoder press triggers `deckard.preview()` on the focused item. The
first prehear after loading a Group initialises the prehear player; subsequent prehears
work immediately. This aligns with the prehear lifecycle in `App::sampling_part`.

**Folder-based type tags:** items whose folder path contains "One Shot" or "Loop" are
tagged accordingly without reading the file. Factory vs. user library is distinguished by
path prefix.

**Favourites:** `STAR` toggles `deckard.browser_star()`. The filter persists until toggled
off or BROWSE is closed.

---

## Known Limitations & Follow-up Items

### Open Controller Bug Tracker Items

| # | Area | Description | Status for Mikro MK3 |
|---|---|---|---|
| C62 | Keyboard | Notes the sequencer plays do not light their pads in Keyboard mode while a pattern is running | Also applies to Mikro MK3 |
| C60 | Plug-in | A bypassed effect doesn't look visually bypassed in the MK3 dual-screen chain (`lib/chain.lua`) | MK3-only (Mikro OLED already displays `BYP` / `"BYPASSED"`) |

---

## Test Coverage

| Test file | Suite | Count (2026-11-28) |
|---|---|---|
| `crates/surface/src/mikro_tests.rs` | `deckard-surface` | 520 passed, 0 failed (9 ignored) |
| `apps/viewer/src/mikro_tests.rs` | `deckard` (mikro filter) | 32 passed, 0 failed |
| `crates/mikro/src/lib.rs`, `leds.rs`, `screen.rs` | `deckard-mikro` | 19 passed, 0 failed |
| `crates/library/tests/user.rs` | `deckard-library` | 31 passed, 0 failed |

Selected integration tests:

- `mikro_stop_led_lit_while_playing_and_solo_sound_dispatches_action` — STOP LED and SOLO routing
- `mikro_sampling_edit_endpoints_slice_export_strip_and_new_sampler` — `EDIT` endpoints, Smart Strip boundary/knob scrubbing, `SLICE` prehear/move/`apply_slices`, New Sampler `LAYERS` & confirm prompt
- `mikro_sampling_duplicate_pad_endpoints_and_export_chops_end_to_end` — viewer Pad duplication -> independent `START` trim via Touch Strip -> `Split=4` `Group` chop export round-trip
- `mikro_auto_hold_strip_and_extended_lock` — hold-`AUTO` + Touch Strip unlatch and `SHIFT + LOCK` 64-slot / Morph / Erase workflow
- `mikro_auto_hold_strip_and_extended_lock_end_to_end` — viewer hold-`AUTO` + Extended Lock round-trip
- `mikro_notes_strip_strums_pads_keyboard_and_chord_strings` — Smart Strip NOTES strumming across Pad, Keyboard, Chord Strings, 2-octave spread, and mode-switch note release
- `mikro_notes_strip_end_to_end` — viewer Smart Strip strumming + `SHIFT + NOTES` spread round-trip
- `mikro_note_repeat_hold_tap_settings_and_strip_presets` — Note Repeat hold/tap, parameters, Gate Reset, Lock/Hold shortcuts, Touch Strip Rate Presets
- `mikro_arpeggiator_shift_latch_and_parameters` — `SHIFT + NOTE_REPEAT` Arp latch, Keyboard/Chords preservation, Advanced parameter jump
- `mikro_note_repeat_and_arpeggiator_end_to_end` — viewer Note Repeat & Arp (`RepeatMode::NoteRepeat` / `RepeatMode::Arp`) round-trip
- `mikro_pad_pressure_velocity_respects_fixed_and_per_pad_overrides` — continuous `Live::RepeatPressure` modulation vs Fixed / 16 Velocities
- `mikro_keyboard_mode_lights_octave_arrow_leds` — page arrows & `SHIFT` octave LEDs
- `mikro_chords_mode_plays_chords_and_edits_chord_and_scale_params` — polyphonic Chords, seamless cross-bank Scale scrolling, Bank/Mode switching
- `mikro_chords_mode_plays_polyphonic_chords_and_edits_scale_end_to_end` — viewer Chords + Scale round-trip
- `mikro_step_mode_lights_only_active_steps_in_group_color` — step sequencer pad colors
- `mikro_perform_and_shift_perform_selects_perform_fx` — PERFORM overlay and SHIFT + PERFORM
- `mikro_quick_param_tap_latch_hold_targeting_and_oled` — VOLUME / SWING / TEMPO latch & OLED
- `mikro_tap_button_led_is_lit_and_brightens_on_hold_or_metronome` — TAP LED states
- `mikro_tap_led_lit_and_shift_tap_toggles_metronome` — SHIFT + TAP metronome toggle
- `mikro_pad_flash_updates_immediately_on_press_and_restores_on_release` — sub-frame `PadFlash` tracker
- `quitting_blanks_the_mikro_screen` — OLED all-dark (`0xff`) blanking on exit

---

## Related Documents

- [`docs/mikro-usb.md`](mikro-usb.md) — full USB HID protocol reference
- [`docs/controller-api.md`](controller-api.md) — Lua surface script API
- [`docs/PARITY.md`](PARITY.md) — full Maschine 3 parity status
- [`docs/CONTROLLER-BUGS.md`](CONTROLLER-BUGS.md) — open controller bug tracker
- [`docs/note-repeat-arp.md`](note-repeat-arp.md) — Note Repeat and Arpeggiator details
- [`docs/fx-perform.md`](fx-perform.md) — Perform FX DSP and strip integration
