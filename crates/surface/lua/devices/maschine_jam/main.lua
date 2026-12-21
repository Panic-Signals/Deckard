-- Maschine JAM, as its manual (September 2016) describes it. Written from the manual and from
-- what's printed on the panel; nothing here comes from NI's scripts. docs/maschine-jam.md lists
-- what every control does, and what differs.
--
-- The 8x8 matrix shows one view: Project View (SONG), Pad, Keyboard, Step, Piano Roll, Notes,
-- Lock or Pattern Length. While SELECT, SOLO, MUTE or a channel mode's button is held it shows
-- the focused group's sounds whatever the view, on the pads printed 1-16.
--
-- There's no on-screen overlay. What it would show goes to the status bar as a line, and the
-- encoder walks those lines: turn to pick one, press to change it, turn, press again. The
-- library opens as the main window's own panel.
--
-- Columns and rows count from 1, from the top left; strip LEDs and meter LEDs from the bottom.

local M = {}

-- ---- what doesn't change ---------------------------------------------------------------

local STRIP_LEDS, METER_LEDS = 11, 8
local WHITE = 16
local DUP_COLOR, DUP_ALT = 4, 8
local DUP_FLASH = 0.5
-- What a pad plays in Pad mode: a sound's root, as the MK3's pads.
local PAD_PITCH = 60
-- A double tap: two touches this close (seconds).
local DOUBLE_TAP = 0.3
-- A menu opened by touching the encoder closes this long after the last use (seconds). Two is
-- what Maschine does, measured on the rig — not derived from the scripts' tick count.
local MENU_IDLE = 2
-- Taps further apart than this start a new count (seconds).
local TAP_RESET = 2.0
-- The meters' floor (dB).
local METER_FLOOR = -60
-- A note at least this loud shows as an accent.
local ACCENT_FROM = 120

-- Held, these act on whatever is pressed next; SONG pins them (manual 4.3).
local TEMPORARY = { SELECT = true, SOLO = true, MUTE = true, DUPLICATE = true, CLEAR = true }
-- Their buttons pick what the strips do; held, a group, pad or MST picks the channel (manual 4.1).
local CHANNEL_MODES = { MACRO = "macro", LEVEL = "level", AUX = "aux", CONTROL = "control", TUNE = "tune", SWING = "swing" }
local MODE_LIGHTS = {
  MACRO = { macro = true },
  LEVEL = { level = true, pan = true },
  AUX = { aux = true },
  CONTROL = { control = true },
  TUNE = { tune = true },
  SWING = { swing = true },
  PERFORM = { perform = true },
  NOTES = { notes = true },
}

local KINDS = { "PROJECTS", "GROUPS", "SOUNDS", "INSTRUMENTS", "EFFECTS", "LOOPS", "ONE-SHOTS" }
local STEP_GRIDS = { "1 Bar", "1/2", "1/4", "1/8", "1/16", "1/32", "1/64", "1/128", "1 Bar T", "1/2 T", "1/4 T", "1/8 T", "1/16 T", "1/32 T", "1/64 T" }
local NUDGE_GRIDS = { "Step", "Step/2", "Step/4", "Step/8", "Step/16" }
local ARRANGE_GRIDS = { "1 Bar", "1/2", "1/4", "1/8", "1/16" }
local PERFORM_GRIDS = { "Off", "1 Bar", "1/2", "1/4", "1/8", "1/16", "Section" }
local PERFORM_MODES = { "Filter", "Flanger", "Burst Echo", "Reso Echo", "Ring", "Stutter", "Tremolo", "Scratcher" }
local MORPH_MODES = { "Travel", "Target" }
local MORPH_TIMES = { "1/2 Bar", "1 Bar", "2 Bars", "4 Bars", "8 Bars", "16 Bars" }
local MORPH_GRIDS = { "1/8", "1/4", "1/2", "Bar" }
local NOTE_NAMES = { "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B" }
local NOTES_MODES = { "Guitar", "Chords", "User" }
local CHORD_MODES = { [0] = "Off", "Harmonizer", "Chord Set", "User Chord" }
-- Scale degrees above each column's own: barre chords (Guitar), keyboard triads (Chords).
local NOTES_PRESETS = { { 0, 4, 7, 9, 11, 14 }, { 0, 2, 4, 7 }, {} }

-- ---- state ----------------------------------------------------------------------------

local st

local function notes_sets()
  local sets = {}
  for mode, shape in ipairs(NOTES_PRESETS) do
    sets[mode] = {}
    for col = 1, 8 do
      sets[mode][col] = {}
      for _, d in ipairs(shape) do sets[mode][col][col - 1 + d] = true end
    end
  end
  return sets
end

local function fresh()
  return {
    view = "song",
    -- What Step, Piano Roll, Notes, Lock and Pattern Length go back to.
    back = "song",
    -- Scrolling: from 0, the first group, pattern and scene shown.
    group_bank = 0,
    pattern_row = 0,
    scene_bank = 0,
    last_group = nil,
    -- The strips: their mode, groups or sounds, and which eight sounds.
    strip = "level",
    scope = "groups",
    sound_page = 0,
    aux = 1,
    strips = {},
    -- The meters and what the encoder sets when nothing else has it.
    meter = "mst",
    tempo = false,
    -- Modes pinned (SONG), and pressed on.
    pins = {},
    latched = {},
    -- DUPLICATE's source: what the next press copies, and the last destination's flash.
    dup = nil,
    dup_flash = nil,
    -- Step and Piano Roll.
    lanes = 1,
    step_page = 0,
    step_follow = false,
    accent = false,
    velocity = 100,
    accent_velocity = 127,
    step_used = false,
    step_entered = false,
    -- Step pads held, by pad: the step each is on, and when it was pressed.
    step_held = {},
    -- Keyboard, Piano Roll and Notes: octaves from the root, the lowest degree shown.
    octave = -2,
    roll_low = 0,
    chord = { mode = 0, types = { chromatic = 4, scale = 4, set = 1, user = 1 } },
    notes = { mode = 1, low = 0, sets = notes_sets(), sounding = {} },
    notes_used = false,
    repeating = false,
    arp = false,
    -- Pads held, for their lights.
    pressed = {},
    -- The status bar's menu, and the library.
    menu = nil,
    browser = nil,
    taps = {},
    said = nil,
  }
end

st = fresh()

-- ---- small things ---------------------------------------------------------------------

local function clamp(v, lo, hi)
  return math.max(lo, math.min(hi, v))
end

local function held(name)
  return deckard.held(name)
end

local function active(name)
  return held(name) or st.latched[name] == true
end

local function shift()
  return held("SHIFT")
end

-- A channel mode's button is held.
local function mode_held()
  for name in pairs(CHANNEL_MODES) do
    if held(name) then return name end
  end
  return nil
end

-- The matrix shows the sounds, whatever the view.
local function sounds_shown()
  return active("SELECT") or active("SOLO") or active("MUTE") or mode_held() ~= nil
end

local function say(text)
  if text ~= st.said then
    st.said = text
    deckard.message(text)
  end
end

-- Flashing, on and off several times a second.
local function blink()
  return deckard.now() * 4 % 1 < 0.5
end

-- With the beat: on one beat, off the next.
local function beat_flash(s)
  return math.floor(deckard.now() * math.max(s.tempo or 120, 1) / 60) % 2 == 0
end

local function group_letter(i)
  return string.char(string.byte("A") + i - 1)
end

local function bar_ticks(s)
  return math.max(1, (s.numerator or 4) * 3840 // math.max(s.denominator or 4, 1))
end

local function focused_group(s)
  return s.groups[s.group]
end

local function focused_sound(s)
  local g = focused_group(s)
  return g and g.sounds[s.sound]
end

-- Pad `n` (1-16) printed on the panel: at the bottom right, 1 at its bottom left.
local function sound_at(col, row)
  if col < 5 or row < 5 then return nil end
  return (8 - row) * 4 + (col - 4)
end

local function place_of(n)
  local i = n - 1
  return 5 + i % 4, 8 - i // 4
end

local function pad_key(col, row)
  return col + (row - 1) * 8
end

-- ---- scales and notes -----------------------------------------------------------------

local function scale_steps(s)
  return deckard.scales.steps[s.scale.bank][s.scale.kind]
end

-- Degree `d` of the scale played from `base`, an octave higher each time round.
local function degree_note(s, base, d)
  local steps = scale_steps(s)
  local n = #steps
  return base + 12 * (d // n) + steps[d % n + 1]
end

local function keyboard_base(s)
  return (s.scale.root or 60) + 12 * st.octave
end

local function chord_list(s)
  local sc = deckard.scales
  local mode = st.chord.mode
  if mode == 2 then return sc.chord_sets, "set" end
  if mode == 3 then return sc.user_chord_sets, "user" end
  if s.scale.bank == 1 and s.scale.kind == 1 then return sc.chords_chromatic, "chromatic" end
  return sc.chords_scale, "scale"
end

-- What a note plays with the chord settings: itself, or its chord.
local function chord_of(s, note)
  if st.chord.mode == 0 then return { note } end
  local _, key = chord_list(s)
  local spec = {
    mode = st.chord.mode,
    type = st.chord.types[key],
    chromatic = st.chord.types.chromatic,
    position = 10,
    root = s.scale.root or 60,
  }
  return (deckard.chord(note, spec, nil))
end

-- A PAD LAYOUT setting as the viewer publishes it (`jam_keyboard_layout` …, and the
-- Settings page's keys), read here rather than through `oso_layout_value`, which is
-- defined below this.
local function pad_layout_value(s, key)
  local vals = s.settings and s.settings.values
  return vals and vals[key] or nil
end

-- The isomorphic layouts' row shift, in notes (NI's `getIsomorphicLayoutPadOffset`):
-- 3rds shifts 3, or 5 in a scale's degrees; 4ths shifts 4, or 6; Sequential leaves the
-- room an eight-pad row has left of the scale; 0 is the linear grid.
local function iso_offset(s)
  -- In Key walks the scale, so a 3rd is five degrees of it; Chromatic walks semitones.
  local chromatic_scale = s.scale.bank == 1 and s.scale.kind == 1
  local shifted = not chromatic_scale and pad_layout_value(s, "jam_iso_type") ~= "Chromatic"
  local layout = pad_layout_value(s, "jam_iso_layout")
  if layout == "Sequential" then
    -- Rows step by the scale's own size: an eight-pad row of a seven-note scale wraps by one.
    return shifted and math.max(0, 8 - #scale_steps(s)) or 0
  elseif layout == "4ths" then
    return shifted and 6 or 4
  elseif layout == "3rds" then
    return shifted and 5 or 3
  end
  return 0
end

-- The keyboard's 64 notes, indexed as `key_note` has them: 0 at the bottom left, up the
-- rows. Linear, or the isomorphic grid NI builds (`updateJamKeyboardNoteMap`): each row
-- start re-anchors `offset` notes back, and Horizontal transposes the eight-by-eight.
local grid = { key = nil, notes = nil }

local function keyboard_notes(s)
  local iso = pad_layout_value(s, "jam_keyboard_layout") == "Isomorph"
  local horizontal = pad_layout_value(s, "jam_iso_dir") == "Horizontal"
  local key = table.concat({
    keyboard_base(s), s.scale.bank, s.scale.kind, iso and 1 or 0,
    iso and iso_offset(s) or 0, horizontal and 1 or 0,
  }, "/")
  if grid.key == key then return grid.notes end
  local notes, at, offset, d = {}, {}, iso and iso_offset(s) or 0, 0
  for i = 0, 63 do
    if offset ~= 0 and i >= 8 and i % 8 == 0 then
      -- The row begins at the note the array already holds `offset` entries back, and the
      -- walk resumes just past it — so each row steps by `8 - offset` (NI's build: it
      -- derives the next index from the copied note the same way). `at` keeps that degree.
      notes[i] = notes[i - offset]
      d = at[i - offset] + 1
    else
      notes[i] = degree_note(s, keyboard_base(s), d)
      at[i] = d
      d = d + 1
    end
  end
  if horizontal then
    -- The pads count their rows down from the top while `notes` counts up (`key_note`'s
    -- index), so the transpose NI applies is composed with that flip: turn the grid on its
    -- side in pad order, then read it back into `notes` order.
    local pad, turned = {}, {}
    for k = 0, 63 do
      pad[(7 - k // 8) * 8 + k % 8] = notes[k]
    end
    for p = 0, 63 do
      turned[p] = pad[(p % 8) * 8 + p // 8]
    end
    for k = 0, 63 do
      notes[k] = turned[(7 - k // 8) * 8 + k % 8]
    end
  end
  grid.key, grid.notes = key, notes
  return notes
end

-- The note of a Keyboard pad: up from the bottom left. With a chord set, 12 pads, each a
-- semitone, each its chord (manual 6.3.4.3).
local function key_note(s, col, row)
  local k = (8 - row) * 8 + (col - 1)
  if st.chord.mode >= 2 then
    if k >= 12 then return nil end
    return keyboard_base(s) + k
  end
  local note = keyboard_notes(s)[k]
  return (note >= 0 and note <= 127) and note or nil
end

local function is_root(s, note)
  return note % 12 == (s.scale.root or 60) % 12
end

-- The pitches of a Piano Roll row: the top row highest.
local function roll_note(s, row)
  return degree_note(s, keyboard_base(s), st.roll_low + (8 - row))
end

-- ---- steps ----------------------------------------------------------------------------

local function step_ticks(s)
  return math.max(s.grid.step_ticks or 240, 1)
end

-- The first step's tick: the first on the grid in the pattern.
local function first_step(s)
  local t = step_ticks(s)
  return -(-s.pattern_start // t) * t
end

-- How many steps one part shows.
local function part_steps()
  if st.view == "roll" then return 8 end
  if st.lanes == 8 then return 8 end
  if st.lanes == 4 then return 16 end
  return 64
end

-- The step and sound under a pad, in Step mode.
local function step_cell(s, col, row)
  local index, sound
  if st.lanes == 8 then
    sound = (s.sound - 1) // 8 * 8 + row
    index = col - 1
  elseif st.lanes == 4 then
    sound = (s.sound - 1) // 4 * 4 + (row - 1) // 2 + 1
    index = ((row - 1) % 2) * 8 + col - 1
  else
    sound = s.sound
    index = (row - 1) * 8 + col - 1
  end
  return sound, st.step_page * part_steps() + index
end

local function step_at(s, index)
  return first_step(s) + index * step_ticks(s)
end

-- Inside the pattern.
local function step_in_pattern(s, at)
  return at < s.pattern_start + math.max(s.pattern_length, 1)
end

local function parts(s)
  local ticks = part_steps() * step_ticks(s)
  return math.max(1, math.min(8, (math.max(s.pattern_length, 1) + ticks - 1) // ticks))
end

-- Which step plays now, in the focused pattern.
local function playing_step(s)
  if not s.pattern_position then return nil end
  return (s.pattern_position - first_step(s)) // step_ticks(s)
end

-- Follow: the part shown goes with the song.
local function follow_steps(s)
  if not st.step_follow or (st.view ~= "step" and st.view ~= "roll") then return end
  local at = playing_step(s)
  if at then st.step_page = clamp(at // part_steps(), 0, 7) end
end

local function step_velocity()
  return st.accent and st.accent_velocity or st.velocity
end

-- The note of `sound` starting in the step at `at`, `length` long (of `pitch`, if given).
local function note_in(s, sound, at, length, pitch)
  for _, n in ipairs(s.notes) do
    if n.sound == sound and n.position >= at and n.position < at + length and (not pitch or n.pitch == pitch) then return n end
  end
  return nil
end

-- ---- a held step's velocity ------------------------------------------------------------

-- (A table, not locals: the chunk is near Lua's 200 locals.)
local hold = {
  -- A step pad held this long (seconds) selects its step, and 16 pads set its velocity.
  TIME = 0.65,
}

-- The step held long enough to set its velocity: the first one pressed, in Step mode.
function hold.current()
  if st.view ~= "step" then return nil end
  local first
  for _, h in pairs(st.step_held) do
    if deckard.now() - h.since >= hold.TIME and (not first or h.since < first.since) then first = h end
  end
  return first
end

-- The velocity pad (0 softest to 15 hardest) at a pad, or nil: the bottom-left 16 from the
-- bottom row up, or the bottom-right 16 while the held step is itself in the bottom-left,
-- so they never cover it.
function hold.pad(col, row, h)
  local c = col - ((h.col <= 4 and h.row >= 5) and 5 or 1)
  if c < 0 or c > 3 or row < 5 then return nil end
  return (8 - row) * 4 + c
end

-- A velocity pad's velocity, 8 to 127 in sixteen even steps; and the pad nearest a velocity.
function hold.velocity(i)
  return math.floor((i + 1) * 127 / 16 + 0.5)
end

function hold.pad_of(velocity)
  return clamp(math.floor(velocity * 16 / 127 + 0.5) - 1, 0, 15)
end

-- The held step becomes the selection (a lane of another sound: focused for that and back).
function hold.select(s, h)
  if h.selected then return end
  h.selected = true
  if h.sound ~= s.sound then deckard.focus_sound(h.sound) end
  deckard.select_events(h.at, h.at + h.length - 1)
  if h.sound ~= s.sound then deckard.focus_sound(s.sound) end
end

local function toggle_follow(s)
  st.step_follow = not st.step_follow
  deckard.follow(st.step_follow)
  say("Follow: " .. (st.step_follow and "On" or "Off"))
  return s
end

-- ---- the views ------------------------------------------------------------------------

-- (Declared before `set_view` uses it: a Lua `local` binds from its declaration down, so a
-- later `local function close_menu` would not be the one `set_view` called.)
local close_menu

local function set_view(view)
  if view == st.view then return end
  if st.view == "song" or st.view == "pad" or st.view == "keyboard" then st.back = st.view end
  st.view = view
  st.step_page = 0
  st.step_held = {}
  -- Navigating away closes whatever page was showing: a static one belongs to the page it was
  -- opened on, and a non-static one has no business outliving the view it was opened in.
  close_menu()
  deckard.keyboard_mode(view == "keyboard" or view == "roll" or view == "notes")
end

function close_menu()
  if st.menu and st.menu.settings then deckard.settings_wanted(false) end
  st.menu = nil
end
-- ---- the OSO values (one composer) ---------------------------------------------------
-- Every value the status menus show and the OSO pages publish comes from these
-- helpers: the same `deckard.state()` reads, the same tables. Menu items show `"-"`
-- where a helper returns nil (existing behaviour); OSO slots turn that nil into a
-- hole. Pad layout is not hardcoded: the four values come from the viewer's settings
-- store via `deckard.state().settings.values`, written through `deckard.setting`.
-- A missing key is a hole. Never NI's plist.

local OSO_LAYOUT_KEY = {
  mode = "jam_keyboard_layout",
  layout = "jam_iso_layout",
  type = "jam_iso_type",
  dir = "jam_iso_dir",
}

local OSO_LAYOUT_SUB = { mode = "Mode", layout = "Layout", type = "Type", dir = "Direction" }

local function oso_layout_value(s, which)
  local settings = s.settings
  local vals = settings and settings.values
  local v = vals and vals[OSO_LAYOUT_KEY[which]]
  if v == nil or v == "" then return nil end
  return v
end

local function oso_is_isomorphic(s)
  return oso_layout_value(s, "mode") == "Isomorph"
end

local function oso_root_value(s)
  -- Pitch class plus octave, as the reference shows it (`C3` for 60): the
  -- inventory's root row carries the octave and the strip copies it verbatim.
  local root = s.scale.root or 60
  return NOTE_NAMES[root % 12 + 1] .. (math.floor(root / 12) - 2)
end

local function oso_bank_value(s)
  return deckard.scales.banks[s.scale.bank]
end

local function oso_scale_type_value(s)
  local kinds = deckard.scales.names[s.scale.bank]
  return kinds and kinds[s.scale.kind] or nil
end

local function oso_chord_mode_value()
  return CHORD_MODES[st.chord.mode]
end

local function oso_chord_type_value(s)
  if st.chord.mode == 0 then return nil end
  local list, key = chord_list(s)
  return list[st.chord.types[key]]
end

local function oso_repeat_text(s, key)
  local k = s.note_repeat.settings[key]
  return k and k.text or nil
end

local function oso_repeat_switch(s, key)
  local v = s.note_repeat[key]
  if v == nil then return nil end
  return v and "On" or "Off"
end

local function oso_turn_root(s, steps)
  deckard.scale(clamp((s.scale.root or 60) + steps, 48, 71), s.scale.bank, s.scale.kind)
end

local function oso_turn_bank(s, steps)
  deckard.scale(s.scale.root, clamp(s.scale.bank + steps, 1, #deckard.scales.banks), 1)
end

local function oso_turn_scale_type(s, steps)
  local kinds = deckard.scales.names[s.scale.bank]
  deckard.scale(s.scale.root, s.scale.bank, clamp(s.scale.kind + steps, 1, #kinds))
end

local function oso_turn_chord_mode(_, steps)
  st.chord.mode = clamp(st.chord.mode + steps, 0, 3)
end

local function oso_turn_chord_type(s, steps)
  if st.chord.mode == 0 then return end
  local list, key = chord_list(s)
  st.chord.types[key] = clamp(st.chord.types[key] + steps, 1, #list)
end

local function oso_turn_layout(which)
  return function(_, steps) deckard.setting(OSO_LAYOUT_KEY[which], steps) end
end


-- ---- the status bar's menus -----------------------------------------------------------

local function menu_line()
  local m = st.menu
  if not m then return end
  local s = deckard.state()
  local item = m.items[m.at]
  local value = item.text and item.text(s) or ""
  local shown = m.editing and ("[" .. value .. "]") or value
  say(m.title .. " ▸ " .. item.name .. (value ~= "" and (": " .. shown) or ""))
end

local function open_menu(title, items, opts)
  close_menu()
  opts = opts or {}
  st.menu = {
    title = title,
    items = items,
    at = 1,
    editing = #items == 1 and items[1].turn ~= nil,
    settings = opts.settings,
    idle = opts.idle,
    -- A static OSO belongs to the page it was opened on and survives the idle timer; a
    -- non-static one arms that timer and the page change leaves it alone.
    static = opts.static,
    -- (The piano roll's Scale page is the scale's three settings only: see `step_scale_page`.)
    limited = opts.limited,
    page = deckard.state().surface_page,
    used = deckard.now(),
  }
  if opts.settings then deckard.settings_wanted(true) end
  menu_line()
end

-- An item an OSO page would show: the availability the composers apply, so the cursor
-- never rests on a hole and the strip never has to underline nothing.
local function menu_available(item, s)
  local text = item.text and item.text(s) or ""
  return text ~= nil and text ~= "" and text ~= "-"
end

-- The browsing cursor `steps` items along — one notch, one place, as the reference counts
-- them — and never landing on an item a page cannot show: a notch onto a hole carries on in
-- the same direction until something shows, and a turn whose whole run is holes leaves the
-- cursor where it was. The reference steps past what a page cannot show in the same way,
-- and the rig confirms it.
local function menu_step(at, steps, items, s)
  if steps == 0 then return at end
  local dir = steps > 0 and 1 or -1
  local j = clamp(at + steps, 1, #items)
  while j >= 1 and j <= #items and not menu_available(items[j], s) do
    j = j + dir
  end
  if j >= 1 and j <= #items then return j end
  return at
end

local function menu_turn(steps)
  local m = st.menu
  m.used = deckard.now()
  local s = deckard.state()
  if m.editing then
    local item = m.items[m.at]
    if item.turn then item.turn(s, steps, shift()) end
  else
    m.at = menu_step(m.at, steps, m.items, s)
  end
  menu_line()
end

local function menu_press()
  local m = st.menu
  m.used = deckard.now()
  local item = m.items[m.at]
  if item.press then
    item.press(deckard.state())
  elseif item.turn then
    m.editing = not m.editing
  end
  menu_line()
end

-- An item choosing from `list` by its place from 0.
local function list_item(name, list, get, set)
  return {
    name = name,
    text = function(s) return list[get(s) + 1] or "-" end,
    turn = function(s, steps)
      local to = clamp(get(s) + steps, 0, #list - 1)
      if to ~= get(s) then set(to) end
    end,
  }
end

local function grid_menu()
  local function item(name, list, key)
    return list_item(name, list, function(s) return s.grid[key] end, function(to) deckard.grid(key, to) end)
  end
  open_menu("GRID", {
    item("Step", STEP_GRIDS, "step"),
    item("Nudge", NUDGE_GRIDS, "nudge"),
    item("Arrange", ARRANGE_GRIDS, "arrange"),
    item("Perform", PERFORM_GRIDS, "perform"),
  }, { static = true })
end

local function rec_mode_menu()
  local function setting(name, key)
    return {
      name = name,
      text = function(s) return s.settings.values[key] or "-" end,
      turn = function(_, steps) deckard.setting(key, steps) end,
    }
  end
  local function local_number(name, key)
    return {
      name = name,
      text = function() return tostring(st[key]) end,
      turn = function(_, steps) st[key] = clamp(st[key] + steps, 1, 127) end,
    }
  end
  open_menu("REC MODE", {
    setting("Metronome Level", "metronome_volume"),
    setting("Metronome Time", "metronome_ticks"),
    setting("Metronome Auto", "metronome_auto"),
    setting("Count-in", "count_in"),
    setting("Quantize", "quantize"),
    local_number("Default Velocity", "velocity"),
    local_number("Accent Velocity", "accent_velocity"),
    {
      name = "Follow",
      text = function() return st.step_follow and "On" or "Off" end,
      turn = function(s) toggle_follow(s) end,
    },
  }, { settings = true, static = true })
end

local function scale_menu(opts)
  local items = {
    {
      name = "Root Note",
      text = function(s) return oso_root_value(s) or "-" end,
      turn = oso_turn_root,
    },
    {
      name = "Bank",
      text = function(s) return oso_bank_value(s) or "-" end,
      turn = oso_turn_bank,
    },
    {
      name = "Type",
      text = function(s) return oso_scale_type_value(s) or "-" end,
      turn = oso_turn_scale_type,
    },
    {
      name = "Chord Mode",
      text = function() return oso_chord_mode_value() or "-" end,
      turn = oso_turn_chord_mode,
    },
    {
      name = "Chord Type",
      text = function(s) return oso_chord_type_value(s) or "-" end,
      turn = oso_turn_chord_type,
    },
    {
      name = "Mode",
      text = function(s) return oso_layout_value(s, "mode") or "-" end,
      turn = oso_turn_layout("mode"),
    },
    {
      name = "Layout",
      text = function(s) return oso_is_isomorphic(s) and oso_layout_value(s, "layout") or "-" end,
      turn = oso_turn_layout("layout"),
    },
    {
      name = "Type",
      text = function(s) return oso_is_isomorphic(s) and oso_layout_value(s, "type") or "-" end,
      turn = oso_turn_layout("type"),
    },
    {
      name = "Direction",
      text = function(s) return oso_is_isomorphic(s) and oso_layout_value(s, "dir") or "-" end,
      turn = oso_turn_layout("dir"),
    },
  }
  -- The piano roll shows the scale's own three settings and nothing else — root, bank, type —
  -- under one SCALE header, on one page with no counter (the rig's capture, 2026-11-21).
  if opts and opts.limited then
    items = { items[1], items[2], items[3] }
  end
  open_menu("SCALE", items, opts)
end

local function repeat_menu(opts)
  local function setting(key, name)
    return {
      name = name,
      text = function(s) return oso_repeat_text(s, key) or "-" end,
      turn = function(s, steps)
        local k = s.note_repeat.settings[key]
        if k then deckard.note_repeat(key, clamp(k.value + steps * k.step, k.min, k.max)) end
      end,
    }
  end
  local function switch(key, name)
    return {
      name = name,
      text = function(s) return oso_repeat_switch(s, key) or "-" end,
      turn = function(s) deckard.note_repeat(key, not s.note_repeat[key]) end,
    }
  end
  local items
  if st.arp then
    items = {
      setting("type", "Type"), setting("rate", "Rate"), setting("rate_unit", "Unit"), setting("sequence", "Sequence"),
      setting("octaves", "Octaves"), setting("dynamic", "Dynamic"), setting("gate", "Gate"), switch("locked", "Lock"),
      switch("hold", "Hold"),
      { name = "Root Note",
        text = function(s) return oso_root_value(s) or "-" end,
        turn = oso_turn_root },
      { name = "Bank",
        text = function(s) return oso_bank_value(s) or "-" end,
        turn = oso_turn_bank },
      { name = "Type",
        text = function(s) return oso_scale_type_value(s) or "-" end,
        turn = oso_turn_scale_type },
      { name = "Chord Mode",
        text = function() return oso_chord_mode_value() or "-" end,
        turn = oso_turn_chord_mode },
      { name = "Mode",
        text = function(s) return oso_layout_value(s, "mode") or "-" end,
        turn = oso_turn_layout("mode") },
      { name = "Layout",
        text = function(s) return oso_is_isomorphic(s) and oso_layout_value(s, "layout") or "-" end,
        turn = oso_turn_layout("layout") },
      { name = "Type",
        text = function(s) return oso_is_isomorphic(s) and oso_layout_value(s, "type") or "-" end,
        turn = oso_turn_layout("type") },
      { name = "Direction",
        text = function(s) return oso_is_isomorphic(s) and oso_layout_value(s, "dir") or "-" end,
        turn = oso_turn_layout("dir") },
    }
  else
    items = { setting("rate", "Rate"), setting("rate_unit", "Unit"), setting("gate", "Gate"), switch("locked", "Lock"), switch("hold", "Hold") }
  end
  open_menu(st.arp and "ARP" or "NOTE REPEAT", items, opts)
end

local function lock_menu(opts)
  open_menu("LOCK", {
    {
      name = "Morph",
      text = function(s) return s.lock.morph and "On" or "Off" end,
      turn = function(s) deckard.lock("morph", not s.lock.morph) end,
    },
    list_item("Mode", MORPH_MODES, function(s) return s.lock.mode end, function(to) deckard.lock("morph_mode", to) end),
    {
      name = "Time / Grid",
      text = function(s)
        if s.lock.mode == 1 then return MORPH_GRIDS[s.lock.grid + 1] end
        return MORPH_TIMES[s.lock.time + 1]
      end,
      turn = function(s, steps)
        if s.lock.mode == 1 then
          deckard.lock("morph_grid", clamp(s.lock.grid + steps, 0, #MORPH_GRIDS - 1))
        else
          deckard.lock("morph_time", clamp(s.lock.time + steps, 0, #MORPH_TIMES - 1))
        end
      end,
    },
  }, opts)
end

local function swing_menu()
  local function by(steps, fine) return steps * (fine and 0.1 or 1) end
  open_menu("SWING", {
    {
      name = "Master",
      text = function(s) return string.format("%.1f %%", s.swing) end,
      turn = function(s, steps, fine) deckard.swing(s.swing + by(steps, fine)) end,
    },
    {
      name = "Group",
      text = function(s)
        local g = focused_group(s)
        return g and string.format("%.1f %%", g.swing or 0) or "-"
      end,
      turn = function(s, steps, fine)
        local g = focused_group(s)
        if g then deckard.set_swing(s.group, nil, (g.swing or 0) + by(steps, fine)) end
      end,
    },
    {
      name = "Sound",
      text = function(s)
        local x = focused_sound(s)
        return x and string.format("%.1f %%", x.swing or 0) or "-"
      end,
      turn = function(s, steps, fine)
        local x = focused_sound(s)
        if x then deckard.set_swing(s.group, s.sound, (x.swing or 0) + by(steps, fine)) end
      end,
    },
  }, { idle = true })
end

local function tune_menu()
  local function text(c)
    return c and c.tune and string.format("%+.2f st", c.tune) or "no Sampler"
  end
  local function by(steps, fine) return steps * (fine and 0.01 or 1) end
  open_menu("TUNE", {
    {
      name = "Group",
      text = function(s) return text(focused_group(s)) end,
      turn = function(s, steps, fine)
        local g = focused_group(s)
        if g and g.tune then deckard.set_tune(s.group, nil, g.tune + by(steps, fine)) end
      end,
    },
    {
      name = "Sound",
      text = function(s) return text(focused_sound(s)) end,
      turn = function(s, steps, fine)
        local x = focused_sound(s)
        if x and x.tune then deckard.set_tune(s.group, s.sound, x.tune + by(steps, fine)) end
      end,
    },
  }, { idle = true })
end

-- TEMPO: one slot, no header and no sub-label — the reference draws "120.00" and nothing else
-- (`hil/jam-overlay-2026-11-16.md`, OSO_TEMPO). A static OSO: it never arms the idle timer, and
-- the first ENCODER press starts the edit rather than the OSO opening in edit
-- (`overlay-refs.md` §4: GRID, TEMPO, REC MODE, RANDOMIZER and PERFORM FX are the static types).
local function tempo_menu()
  open_menu("Tempo", {
    {
      name = "Tempo",
      text = function(s) return string.format("%.2f", s.tempo) end,
      turn = function(s, steps) deckard.tempo(clamp(s.tempo + steps * (shift() and 0.1 or 1), 20, 300)) end,
    },
  }, { static = true })
  st.menu.editing = false
end

local function perform_menu()
  local function mode_of(s)
    local g = focused_group(s)
    return g and g.perform and g.perform.mode and g.perform.mode - 1 or 0
  end
  open_menu("PERFORM FX", {
    -- The slot is a hole while the group has no Perform FX (nil text): the OSO
    -- page closes instead of showing a default. The status line then reads the
    -- bare item name until the host's add lands in the next frame's view.
    {
      name = "Effect",
      text = function(s)
        local g = focused_group(s)
        if not (g and g.perform) then return nil end
        return PERFORM_MODES[mode_of(s) + 1]
      end,
      turn = function(s, steps)
        local to = clamp(mode_of(s) + steps, 0, #PERFORM_MODES - 1)
        if to ~= mode_of(s) then deckard.perform_mode(deckard.state().group, to + 1) end
      end,
    },
  }, { static = true })
end
-- The Variation page (work-item 35): Maschine's thirteen settings in the page's order,
-- five of them in Humanize, and the note range and chords left out while the pads are not
-- in a keyboard layout. Static: the page stays until SHIFT + Group 5 again or another page.
local VARIATION_MODES = { "Humanize", "Random", "Euclid" }
-- As the app's Division list names them (`layout::channel::DIVISIONS`).
local VARIATION_DIVISIONS = { "Grid", "1/4", "1/8", "1/16", "1/32", "1/8 T", "1/16 T", "1/4 Q", "1/8 Q", "1/16 Q", "Fit Bar" }
local VARIATION_TAILS = { "Equal", "Gauss", "1/2 Gauss" }
local VARIATION_DISTS = { "Equal", "Gauss", "1/2 Gauss", "Fixed" }

local function variation_value(s, key)
  return (s.variation or {})[key]
end

local function variation_note(pitch)
  return NOTE_NAMES[pitch % 12 + 1] .. (math.floor(pitch / 12) - 2)
end

-- Whether `item` shows at all: Humanize keeps to the velocity band and the time shift,
-- and pad mode (no keyboard layout) leaves out the note range and the chords.
local function variation_hidden(s, item)
  local v = s.variation or {}
  if item.key == nil then return false end
  -- Euclid shows its own settings and nothing else; the other modes hide them.
  if (v.mode or 0) == 2 then
    return item.key ~= "mode" and item.key ~= "euclid_steps" and item.key ~= "fills" and item.key ~= "rotate" and item.key ~= "division"
  end
  if item.key == "euclid_steps" or item.key == "fills" or item.key == "rotate" or item.key == "division" then
    return true
  end
  if (v.mode or 0) == 0 then
    return item.key ~= "mode" and item.key ~= "velocity_lo" and item.key ~= "velocity_hi" and item.key ~= "time_shift"
  end
  if not v.keyboard then
    return item.key == "note_lo" or item.key == "note_hi" or item.key == "note_count"
  end
  return false
end

local function variation_menu()
  local function step(key, lo, hi, by, fine)
    return function(s, steps, shift_held)
      local v = variation_value(s, key)
      if v == nil then return end
      deckard.variation(key, clamp(v + steps * ((shift_held and fine) or by), lo, hi))
    end
  end
  local function pick(key, list)
    return function(s, steps)
      local v = variation_value(s, key) or 0
      local to = clamp(v + steps, 0, #list - 1)
      if to ~= v then deckard.variation(key, to) end
    end
  end
  local function number(key, name, section, turn, fmt)
    return {
      key = key,
      name = name,
      section = section,
      text = function(s)
        local v = variation_value(s, key)
        if v == nil then return "-" end
        return fmt and fmt(v) or tostring(math.floor(v + 0.5))
      end,
      turn = turn,
    }
  end
  local function choice(key, name, section, list)
    return {
      key = key,
      name = name,
      section = section,
      text = function(s) return list[(variation_value(s, key) or 0) + 1] or "-" end,
      turn = pick(key, list),
    }
  end
  local function percent(v) return string.format("%d %%", math.floor(v + 0.5)) end
  local items = {
    {
      key = "mode",
      name = "Mode",
      text = function(s) return VARIATION_MODES[(variation_value(s, "mode") or 0) + 1] or "-" end,
      turn = function(s, steps)
        local v = variation_value(s, "mode") or 0
        local to = clamp(v + steps, 0, #VARIATION_MODES - 1)
        if to ~= v then deckard.variation("mode", to) end
      end,
    },
    -- Apply is the page's button, not a value: the reference draws it with no sub-label.
    { key = nil, name = "Apply", text = function() return "Apply" end, sub = false,
      press = function() deckard.apply_variation() end },
    number("probability", "Probability", "PROBABILITY", step("probability", 10, 100, 10, 1), percent),
    number("note_lo", "Note Lo", "NOTE RANGE", step("note_lo", 0, 127, 1, 1), variation_note),
    number("note_hi", "Note Hi", "NOTE RANGE", step("note_hi", 0, 127, 1, 1), variation_note),
    number("velocity_lo", "Velocity Lo", "VELOCITY RANGE", step("velocity_lo", 0, 127, 1, 1)),
    number("velocity_hi", "Velocity Hi", "VELOCITY RANGE", step("velocity_hi", 0, 127, 1, 1)),
    number("note_count", "Note Count", "CHORDS", step("note_count", 1, 6, 1, 1)),
    number("steps", "Steps", "NOTE LENGTH", step("steps", 1, 6, 1, 1), function(v) return string.format("%.1f", v) end),
    number("time_shift", "Step", "TIME SHIFT", step("time_shift", 0, 50, 5, 1), function(v) return "± " .. percent(v) end),
    choice("dist_note_count", "Note Count", "DISTRIBUTIONS", VARIATION_DISTS),
    choice("dist_notes", "Notes", "DISTRIBUTIONS", VARIATION_TAILS),
    choice("dist_note_length", "Note Length", "DISTRIBUTIONS", VARIATION_DISTS),
    -- DECKARD's own mode: the generator's Euclidean settings, which the reference's page
    -- does not have (recorded in docs/maschine-jam.md's deviation table).
    number("euclid_steps", "Steps", "EUCLID", step("euclid_steps", 1, 32, 1, 1)),
    number("fills", "Fills", "EUCLID", step("fills", 1, 32, 1, 1)),
    number("rotate", "Rotate", "EUCLID", step("rotate", 0, 31, 1, 1)),
    choice("division", "Division", "EUCLID", VARIATION_DIVISIONS),
  }
  for _, item in ipairs(items) do
    local text = item.text
    item.text = function(s)
      if variation_hidden(s, item) then return "-" end
      return text(s)
    end
  end
  open_menu("Variation", items, { static = true })
end

-- ---- the OSO page ---------------------------------------------------------------
-- The focused page as structured slots for the viewer strip. One slot per setting:
-- `{ label, value, sub, group }`, where `label` is the stable parameter key (e.g.
-- `RootNote`), `value` its display text, `sub` the transcribed third-row sub-label
-- (`nil` where the reference leaves the row blank), and `group` the spanning header
-- (`nil` where the reference shows none). Unavailable settings are holes (`false` in
-- `slots`, never a zero-length label), so focus stepping skips them and the KEYBOARD
-- second page exists only while the layout is isomorphic. `page`/`pages` are the
-- 1-based `n/N` counter (`pages` is 1 for a single-page type, so no counter shows).
-- `focus` is the script's cursor on every page (0-based, holes counted) and `editing`
-- whether the focused slot is being changed: the strip draws those and nothing else, so
-- there is one cursor, never two.
--
-- The builders below assemble pages from the helpers above ("the OSO values"), the
-- same functions the status menus read: one composer for the status line and the
-- page. Pad layout is not hardcoded here: the four
-- values come from the viewer's settings store via
-- `deckard.state().settings.values` (`jam_keyboard_layout`, `jam_iso_layout`,
-- `jam_iso_type`, `jam_iso_dir`), written through `deckard.setting` by the viewer.
-- A missing key is a hole. Never NI's plist.

-- (Value helpers live above, beside the menus: see "the OSO values".)
-- A filled slot, or `false` (a hole) where `value` is unavailable.
local function oso_slot(label, value, sub, group)
  if value == nil or value == "" then return false end
  return { label = label, value = value, sub = sub, group = group }
end
-- SCALE: one page of nine (five scale/chord plus four pad-layout).
local function scale_oso_slots(s)
  -- PAD LAYOUT detail past the mode is isomorphic-only: Standard leaves holes.
  local iso = oso_is_isomorphic(s)
  return {
    oso_slot("RootNote", oso_root_value(s), "Root Note", "SCALE"),
    oso_slot("ScaleBank", oso_bank_value(s), "Bank", "SCALE"),
    oso_slot("Scale", oso_scale_type_value(s), "Type", "SCALE"),
    oso_slot("ChordMode", oso_chord_mode_value(), "Mode", "CHORD"),
    oso_slot("CurrentChordType", oso_chord_type_value(s), "Type", "CHORD"),
    oso_slot("KeyboardLayout", oso_layout_value(s, "mode"), OSO_LAYOUT_SUB.mode, "PAD LAYOUT"),
    oso_slot("IsomorphicKeyboardLayout", iso and oso_layout_value(s, "layout") or nil, OSO_LAYOUT_SUB.layout, "PAD LAYOUT"),
    oso_slot("IsomorphicType", iso and oso_layout_value(s, "type") or nil, OSO_LAYOUT_SUB.type, "PAD LAYOUT"),
    oso_slot("IsomorphicDirection", iso and oso_layout_value(s, "dir") or nil, OSO_LAYOUT_SUB.dir, "PAD LAYOUT"),
  }
end

-- SCALE: the reference's two pages, eight then one. The cursor decides which page shows,
-- as the ARP's does: the ninth slot is the layout's direction, which exists only while the
-- keyboard layout is isomorphic, so page 2 exists only then. There is no page of its own
-- for the keyboard view — the reference opens this OSO on an encoder touch, and nothing
-- else draws a strip there.
local SCALE_PAGE_ONE = 8

local function scale_page_count(s)
  return oso_is_isomorphic(s) and 2 or 1
end

local function tempo_oso_page(s)
  local m = st.menu
  return {
    title = "Tempo",
    page = 1,
    pages = 1,
    slots = { { value = string.format("%.2f", s.tempo) } },
    focus = 0,
    editing = m ~= nil and m.editing == true,
  }
end

local function scale_oso_page(s)
  local m = st.menu
  local last = scale_page_count(s) == 2 and SCALE_PAGE_ONE + 1 or SCALE_PAGE_ONE
  -- The cursor as it is, even on an unavailable item: the status line names the same one,
  -- and the strip underlines nothing rather than a slot the encoder is not on.
  local at = m and clamp(m.at or 1, 1, last) or 1
  local n = at > SCALE_PAGE_ONE and 2 or 1
  local start = n == 1 and 1 or SCALE_PAGE_ONE + 1
  local all = scale_oso_slots(s)
  local slots = {}
  for i = start, start + (n == 1 and SCALE_PAGE_ONE or 1) - 1 do slots[#slots + 1] = all[i] end
  local editing = m ~= nil and m.editing == true
  return { title = "Scale", page = n, pages = scale_page_count(s), slots = slots, focus = at - start, editing = editing }
end

-- ARP: seventeen slots in three pages of 8 / 7 / 2 (the overlay inventory).
-- Page 1 is MAIN plus RHYTHM plus OTHER, page 2 Hold plus SCALE plus CHORD plus
-- PAD LAYOUT's first half, page 3 the layout's second half with no headers.
local function arp_oso_all(s)
  local iso = oso_is_isomorphic(s)
  return {
    oso_slot("ArpType", oso_repeat_text(s, "type"), "Type", "MAIN"),
    oso_slot("ArpRate", oso_repeat_text(s, "rate"), "Rate", "RHYTHM"),
    oso_slot("ArpUnit", oso_repeat_text(s, "rate_unit"), "Unit", "RHYTHM"),
    oso_slot("ArpSequence", oso_repeat_text(s, "sequence"), "Sequence", "RHYTHM"),
    oso_slot("ArpOctaves", oso_repeat_text(s, "octaves"), "Octaves", "RHYTHM"),
    oso_slot("ArpDynamic", oso_repeat_text(s, "dynamic"), "Dynamic", "RHYTHM"),
    oso_slot("ArpGate", oso_repeat_text(s, "gate"), "Gate", "RHYTHM"),
    oso_slot("ArpLock", oso_repeat_switch(s, "locked"), "Lock", "OTHER"),
    oso_slot("ArpHold", oso_repeat_switch(s, "hold"), "Hold", nil),
    oso_slot("RootNote", oso_root_value(s), "Root Note", "SCALE"),
    oso_slot("ScaleBank", oso_bank_value(s), "Bank", "SCALE"),
    oso_slot("Scale", oso_scale_type_value(s), "Type", "SCALE"),
    oso_slot("ChordMode", oso_chord_mode_value(), "Mode", "CHORD"),
    oso_slot("KeyboardLayout", oso_layout_value(s, "mode"), OSO_LAYOUT_SUB.mode, "PAD LAYOUT"),
    oso_slot("IsomorphicKeyboardLayout", iso and oso_layout_value(s, "layout") or nil, OSO_LAYOUT_SUB.layout, "PAD LAYOUT"),
    oso_slot("IsomorphicType", iso and oso_layout_value(s, "type") or nil, OSO_LAYOUT_SUB.type, nil),
    oso_slot("IsomorphicDirection", iso and oso_layout_value(s, "dir") or nil, OSO_LAYOUT_SUB.dir, nil),
  }
end

local ARP_PAGE_SIZES = { 8, 7, 2 }

local function arp_oso_page(s, n, at)
  local all = arp_oso_all(s)
  local start = 1
  for i = 1, n - 1 do start = start + ARP_PAGE_SIZES[i] end
  local slots = {}
  for i = start, start + ARP_PAGE_SIZES[n] - 1 do slots[#slots + 1] = all[i] end
  local title = st.arp and "Arpeggiator" or "Note Repeat"
  -- The script's cursor within this page (`at` is 1-based over the flat seventeen),
  -- 0-based here, and whether it is being changed.
  local m = st.menu
  local focus = clamp(at or start, start, start + ARP_PAGE_SIZES[n] - 1) - start
  local editing = m ~= nil and m.editing == true
  return { title = title, page = n, pages = 3, slots = slots, focus = focus, editing = editing }
end

-- Which ARP page holds global slot `at` (1-based into the flat seventeen).
local function arp_page_of(at)
  local start = 1
  for n, size in ipairs(ARP_PAGE_SIZES) do
    if at >= start and at < start + size then return n end
    start = start + size
  end
  return 3
end

-- A generic menu as one page (title kept as the scripts name it for the status bar).
local function generic_oso_page(s)
  local m = st.menu
  local slots = {}
  for _, item in ipairs(m.items) do
    local value = item.text and item.text(s) or ""
    if value == nil or value == "" or value == "-" then
      slots[#slots + 1] = false
    else
      slots[#slots + 1] = { label = item.name, value = value, sub = item.name, group = m.title }
    end
  end
  -- Items and slots line up one to one (holes included), so the menu's `at` is the
  -- page's cursor, 0-based here; the bracket follows the menu's editing flag.
  local at = clamp(m.at or 1, 1, math.max(#m.items, 1))
  return { title = m.title, page = 1, pages = 1, slots = slots, focus = at - 1, editing = m.editing == true }
end

-- The piano roll's Scale page: the three settings the piano roll edits, under one SCALE header.
-- One page, no counter, no chord or pad-layout slots (`hil/strip-window-2026-11-21.md`).
-- The Variation page's pages: Humanize is one (five settings), Random is two in a
-- keyboard layout (eight and five) and one in pad mode, which drops the note range and
-- the chords (the MK3 manual's pad layout: probability, velocity, time shift, length).
local function variation_sizes(s)
  local v = s.variation or {}
  if (v.mode or 0) == 0 then return { 5 } end
  if (v.mode or 0) == 2 then return { 6 } end
  if v.keyboard then return { 8, 5 } end
  return { 8 }
end

local function variation_oso_page(s)
  local m = st.menu
  local shown = {}
  for i = 1, #m.items do
    if menu_available(m.items[i], s) then shown[#shown + 1] = m.items[i] end
  end
  local sizes = variation_sizes(s)
  local pages = #sizes
  -- The cursor's place among the settings shown (the menu counts every item, holes
  -- included), then which page that place falls on.
  local at = 0
  local seen = 0
  for i = 1, #m.items do
    if menu_available(m.items[i], s) then
      seen = seen + 1
      if i >= (m.at or 1) then at = seen break end
    end
  end
  at = math.max(at, seen, 1)
  local n = 1
  local start = 1
  for i = 1, pages do
    if at >= start and at < start + sizes[i] then n = i end
    start = start + sizes[i]
  end
  start = 1
  for i = 1, n - 1 do start = start + sizes[i] end
  local slots = {}
  for i = start, start + sizes[n] - 1 do
    local item = shown[i]
    if item == nil then slots[#slots + 1] = false else
      -- (`item.sub == false`: a button, which the reference draws with no sub-label.)
      local sub = item.name
      if item.sub == false then sub = nil end
      slots[#slots + 1] = {
        label = item.name,
        value = item.text(s),
        sub = sub,
        group = item.section,
      }
    end
  end
  -- The bare name: the host draws the `n/N` counter itself (`jam_strip::counter`), as it does
  -- for the arpeggiator's three pages. Putting it in the title doubles it.
  local title = (s.variation or {}).mode == 2 and "Euclid" or "Variation"
  return {
    title = title,
    page = n,
    pages = pages,
    slots = slots,
    focus = clamp(at - start, 0, sizes[n] - 1),
    editing = m.editing == true,
  }
end

local function step_scale_page(s)
  local m = st.menu
  local slots = {}
  for _, item in ipairs(m.items) do
    local value = item.text and item.text(s) or ""
    if value == nil or value == "" or value == "-" then
      slots[#slots + 1] = false
    else
      slots[#slots + 1] = { label = item.name, value = value, sub = item.name, group = "SCALE" }
    end
  end
  local at = clamp(m.at or 1, 1, math.max(#m.items, 1))
  return { title = "Scale", page = 1, pages = 1, slots = slots, focus = at - 1, editing = m.editing == true }
end

-- The focused page: the menu's page while a menu is open, else the keyboard view's.
-- Browsing shows the library panel, which has no strip page. Every page carries the
-- script's cursor (`focus`, 0-based, holes counted) and its editing flag: the script
-- owns the ENCODER press and its turns on menus and tabs alike, so the strip draws one
-- cursor and there is never a second one to drift from it.
local function build_oso(s)
  if st.browser then return nil end
  if st.menu then
    local t = st.menu.title
    local page
    if t == "Tempo" then page = tempo_oso_page(s)
    elseif t == "Variation" then page = variation_oso_page(s)
    elseif t == "SCALE" then page = st.menu.limited and step_scale_page(s) or scale_oso_page(s)
    elseif t == "ARP" or t == "NOTE REPEAT" then
      if not st.arp then page = generic_oso_page(s)
      else
        local at = clamp(st.menu.at, 1, 17)
        page = arp_oso_page(s, arp_page_of(at), at)
      end
    else page = generic_oso_page(s) end
    return page
  end
  return nil
end

-- Publish the focused page so the host can read it without Lua, mirroring `leds`.
-- An empty page clears a stale one (closed menu, left keyboard view).
local function publish_oso(s)
  if deckard.oso == nil then return end
  local page = build_oso(s)
  if page == nil then
    deckard.oso({ title = "", page = 1, pages = 1, slots = {} })
    return
  end
  deckard.oso(page)
end
-- ---- the library ----------------------------------------------------------------------

local function browser_line()
  local b = st.browser
  if not b then return end
  local lib = deckard.state().browser
  if not lib then return end
  local kind = KINDS[lib.kind] or "?"
  local text
  if b.section == "kind" then
    text = b.user_place and ("Content: " .. (lib.user and "User" or "Factory")) or ("Type of file: " .. kind)
  elseif b.section == "favorites" then
    text = "Favorites: " .. (lib.favorites and "On" or "Off")
  elseif b.section == "results" then
    local r = lib.results[lib.focus]
    text = string.format("%d/%d %s%s", #lib.results == 0 and 0 or lib.focus, #lib.results, r and r.name or "(none)", r and r.favorite and " *" or "")
  else
    local a = lib.attributes[b.section]
    local name = ({ "Types", "Sub-types", "Modes" })[b.section]
    if b.section == 3 and lib.kind <= 3 then name = "Sub-sub-types" end
    text = name .. ": " .. ((a and a.chosen and a.values[a.chosen]) or "All")
  end
  say("LIBRARY " .. kind .. " ▸ " .. text)
end

local function browser_turn(steps)
  local b, s = st.browser, deckard.state()
  local lib = s.browser
  if not lib then return end
  if b.section == "kind" then
    if b.user_place then
      if steps < 0 then b.user_place = false end
    elseif lib.kind + steps > #KINDS then
      b.user_place = true
    else
      deckard.browse_kind(clamp(lib.kind + steps, 1, #KINDS))
    end
  elseif b.section == "results" then
    deckard.browse_focus(steps * (shift() and 10 or 1))
  elseif type(b.section) == "number" and not lib.busy then
    local a = lib.attributes[b.section]
    if a and #a.values > 0 then
      local at = clamp((a.chosen or 0) + steps, 0, #a.values)
      deckard.browse_attribute(b.section, at > 0 and at or nil)
    end
  end
end

local function browser_press()
  local b, s = st.browser, deckard.state()
  local lib = s.browser
  if not lib then return end
  if b.section == "results" then
    if shift() then deckard.browse_set_favorite() else deckard.browse_load() end
  elseif b.section == "favorites" then
    deckard.browse_favorites()
  elseif b.section == "kind" and b.user_place then
    deckard.browse_user(not lib.user)
  else
    -- (Filters apply as they're turned: pressing goes on to what they found.)
    b.section = "results"
  end
end

-- The D-pad, while the library has it: true if it took the press.
local function browser_dpad(name)
  local b = st.browser
  if not b then return false end
  local lib = deckard.state().browser
  if shift() then
    if lib and lib.busy and (name == "LEFT" or name == "RIGHT") then return true end
    if name == "LEFT" then
      -- Reset the filters, keeping them for SHIFT + right.
      if lib then
        b.saved = {}
        for a = 1, 3 do b.saved[a] = lib.attributes[a] and lib.attributes[a].chosen end
      end
      for a = 1, 3 do deckard.browse_attribute(a, nil) end
      deckard.browse_product(nil)
      b.section = "kind"
    elseif name == "RIGHT" and b.saved then
      for a = 1, 3 do deckard.browse_attribute(a, b.saved[a]) end
    elseif name == "UP" or name == "DOWN" then
      deckard.browse_focus(name == "UP" and -1 or 1)
      deckard.browse_load()
    end
    return true
  end
  local filters = { "kind", 1, 2, 3 }
  if name == "RIGHT" then
    b.section = "results"
  elseif name == "LEFT" then
    if b.section == "results" or b.section == "favorites" then b.section = "kind" end
  elseif b.section == "results" then
    if name == "UP" then b.section = "favorites" end
  elseif b.section == "favorites" then
    if name == "DOWN" then b.section = "results" end
  else
    for i, f in ipairs(filters) do
      if f == b.section then
        b.section = filters[clamp(i + (name == "DOWN" and 1 or -1), 1, #filters)]
        break
      end
    end
  end
  return true
end

local function toggle_browser()
  if st.browser then
    st.browser = nil
    deckard.library(false)
    say("Library closed")
  else
    close_menu()
    st.browser = { section = "kind", user_place = false }
    deckard.library(true)
  end
end

-- ---- what the strips do ---------------------------------------------------------------

-- The channel strip `n` works on: a group, and a sound if they're sounds.
local function strip_channel(s, n)
  if st.scope == "sounds" then
    local g = focused_group(s)
    local sound = st.sound_page * 8 + n
    return s.group, sound, g and g.sounds[sound]
  end
  local group = st.group_bank * 8 + n
  return group, nil, s.groups[group]
end

-- Strip `n`'s value (0..1), its colour and whether it reads from the middle; nil with nothing
-- to control.
local function strip_value(s, n)
  local mode = st.strip
  if mode == "control" or mode == "macro" then
    local knob = s.control.knobs[n]
    if not knob then return nil end
    local g = focused_group(s)
    return knob.value, g and g.palette or WHITE, false
  end
  if mode == "perform" then
    local g = focused_group(s)
    if not (g and g.perform) then return nil end
    return g.perform.pos, g.palette, false
  end
  local _, _, c = strip_channel(s, n)
  if not c then return nil end
  if mode == "level" then
    return deckard.db_to_level(c.level), c.palette, false
  elseif mode == "pan" then
    return (c.pan + 1) / 2, c.palette, true
  elseif mode == "aux" then
    return c.aux[st.aux], c.palette, false
  elseif mode == "tune" then
    if not c.tune then return nil end
    return (c.tune + 36) / 72, c.palette, true
  elseif mode == "swing" then
    return c.swing / 100, c.palette, false
  end
  return nil
end

-- Strip `n` set to `v` (0..1).
local function strip_set(s, n, v)
  local mode = st.strip
  if mode == "control" or mode == "macro" then
    local knob = s.control.knobs[n]
    if knob then deckard.turn_knob(n, v - knob.value) end
    return
  end
  local group, sound, c = strip_channel(s, n)
  if not c then return end
  if mode == "level" then
    deckard.set_level(group, sound, deckard.level_to_db(v))
  elseif mode == "pan" then
    deckard.set_pan(group, sound, v * 2 - 1)
  elseif mode == "aux" then
    deckard.set_send(group, sound, st.aux, v)
  elseif mode == "tune" then
    local semis = v * 72 - 36
    deckard.set_tune(group, sound, shift() and semis or math.floor(semis + 0.5))
  elseif mode == "swing" then
    deckard.set_swing(group, sound, v * 100)
  end
end

-- Strip `n` back to its default (a double tap).
local function strip_reset(s, n)
  local mode = st.strip
  if mode == "control" or mode == "macro" then
    deckard.reset_knob(n)
    return
  end
  local group, sound, c = strip_channel(s, n)
  if not c then return end
  if mode == "level" then
    deckard.set_level(group, sound, 0)
  elseif mode == "pan" then
    deckard.set_pan(group, sound, 0)
  elseif mode == "aux" then
    deckard.set_send(group, sound, st.aux, 0)
  elseif mode == "tune" then
    deckard.set_tune(group, sound, 0)
  elseif mode == "swing" then
    deckard.set_swing(group, sound, 0)
  end
end

-- Notes mode: strip `n`'s notes, low to high.
local function strum_notes(s, n)
  local set = st.notes.sets[st.notes.mode][n] or {}
  local degrees = {}
  for d in pairs(set) do degrees[#degrees + 1] = d end
  table.sort(degrees)
  local base = keyboard_base(s) + 12
  local out = {}
  for _, d in ipairs(degrees) do
    local note = degree_note(s, base, d)
    if note >= 0 and note <= 127 then out[#out + 1] = note end
  end
  return out
end

local function strum_stop(key)
  local playing = st.notes.sounding[key]
  if not playing then return end
  st.notes.sounding[key] = nil
  for _, p in ipairs(playing.pitches) do deckard.strip_note(playing.sound, p, playing.velocity, false) end
end

local function strum(s, key, n, pos)
  local notes = strum_notes(s, n)
  if #notes == 0 then return end
  local note = notes[math.min(#notes, math.floor(pos * #notes) + 1)]
  local playing = st.notes.sounding[key]
  if playing and playing.note == note then return end
  strum_stop(key)
  local velocity = st.velocity
  local pitches = chord_of(s, note)
  st.notes.sounding[key] = { note = note, sound = s.sound, pitches = pitches, velocity = velocity }
  for _, p in ipairs(pitches) do deckard.strip_note(s.sound, p, velocity, true) end
end

local function set_strip(mode)
  st.strip = mode
  if mode == "control" then
    deckard.show_plugins(true)
  elseif mode == "macro" then
    deckard.show_plugins(false)
    deckard.page_group(4)
  end
end

-- ---- pressing things ------------------------------------------------------------------

local function tap()
  local now = deckard.now()
  if #st.taps > 0 and now - st.taps[#st.taps] > TAP_RESET then st.taps = {} end
  st.taps[#st.taps + 1] = now
  if #st.taps > 5 then table.remove(st.taps, 1) end
  if #st.taps >= 2 then
    local beat = (st.taps[#st.taps] - st.taps[1]) / (#st.taps - 1)
    if beat > 0 then deckard.tempo(math.floor(60 / beat * 100 + 0.5) / 100) end
  end
end

-- DUPLICATE: the first press takes the source; each later press copies it there and the copy
-- is the source (manual 7.5).
local function duplicate(kind, group, at, copy)
  local now = deckard.now()
  local d = st.dup
  if d and d.kind == kind and d.group == group then
    if d.at ~= at then
      copy(d.at, at)
      st.dup.at = at
      st.dup_flash = { kind = kind, group = group, at = at, started = now, until_at = now + DUP_FLASH }
    end
  else
    st.dup = { kind = kind, group = group, at = at }
    st.dup_flash = nil
  end
end

local function dup_is(kind, group, at)
  local d = st.dup
  return d ~= nil and d.kind == kind and d.group == group and d.at == at
end

local function dup_color(palette)
  return palette == DUP_COLOR and DUP_ALT or DUP_COLOR
end

local function dup_flash_is(kind, group, at)
  local f = st.dup_flash
  return f ~= nil and f.kind == kind and f.group == group and f.at == at and deckard.now() < f.until_at
end

local function dup_flash_on()
  local f = st.dup_flash
  return f ~= nil and math.floor(math.max(0, deckard.now() - f.started) * 8) % 2 == 0
end

-- A sound's pad, while the matrix shows the sounds.
local function sound_action(s, n)
  local g = focused_group(s)
  if not g or n > #g.sounds then return end
  if active("MUTE") then
    deckard.mute_sound(n)
  elseif active("SOLO") then
    deckard.solo_sound(n)
  elseif active("SELECT") then
    deckard.focus_sound(n)
  else
    -- A channel mode's button: the strips show this sound's eight (manual 8.1.1.1).
    deckard.focus_sound(n)
    st.scope = "sounds"
    st.sound_page = (n - 1) // 8
    local name = mode_held()
    if name == "CONTROL" or name == "MACRO" then deckard.level(3) end
  end
end

-- Which of a group's patterns is in place `place` of its column (a place can be empty):
-- its number in the group's list, and the pattern.
local function pattern_in(group, place)
  for i, pattern in ipairs(group.patterns) do
    if pattern.slot == place then return i, pattern end
  end
end

local function press_project(s, col, row)
  local g = st.group_bank * 8 + col
  local group = s.groups[g]
  if not group then return end
  local place = st.pattern_row + row
  local p = pattern_in(group, place)
  if active("CLEAR") then
    if p then deckard.delete_pattern(g, p) end
  elseif active("DUPLICATE") then
    if p or (st.dup and st.dup.kind == "pattern" and st.dup.group == g) then
      duplicate("pattern", g, place, function(from, to) deckard.copy_pattern(g, from, to) end)
    end
  elseif not p then
    -- An unlit pad makes a pattern there (manual 6.1.3).
    if g ~= s.group and not s.keep_focus then deckard.focus_group(g) end
    deckard.new_pattern(g, place)
  elseif group.scene_pattern == p then
    deckard.scene_pattern(g, nil)
  elseif g ~= s.group and s.keep_focus then
    deckard.scene_pattern(g, p)
  else
    if g ~= s.group then deckard.focus_group(g) end
    deckard.pick_pattern(p)
  end
end

local function press_pad_view(s, col, row)
  local n = sound_at(col, row)
  if not n then return end
  local g = focused_group(s)
  if not g or n > #g.sounds then return end
  if active("CLEAR") then
    deckard.reset_sound(n)
  elseif active("DUPLICATE") then
    duplicate("sound", s.group, n, function(from, to) deckard.copy_sound(from, to) end)
  else
    if g.sounds[n].loop_mode then deckard.toggle_audio_loop(s.group, n) end
    -- (Unless the pads' Focus mode is Pinned: the app's, its Pad view's On Focus.)
    if not s.focus_pinned then deckard.focus_sound(n) end
  end
end

-- A step in or out. (A lane of another sound: the step is that sound's, and the focus stays.)
function hold.toggle(s, sound, at, length)
  if sound ~= s.sound then deckard.focus_sound(sound) end
  deckard.step(at, length, step_velocity())
  if sound ~= s.sound then deckard.focus_sound(s.sound) end
end

-- An empty step goes in as it's pressed; one with a note comes out when it's let go, unless
-- it was held to set its velocity.
local function press_step(s, col, row)
  local sound, index = step_cell(s, col, row)
  local at = step_at(s, index)
  local g = focused_group(s)
  if not g or sound > #g.sounds or not step_in_pattern(s, at) then return end
  local length = step_ticks(s)
  local empty = not note_in(s, sound, at, length)
  st.step_held[pad_key(col, row)] = { since = deckard.now(), sound = sound, at = at, length = length, col = col, row = row, added = empty }
  if empty then hold.toggle(s, sound, at, length) end
end

function hold.release(col, row)
  local key = pad_key(col, row)
  local h = st.step_held[key]
  if not h then return end
  st.step_held[key] = nil
  if not h.added and not h.edited and deckard.now() - h.since < hold.TIME then
    hold.toggle(deckard.state(), h.sound, h.at, h.length)
  end
end

-- With a step held, a velocity pad sets its velocity.
function hold.press(s, col, row)
  local h = hold.current()
  local i = h and hold.pad(col, row, h)
  if not i then return false end
  hold.select(s, h)
  deckard.events("velocity_to", hold.velocity(i))
  h.edited = true
  return true
end

local function press_roll(s, col, row)
  local note = roll_note(s, row)
  if note < 0 or note > 127 then return end
  local at = step_at(s, st.step_page * 8 + col - 1)
  if not step_in_pattern(s, at) then return end
  deckard.step_notes(at, step_ticks(s), step_velocity(), { note })
end

local function press_length(s, col, row)
  deckard.pattern_length(pad_key(col, row) * bar_ticks(s))
end

local function press_lock(s, col, row)
  local slot = pad_key(col, row)
  if active("CLEAR") then
    if s.lock.slots[slot] then deckard.lock("delete_slot", slot) end
  else
    deckard.lock("slot", slot)
  end
end

local function press_notes(_, col, row)
  local set = st.notes.sets[st.notes.mode][col]
  local d = st.notes.low + (8 - row)
  set[d] = (not set[d]) or nil
end

local VIEW_PRESS = {
  song = press_project,
  pad = press_pad_view,
  step = press_step,
  roll = press_roll,
  length = press_length,
  lock = press_lock,
  notes = press_notes,
}

-- SHIFT + the top row: what's printed over it.
local function shift_pad(col, row)
  if row ~= 1 then return end
  if col == 1 then deckard.edit("undo_step")
  elseif col == 2 then deckard.edit("redo_step")
  elseif col == 3 then deckard.events("quantize", 0)
  elseif col == 4 then deckard.events("quantize_half", 0)
  elseif col == 5 then deckard.events("transpose", -1)
  elseif col == 6 then deckard.events("transpose", 1)
  elseif col == 7 then deckard.events("transpose", -12)
  elseif col == 8 then deckard.events("transpose", 12)
  end
end

-- GRID held: the four common step grids.
local function pick_step_grid(n)
  if n >= 1 and n <= 4 then deckard.grid("step", n + 1) end
end

function M.pad(col, row, down)
  st.pressed[pad_key(col, row)] = down or nil
  if not down then
    hold.release(col, row)
    return
  end
  local s = deckard.state()
  if shift() then
    shift_pad(col, row)
    return
  end
  local n = sound_at(col, row)
  if held("GRID") then
    if n then pick_step_grid(n) end
    return
  end
  if sounds_shown() then
    if n then sound_action(s, n) end
    return
  end
  if st.view == "step" and hold.press(s, col, row) then return end
  local press = VIEW_PRESS[st.view]
  if press then press(s, col, row) end
end

local function scene_button(s, n)
  if held("STEP") then
    if n == 1 or n == 4 or n == 8 then
      st.lanes = n
      st.step_page = 0
      st.step_used = true
    end
    return
  end
  if held("NOTES") then
    if n <= 3 then
      st.notes.mode = n
      st.notes_used = true
      say("Notes: " .. NOTES_MODES[n])
    end
    return
  end
  if held("GRID") then
    pick_step_grid(n)
    return
  end
  if shift() then
    -- A bank of eight scenes: the ones there are, and the place after them.
    local first = (n - 1) * 8
    if first <= #s.scenes then
      st.scene_bank = first
      deckard.show_scenes(first + 1)
    end
    return
  end
  if st.view == "step" or st.view == "roll" then
    st.step_page = clamp(n - 1, 0, parts(s) - 1)
    return
  end
  local sc = st.scene_bank + n
  local exists = s.scenes[sc] ~= nil
  if active("CLEAR") then
    if exists then deckard.delete_scene(sc) end
  elseif active("DUPLICATE") then
    if exists or (st.dup and st.dup.kind == "scene" and sc == #s.scenes + 1) then
      duplicate("scene", 0, sc, function(from, to) deckard.copy_scene(from, to) end)
    end
  elseif exists then
    deckard.focus_scene(sc)
  elseif sc == #s.scenes + 1 then
    deckard.scene_edit("create")
  end
end

local function group_button(s, i)
  if shift() then
    if i == 1 then
      toggle_follow(s)
    elseif i == 5 then
      -- VARIATION: the focused sound's Groove ▸ Variation, on the strips, and its
      -- settings on the OSO (work-item 35: static, as the reference has it). The second
      -- press closes it, as GRID's does. (The menu's title stays `Variation` whichever
      -- mode it shows, so Euclid's page closes here too.)
      if st.menu and st.menu.title == "Variation" then
        close_menu()
        return
      end
      st.strip = "control"
      deckard.groove_page(2)
      variation_menu()
      say("Variation")
    elseif i == 7 then
      deckard.file("save")
    end
    return
  end
  local g = st.group_bank * 8 + i
  if g > #s.groups then
    if g ~= #s.groups + 1 then return end
    if active("DUPLICATE") then
      if st.dup and st.dup.kind == "group" then
        duplicate("group", 0, g, function(from, to) deckard.copy_group(from, to) end)
      end
    elseif not (active("MUTE") or active("SOLO") or active("CLEAR")) then
      deckard.add_group()
    end
    return
  end
  if active("CLEAR") then
    deckard.delete_group(g)
  elseif active("DUPLICATE") then
    duplicate("group", 0, g, function(from, to) deckard.copy_group(from, to) end)
  elseif active("MUTE") then
    deckard.mute_group(g)
  elseif active("SOLO") then
    deckard.solo_group(g)
  else
    deckard.focus_group(g)
    local name = mode_held()
    if name then
      st.scope = "groups"
      if name == "CONTROL" or name == "MACRO" then deckard.level(2) end
    end
  end
end

local function move_group_bank(s, by)
  local to = st.group_bank + by
  if to >= 0 and to * 8 <= #s.groups then st.group_bank = to end
end


local function dpad(s, name)
  if browser_dpad(name) then
    browser_line()
    return
  end
  -- CONTROL held: up and down step through the plug-ins, past the last to the "+".
  if held("CONTROL") then
    if name == "UP" then deckard.slot(-1) elseif name == "DOWN" then deckard.slot(1) end
    return
  end
  if name == "LEFT" or name == "RIGHT" then
    move_group_bank(s, name == "LEFT" and -1 or 1)
    return
  end
  local by = name == "UP" and -1 or 1
  if st.view == "song" then
    -- A press moves a whole page of eight rows, as the hardware does. It is not clamped to the
    -- project's own rows: an empty page is where you add clips, so paging into one is the point.
    st.pattern_row = math.max(0, st.pattern_row + by * 8)
  elseif st.view == "keyboard" then
    st.octave = clamp(st.octave - by, -5, 4)
  elseif st.view == "roll" then
    st.roll_low = math.max(-48, st.roll_low - by)
  elseif st.view == "notes" then
    st.notes.low = clamp(st.notes.low - by, -14, 28)
  end
end

local function meter_button(name)
  close_menu()
  if name == "MST" then
    st.meter = "mst"
    if st.strip == "control" or st.strip == "macro" or mode_held() then deckard.level(1) end
  elseif name == "GRP" then
    st.meter = "grp"
  elseif name == "IN1" then
    st.meter = shift() and "in2" or "in1"
  elseif name == "CUE" and not shift() then
    st.meter = "cue"
  end
  local watching = st.meter == "in1" or st.meter == "in2"
  if watching ~= (st.watching or false) then
    st.watching = watching
    deckard.watch_input(watching)
  end
end

-- A channel mode's button.
local function channel_mode(name)
  if name == "LEVEL" then
    set_strip(shift() and "pan" or "level")
  elseif name == "AUX" then
    st.aux = shift() and 2 or 1
    set_strip("aux")
  elseif name == "SWING" then
    set_strip("swing")
    swing_menu()
  elseif name == "TUNE" then
    set_strip("tune")
    tune_menu()
  else
    set_strip(CHANNEL_MODES[name])
  end
end

local function step_button(down)
  if down then
    if shift() then
      if st.view == "roll" then
        set_view(st.back)
      else
        set_view("roll")
        -- The piano roll's page, on the switch, on the idle timer, and its own limited page —
        -- the scale's three settings, not the keyboard view's (the rig, 2026-11-21).
        scale_menu({ idle = true, limited = true })
      end
      st.step_entered = true
      return
    end
    st.step_used = false
    st.step_entered = st.view ~= "step"
    if st.step_entered then set_view("step") end
  elseif not st.step_entered and not st.step_used and st.view == "step" then
    set_view(st.back)
  end
end

local function temporary(name, down)
  if not down then
    if name == "DUPLICATE" and not st.latched.DUPLICATE then st.dup = nil end
    return
  end
  -- Pinned: each press turns it on or off (manual 4.3).
  if st.pins[name] then
    st.latched[name] = (not st.latched[name]) or nil
    if name == "DUPLICATE" and not st.latched.DUPLICATE then st.dup = nil end
  end
end

function M.button(name, down)
  local s = deckard.state()

  local scene = tonumber(name:match("^SCENE_(%d)$"))
  if scene then
    if down then scene_button(s, scene) end
    return
  end
  local letter = name:match("^GROUP_(%u)$")
  if letter then
    if down then group_button(s, string.byte(letter) - string.byte("A") + 1) end
    return
  end

  if TEMPORARY[name] then
    if down and shift() then
      if name == "SOLO" then
        if st.view == "length" then set_view(st.back) else set_view("length") end
      elseif name == "MUTE" then
        deckard.choke_all()
      elseif name == "SELECT" then
        st.accent = not st.accent
        say("Accent: " .. (st.accent and "On" or "Off"))
      elseif name == "DUPLICATE" then
        deckard.pattern_edit("double")
      elseif name == "CLEAR" then
        deckard.edit("clear_modulation")
      end
      return
    end
    temporary(name, down)
    return
  end

  if name == "AUTO" then
    -- Held, the strips write modulation (manual 8.5). (SHIFT + AUTO + CLEAR: CLEAR's.)
    deckard.auto_write(down)
    return
  end

  if name == "STEP" then
    step_button(down)
    return
  end

  if name == "NOTES" then
    -- Let go: Notes mode on or off; NOTES + 1, 2 or 3 picks a set and stays on.
    if down then
      st.notes_used = false
    elseif st.view == "notes" and not st.notes_used then
      set_view(st.back)
    else
      set_strip("notes")
      set_view("notes")
      -- Its page, on the press: `Scale`, the same one the keyboard view opens (the rig,
      -- 2026-11-21 — it showed nothing until the encoder was touched).
      scale_menu({ idle = true })
    end
    return
  end

  if CHANNEL_MODES[name] then
    if down then channel_mode(name) end
    return
  end

  if not down then return end

  if name == "SONG" then
    -- A temporary mode held: pinned, or no longer (manual 4.3).
    for mode in pairs(TEMPORARY) do
      if held(mode) then
        st.pins[mode] = (not st.pins[mode]) or nil
        st.latched[mode] = st.pins[mode]
        say(mode .. (st.pins[mode] and " pinned" or " unpinned"))
        return
      end
    end
    close_menu()
    -- The manual's SONG switches the app's two arrangement views: "Use the SONG button to switch
    -- between Ideas view and Song view" (MASCHINE JAM Manual, the top view's (1)); the matrix below
    -- is the Project view in either (its (3)). Ask the app, read from the app — never from a copy of
    -- it — so a view the app (or an MK3) switched still turns over on the next press.
    deckard.song_view(not s.song_view)
    set_view("song")
  elseif name == "PAD_MODE" then
    if shift() then
      set_view("keyboard")
      -- The rig, 2026-11-21: switching to the keyboard view shows the keyboard's scales (the
      -- Scale OSO), not an empty strip until the encoder is touched. This supersedes the
      -- 2026-11-20 finding in `hil/strip-repoint-2026-11-20.md` row 2, which had it the other
      -- way round; the page is the Scale OSO, never a page of the viewer's own.
      scale_menu({ idle = true })
    else
      set_view("pad")
      close_menu()
    end
  elseif name == "NOTE_REPEAT" then
    if shift() then
      st.arp = not st.arp
      st.repeating = st.arp
      if st.arp then set_view("keyboard") end
    else
      st.repeating = not st.repeating
      st.arp = false
      if st.repeating and st.view ~= "keyboard" then set_view("pad") end
    end
    deckard.note_repeat("on", st.repeating)
    say((st.arp and "Arp: " or "Note Repeat: ") .. (st.repeating and "On" or "Off"))
    -- The page on the button (the rig, 2026-11-21): the Arpeggiator while the arp is on, Note
    -- Repeat otherwise; off, it goes.
    if st.repeating then repeat_menu({ idle = true }) else close_menu() end
  elseif name == "UP" or name == "DOWN" or name == "LEFT" or name == "RIGHT" then
    dpad(s, name)
  elseif name == "MST" or name == "GRP" or name == "IN1" or name == "CUE" then
    meter_button(name)
  elseif name == "BROWSE" then
    toggle_browser()
  elseif name == "ENCODER" then
    if st.browser then
      browser_press()
      browser_line()
    elseif st.menu and st.menu.title == "PERFORM FX" then
      -- The press closes the Perform FX page rather than editing it (the rig, 2026-11-21).
      close_menu()
    elseif st.menu then
      menu_press()
    end
  elseif name == "ENCODER_TOUCH" then
    if st.browser or st.menu then
      return
    elseif st.repeating then
      repeat_menu({ idle = true })
    elseif st.view == "lock" then
      lock_menu({ idle = true })
    elseif st.view == "keyboard" or st.view == "notes" then
      scale_menu({ idle = true })
    elseif st.view == "roll" then
      scale_menu({ idle = true, limited = true })
    elseif st.strip == "swing" then
      swing_menu({ idle = true })
    elseif st.strip == "tune" then
      tune_menu({ idle = true })
    end
  elseif name == "PERFORM" then
    set_strip("perform")
    if shift() then
      -- (One goes in if the group has none, shown on the Control page.)
      deckard.perform_fx()
      perform_menu()
    end
  elseif name == "LOCK" then
    if shift() then
      if st.view == "lock" then
        set_view(st.back)
      else
        set_view("lock")
        -- The lock view's page opens on the switch, on the idle timer, as the keyboard's and the
        -- piano roll's do (the rig's rule, 2026-11-21): every view that has a page shows it.
        lock_menu({ idle = true })
      end
    elseif st.view == "lock" then
      if s.lock.focus then deckard.lock("update") end
    else
      deckard.lock("button")
    end
  elseif name == "PLAY" or name == "FOOT_TIP" then
    if name == "PLAY" and shift() then
      deckard.restart()
    elseif s.playing then
      deckard.stop()
    else
      deckard.play()
    end
  elseif name == "REC" or name == "FOOT_RING" then
    deckard.record(not s.recording, name == "REC" and shift() and not s.recording)
  elseif name == "PAGE_LEFT" or name == "PAGE_RIGHT" then
    local left = name == "PAGE_LEFT"
    if shift() then
      if left then deckard.metronome(not s.metronome) else deckard.set_loop(not s.looping) end
    elseif st.strip == "control" or st.strip == "macro" then
      if left then deckard.previous_page() else deckard.next_page() end
    elseif st.scope == "sounds" then
      st.sound_page = left and 0 or 1
    end
  elseif name == "TEMPO" then
    if shift() then
      tap()
    elseif st.menu and st.menu.title == "Tempo" then
      close_menu()
    else
      tempo_menu()
    end
  elseif name == "GRID" then
    -- Shift is asked first: with GRID showing, SHIFT + GRID enters REC MODE (the GRID light stays
    -- on, as it does on the machine) instead of closing the grid.
    if shift() then
      rec_mode_menu()
    elseif st.menu and (st.menu.title == "GRID" or st.menu.title == "REC MODE") then
      close_menu()
    else
      grid_menu()
    end
  end
end

function M.encoder(steps)
  local s = deckard.state()
  if st.browser then
    browser_turn(steps)
    return
  end
  if st.menu then
    menu_turn(steps)
    return
  end
  local fine = shift()
  local by = steps * (fine and 0.05 or 0.5)
  if st.meter == "mst" then
    local to = math.max(s.volume_db, -120) + by
    deckard.volume_db(to)
    say(string.format("Master %.1f dB", to))
  elseif st.meter == "grp" then
    local g = focused_group(s)
    if g then
      local to = math.max(g.level, -120) + by
      deckard.set_level(s.group, nil, to)
      say(string.format("%s %.1f dB", g.name, to))
    end
  elseif st.meter == "cue" then
    local to = math.max(deckard.level_to_db(s.cue_level), -120) + by
    deckard.cue_db(to)
    say(string.format("Cue %.1f dB", to))
  else
    local n = st.meter == "in2" and 2 or 1
    local to = math.max(deckard.level_to_db(s.input_levels[n]), -120) + by
    deckard.input_db(n, to)
    say(string.format("In %d %.1f dB", n, to))
  end
end

-- Relative touchstrips: how far a value moves for the finger's travel along the whole strip,
-- as a fraction of its range, or for level and aux of a knob's turn of fader (the Mixer page's
-- 70 dB). Tune spans 72 semitones, so it takes less. MACRO has a whole strip for the whole
-- knob; CONTROL stays an absolute fader.
local RELATIVE_RATE = { level = 0.35, pan = 0.35, aux = 0.35, swing = 0.35, tune = 0.25, macro = 1 }
local FADER_DB_PER_TURN, FADER_LOW_DB, FADER_HIGH_DB = 70, -60, 10

-- What a relative touch moves for strip `n`: dB for level and aux, else its place 0..1.
local function relative_pick(s, n)
  local mode = st.strip
  if mode == "level" or mode == "aux" then
    local _, _, c = strip_channel(s, n)
    if not c then return nil end
    local db = mode == "level" and c.level or deckard.level_to_db(c.aux[st.aux])
    return math.max(db, FADER_LOW_DB)
  end
  return (strip_value(s, n))
end

-- A relative touch on strip `n` has travelled `travel` of the strip: `value` (as
-- `relative_pick` gives it) moved, and what it is now.
local function relative_move(s, n, value, travel)
  local mode = st.strip
  local fine = shift() and 0.1 or 1
  if mode == "level" or mode == "aux" then
    value = clamp(value + travel * RELATIVE_RATE[mode] * FADER_DB_PER_TURN * fine, FADER_LOW_DB, FADER_HIGH_DB)
    local db = value <= FADER_LOW_DB and -math.huge or value
    local group, sound = strip_channel(s, n)
    if mode == "level" then
      deckard.set_level(group, sound, db)
    else
      deckard.set_send(group, sound, st.aux, deckard.db_to_level(db))
    end
    return value
  end
  value = clamp(value + travel * (RELATIVE_RATE[mode] or 0.35) * fine, 0, 1)
  strip_set(s, n, value)
  return value
end

function M.strip(n, finger, kind, pos)
  local s = deckard.state()
  local mode = st.strip
  if mode == "notes" then
    local key = n .. ":" .. finger
    if kind == "up" then strum_stop(key) else strum(s, key, n, pos) end
    local rec = st.strips[n] or {}
    rec.touched = kind ~= "up"
    rec.pos = pos
    st.strips[n] = rec
    return
  end
  -- (The others follow the first finger.)
  if finger ~= 1 then return end
  local rec = st.strips[n] or {}
  st.strips[n] = rec
  if mode == "perform" then
    local g = focused_group(s)
    rec.touched = kind ~= "up"
    rec.pos = pos
    if g and g.perform then
      local what = kind == "down" and "perform_touch" or kind == "up" and "perform_release" or "perform"
      deckard.strip(what, pos)
    end
    return
  end
  local relative = s.relative_strips and mode ~= "control"
  if kind == "down" then
    local now = deckard.now()
    -- (Relative: no reset. Strokes follow each other fast, and none of them may jump.)
    rec.tapped = not relative and rec.last_down ~= nil and now - rec.last_down < DOUBLE_TAP
    rec.last_down = now
    rec.touched = true
    rec.pos = pos
    if rec.tapped then
      strip_reset(s, n)
      return
    end
    if relative then
      -- A touch only picks the value up; the travel moves it.
      rec.value = relative_pick(s, n)
    elseif not shift() then
      strip_set(s, n, pos)
    end
  elseif kind == "move" then
    if rec.tapped then return end
    if relative then
      if rec.value then rec.value = relative_move(s, n, rec.value, pos - (rec.pos or pos)) end
    elseif shift() then
      -- SHIFT: the same travel moves it a tenth as far.
      local v = strip_value(s, n)
      if v then strip_set(s, n, clamp(v + (pos - (rec.pos or pos)) * 0.1, 0, 1)) end
    else
      strip_set(s, n, pos)
    end
    rec.pos = pos
  else
    rec.touched = false
    rec.tapped = false
  end
end

-- ---- the timer ------------------------------------------------------------------------

function M.tick()
  local s = deckard.state()
  if s.group ~= st.last_group then
    st.last_group = s.group
    st.group_bank = (s.group - 1) // 8
  end
  follow_steps(s)
  local h = hold.current()
  if h then hold.select(s, h) end
  -- A static OSO belongs to the page it was opened on: a controller page change drops it, as the
  -- reference drops every static OSO unless SWING/TUNE is held. A non-static one is the idle
  -- timer's business.
  if st.menu and st.menu.static and s.surface_page ~= st.menu.page then
    close_menu()
  end
  if st.menu then
    if st.menu.idle and not held("ENCODER_TOUCH") and deckard.now() - st.menu.used > MENU_IDLE then
      close_menu()
    else
      menu_line()
    end
  elseif st.browser then
    browser_line()
  end
  publish_oso(s)
  if st.dup_flash and deckard.now() >= st.dup_flash.until_at then st.dup_flash = nil end
  -- Touching a Control strip with AUTO held writes where it is, moving or not.
  if s.auto_write and s.playing and (st.strip == "control" or st.strip == "macro") then
    for n = 1, 8 do
      if st.strips[n] and st.strips[n].touched then deckard.touch_write(n) end
    end
  end
end

-- ---- lights ---------------------------------------------------------------------------

local function light_sounds(s)
  local g = focused_group(s)
  local muting = active("MUTE") or active("SOLO")
  for n = 1, 16 do
    local col, row = place_of(n)
    local x = g and g.sounds[n]
    if not x then
      deckard.pad_led(col, row, "off")
    elseif muting then
      deckard.pad_led(col, row, x.palette, not x.muted)
    elseif dup_flash_is("sound", s.group, n) then
      deckard.pad_led(col, row, dup_flash_on() and WHITE or "off", true)
    elseif dup_is("sound", s.group, n) then
      deckard.pad_led(col, row, dup_color(x.used and x.palette or WHITE), true)
    elseif st.pressed[pad_key(col, row)] or (st.view == "pad" and x.loop_playing) then
      deckard.pad_led(col, row, x.palette, "pale")
    elseif n == s.sound then
      deckard.pad_led(col, row, x.used and x.palette or WHITE, true)
    elseif x.used then
      deckard.pad_led(col, row, x.palette, x.playing == true)
    else
      deckard.pad_led(col, row, "off")
    end
  end
end

local function light_project(s)
  local coming = s.queued_scene and s.scenes[s.queued_scene]
  for col = 1, 8 do
    local g = st.group_bank * 8 + col
    local group = s.groups[g]
    for row = 1, 8 do
      local slot = st.pattern_row + row
      local p, pattern
      if group then p, pattern = pattern_in(group, slot) end
      if dup_flash_is("pattern", g, slot) then
        deckard.pad_led(col, row, dup_flash_on() and WHITE or "off", true)
      elseif not pattern then
        deckard.pad_led(col, row, "off")
      elseif dup_is("pattern", g, slot) then
        deckard.pad_led(col, row, dup_color(pattern.palette), true)
      elseif coming and coming.patterns[g] == p then
        deckard.pad_led(col, row, pattern.palette, beat_flash(s))
      elseif group.scene_pattern == p then
        deckard.pad_led(col, row, pattern.palette, not group.muted)
      else
        -- Half-lit, not faint: the focused scene doesn't play this one, and an empty place is
        -- already "off" above (manual 7.2; the scenes and groups below read the same way).
        deckard.pad_led(col, row, pattern.palette, "dim")
      end
    end
  end
end

local function light_keyboard(s)
  local x = focused_sound(s)
  local palette = x and x.palette or WHITE
  for col = 1, 8 do
    for row = 1, 8 do
      local note = key_note(s, col, row)
      if not note then
        deckard.pad_led(col, row, "off")
      elseif st.pressed[pad_key(col, row)] then
        deckard.pad_led(col, row, palette, "pale")
      elseif is_root(s, note) then
        deckard.pad_led(col, row, WHITE, true)
      else
        deckard.pad_led(col, row, palette, false)
      end
    end
  end
end

local function light_steps(s)
  local g = focused_group(s)
  local now = playing_step(s)
  local length = step_ticks(s)
  for col = 1, 8 do
    for row = 1, 8 do
      local sound, index = step_cell(s, col, row)
      local at = step_at(s, index)
      local x = g and g.sounds[sound]
      if now == index and step_in_pattern(s, at) then
        deckard.pad_led(col, row, WHITE, true)
      elseif not x or not step_in_pattern(s, at) then
        deckard.pad_led(col, row, "off")
      else
        local n = note_in(s, sound, at, length)
        if not n then
          deckard.pad_led(col, row, WHITE, "faint")
        elseif n.velocity >= ACCENT_FROM then
          deckard.pad_led(col, row, x.palette, "pale")
        else
          deckard.pad_led(col, row, x.palette, true)
        end
      end
    end
  end
  -- A step held: the velocity pads, its own velocity's bright, and the step flashing.
  local h = hold.current()
  if not h then return end
  local n = note_in(s, h.sound, h.at, h.length)
  local lit = n and hold.pad_of(n.velocity)
  for col = 1, 8 do
    for row = 5, 8 do
      local i = hold.pad(col, row, h)
      if i then deckard.pad_led(col, row, WHITE, i == lit) end
    end
  end
  deckard.pad_led(h.col, h.row, blink() and WHITE or "off")
end

local function light_roll(s)
  local x = focused_sound(s)
  local palette = x and x.palette or WHITE
  local now = playing_step(s)
  local length = step_ticks(s)
  for col = 1, 8 do
    local index = st.step_page * 8 + col - 1
    local at = step_at(s, index)
    local inside = step_in_pattern(s, at)
    for row = 1, 8 do
      local pitch = roll_note(s, row)
      local n = inside and note_in(s, s.sound, at, length, pitch)
      if now == index and inside then
        deckard.pad_led(col, row, WHITE, n and true or false)
      elseif n then
        deckard.pad_led(col, row, palette, n.velocity >= ACCENT_FROM and "pale" or true)
      elseif inside and is_root(s, pitch) then
        deckard.pad_led(col, row, WHITE, "faint")
      elseif inside then
        deckard.pad_led(col, row, palette, "faint")
      else
        deckard.pad_led(col, row, "off")
      end
    end
  end
end

local function light_length(s)
  local g = focused_group(s)
  local palette = g and g.palette or WHITE
  local bars = math.max(1, math.ceil(s.pattern_length / bar_ticks(s)))
  for col = 1, 8 do
    for row = 1, 8 do
      local k = pad_key(col, row)
      if k == bars then
        deckard.pad_led(col, row, palette, true)
      elseif k < bars then
        deckard.pad_led(col, row, palette, false)
      else
        deckard.pad_led(col, row, "off")
      end
    end
  end
end

local function light_lock(s)
  for col = 1, 8 do
    for row = 1, 8 do
      local k = pad_key(col, row)
      if s.lock.focus == k then
        deckard.pad_led(col, row, WHITE, true)
      elseif s.lock.slots[k] then
        deckard.pad_led(col, row, WHITE, false)
      else
        deckard.pad_led(col, row, "off")
      end
    end
  end
end

local function light_notes(s)
  local x = focused_sound(s)
  local palette = x and x.palette or WHITE
  local set = st.notes.sets[st.notes.mode]
  local n = #scale_steps(s)
  for col = 1, 8 do
    for row = 1, 8 do
      local d = st.notes.low + (8 - row)
      if set[col] and set[col][d] then
        deckard.pad_led(col, row, d % n == 0 and WHITE or palette, true)
      elseif d % n == 0 then
        deckard.pad_led(col, row, WHITE, "faint")
      else
        deckard.pad_led(col, row, "off")
      end
    end
  end
end

local function all_pads_off()
  for col = 1, 8 do
    for row = 1, 8 do deckard.pad_led(col, row, "off") end
  end
end

local VIEW_LIGHTS = {
  song = light_project,
  keyboard = light_keyboard,
  step = light_steps,
  roll = light_roll,
  length = light_length,
  lock = light_lock,
  notes = light_notes,
}

local function light_matrix(s)
  if sounds_shown() or st.view == "pad" then
    all_pads_off()
    light_sounds(s)
  elseif VIEW_LIGHTS[st.view] then
    VIEW_LIGHTS[st.view](s)
  else
    all_pads_off()
  end
  -- SHIFT: the shortcuts over the top row.
  if shift() then
    for col = 1, 8 do deckard.pad_led(col, 1, WHITE, false) end
  end
end

local function light_scenes(s)
  if held("STEP") then
    for n = 1, 8 do
      local on = n == 1 or n == 4 or n == 8
      deckard.led("SCENE_" .. n, on and WHITE or "off", st.lanes == n)
    end
    return
  end
  if held("NOTES") then
    for n = 1, 8 do deckard.led("SCENE_" .. n, n <= 3 and WHITE or "off", st.notes.mode == n) end
    return
  end
  if held("GRID") then
    for n = 1, 8 do deckard.led("SCENE_" .. n, n <= 4 and WHITE or "off", s.grid.step == n + 1) end
    return
  end
  if st.view == "step" or st.view == "roll" then
    local shown = parts(s)
    for n = 1, 8 do
      if n > shown then
        deckard.led("SCENE_" .. n, "off")
      else
        deckard.led("SCENE_" .. n, WHITE, n == st.step_page + 1)
      end
    end
    return
  end
  for n = 1, 8 do
    local sc = st.scene_bank + n
    local scene = s.scenes[sc]
    local name = "SCENE_" .. n
    if dup_flash_is("scene", 0, sc) then
      deckard.led(name, dup_flash_on() and WHITE or "off", true)
    elseif not scene then
      if sc == #s.scenes + 1 then deckard.led(name, WHITE, "faint") else deckard.led(name, "off") end
    elseif dup_is("scene", 0, sc) then
      deckard.led(name, dup_color(scene.palette), true)
    elseif sc == s.queued_scene then
      deckard.led(name, beat_flash(s) and scene.palette or "off", true)
    else
      deckard.led(name, scene.palette, sc == s.scene or sc == s.playing_scene)
    end
  end
end

local function light_groups(s)
  local muting = active("MUTE") or active("SOLO")
  for i = 1, 8 do
    local g = st.group_bank * 8 + i
    local group = s.groups[g]
    local name = "GROUP_" .. group_letter(i)
    if dup_flash_is("group", 0, g) then
      deckard.led(name, dup_flash_on() and WHITE or "off", true)
    elseif not group then
      if g == #s.groups + 1 and not muting then deckard.led(name, WHITE, "faint") else deckard.led(name, "off") end
    elseif muting then
      deckard.led(name, group.palette, not group.muted)
    elseif dup_is("group", 0, g) then
      deckard.led(name, dup_color(group.palette), true)
    elseif g == s.group and mode_held() then
      -- Held, a mode's button makes the focused group blink (manual 8.1.1.1).
      deckard.led(name, blink() and group.palette or "off", true)
    else
      deckard.led(name, group.palette, g == s.group or (s.playing and group.playing == true))
    end
  end
end

local function light_strips(s)
  for n = 1, 8 do
    local rec = st.strips[n]
    local shown = {}
    local colour = WHITE
    if st.strip == "notes" then
      local x = focused_sound(s)
      colour = x and x.palette or WHITE
      if rec and rec.touched then shown[clamp(math.floor(rec.pos * (STRIP_LEDS - 1) + 0.5) + 1, 1, STRIP_LEDS)] = true end
    else
      local v, palette, centred = strip_value(s, n)
      if v then
        colour = palette or WHITE
        local at = clamp(math.floor(clamp(v, 0, 1) * (STRIP_LEDS - 1) + 0.5) + 1, 1, STRIP_LEDS)
        if centred then
          local middle = (STRIP_LEDS + 1) // 2
          for i = math.min(at, middle), math.max(at, middle) do shown[i] = true end
        elseif v > 0 then
          for i = 1, at do shown[i] = true end
        end
      end
    end
    for led = 1, STRIP_LEDS do
      deckard.strip_led(n, led, shown[led] and colour or "off", true)
    end
  end
end

local SILENT = { -math.huge, -math.huge }

local function meter_db(s)
  if st.meter == "mst" then return s.master_meter end
  if st.meter == "grp" then
    local g = focused_group(s)
    return g and g.meter or SILENT
  end
  if st.meter == "in1" then return s.input_meters[1] end
  if st.meter == "in2" then return s.input_meters[2] end
  if st.meter == "cue" then return s.cue_meter end
  return SILENT
end

local function light_meters(s)
  local m = meter_db(s)
  for col = 1, 2 do
    local db = math.max(m[col], METER_FLOOR)
    local count = clamp(math.floor((db - METER_FLOOR) / -METER_FLOOR * METER_LEDS + 0.5), 0, METER_LEDS)
    for led = 1, METER_LEDS do deckard.meter(col, led, led <= count and 1 or 0) end
  end
end

local function lit(on)
  return on and "on" or "off"
end

local function light_buttons(s)
  local sh = shift()
  -- The app's view, not the script's: the press toggles the app, so `st.view` is "song" whichever
  -- way it went, and a light reading that would claim Song view while the app shows Ideas.
  deckard.led("SONG", lit(s.song_view))
  deckard.led("STEP", lit(st.view == "step" or st.view == "roll"))
  deckard.led("PAD_MODE", lit(st.view == "pad" or st.view == "keyboard"))
  deckard.led("CLEAR", lit(active("CLEAR")))
  deckard.led("DUPLICATE", lit(active("DUPLICATE")))
  deckard.led("NOTE_REPEAT", lit(st.repeating))
  deckard.led("MST", lit(st.meter == "mst"))
  deckard.led("GRP", lit(st.meter == "grp"))
  deckard.led("IN1", lit(st.meter == "in1"))
  deckard.led("IN2", lit(st.meter == "in2"))
  deckard.led("CUE", lit(st.meter == "cue"))
  deckard.led("BROWSE", lit(st.browser ~= nil))
  for name, modes in pairs(MODE_LIGHTS) do deckard.led(name, lit(modes[st.strip])) end
  deckard.led("AUTO", lit(s.auto_write))
  deckard.led("LOCK", st.view == "lock" and "on" or (s.lock.active and "dim" or "off"))
  deckard.led("SHIFT", lit(sh))
  deckard.led("PLAY", lit(s.playing))
  deckard.led("REC", lit(s.recording))
  deckard.led("TEMPO", lit(st.menu ~= nil and st.menu.title == "Tempo"))
  deckard.led("GRID", lit(st.menu ~= nil and (st.menu.title == "GRID" or st.menu.title == "REC MODE")))
  deckard.led("SOLO", lit(active("SOLO") or st.view == "length"))
  deckard.led("MUTE", lit(active("MUTE")))
  deckard.led("SELECT", lit(active("SELECT") or st.accent))
  -- The page buttons: their SHIFT functions, else whether there's a page that way.
  local left, right = false, false
  if sh then
    deckard.led("PAGE_LEFT", lit(s.metronome))
    deckard.led("PAGE_RIGHT", lit(s.looping))
  else
    if st.strip == "control" or st.strip == "macro" then
      left, right = s.control.page > 1, s.control.page < #s.control.pages
    elseif st.scope == "sounds" then
      left, right = st.sound_page > 0, st.sound_page < 1
    end
    deckard.led("PAGE_LEFT", left and "dim" or "off")
    deckard.led("PAGE_RIGHT", right and "dim" or "off")
  end
  -- The D-pad: which way there's something.
  local up, down = false, false
  if st.browser or held("CONTROL") or st.view == "keyboard" or st.view == "roll" or st.view == "notes" then
    up, down = true, true
  elseif st.view == "song" then
    -- South says "you can scroll down", and an empty page below is reachable to fill, so it stays
    -- lit for as long as the grid can page — which in this view is always. North is dark at the top.
    up, down = st.pattern_row > 0, true
  end
  -- The hardware's d-pad LEDs have three states — off, dim, bright — and Maschine uses two: off where
  -- no page exists that way, bright where one does. `"dark"` is a true 0; `"off"` is the Jam's
  -- backlight (0x09), which is why an unavailable direction read as dim instead of dark.
  deckard.led("UP", up and "on" or "dark")
  deckard.led("DOWN", down and "on" or "dark")
  deckard.led("LEFT", (st.browser or st.group_bank > 0) and "on" or "dark")
  deckard.led("RIGHT", (st.browser or (st.group_bank + 1) * 8 <= #s.groups) and "on" or "dark")
end

function M.leds()
  local s = deckard.state()
  light_matrix(s)
  light_scenes(s)
  light_groups(s)
  light_strips(s)
  light_meters(s)
  light_buttons(s)
end

-- ---- where the pads play --------------------------------------------------------------

function M.pads()
  if shift() or sounds_shown() or active("CLEAR") or active("DUPLICATE") or held("GRID") then return nil end
  local s = deckard.state()
  local out = { velocity = s.velocity > 0 and s.velocity or 100 }
  if st.view == "pad" then
    local g = focused_group(s)
    for n = 1, 16 do
      if g and g.sounds[n] then
        local col, row = place_of(n)
        out[pad_key(col, row)] = { s.group, n, PAD_PITCH }
      end
    end
  elseif st.view == "keyboard" then
    for col = 1, 8 do
      for row = 1, 8 do
        local note = key_note(s, col, row)
        if note then
          local entry = { s.group, s.sound }
          for _, p in ipairs(chord_of(s, note)) do entry[#entry + 1] = p end
          out[pad_key(col, row)] = entry
        end
      end
    end
  else
    return nil
  end
  return out
end

-- ---- opening and closing --------------------------------------------------------------

function M.open()
  st = fresh()
  local s = deckard.state()
  st.last_group = s.group
  st.group_bank = (s.group - 1) // 8
end

function M.close()
  for key in pairs(st.notes.sounding) do strum_stop(key) end
  if st.repeating then deckard.note_repeat("on", false) end
  close_menu()
  if st.browser then deckard.library(false) end
end

return M
