-- Maschine Mikro MK2 controller script for Deckard (scaffolded from MK3 script).
-- No Native Instruments code is used.
-- TODO: adapt for MK2 control names/layout (no touch strip, different buttons/display).
--
-- Modular entry point delegating to:
-- - browse.lua   : BROWSE toggle, push-encoder library navigation, STAR favorites
-- - overlays.lua : FIXED VEL / 16 VEL, SCENE, PATTERN, EVENTS, VARIATION, NAVIGATE, DUPLICATE/DOUBLE
-- - plugin.lua   : PLUG-IN / MACRO & Module Loader overlay
-- - screen.lua   : 128x32 monochrome OLED renderer

local browse = require("browse")
local lock_overlay = require("lock_overlay")
local note_repeat = require("note_repeat")
local notes_strip = require("notes_strip")
local overlays = require("overlays")
local plugin = require("plugin")
local sampling = require("sampling")
local screen = require("screen")

local M = {}

local WHITE = 16
local TAP_RESET = 2.0
local POPUP_DURATION = 1.5
local taps = {}

-- Canonical button name aliases (strips BUTTON_ prefix and maps HID / short names).
local ALIASES = {
  TRANSPORT_PLAY = "PLAY",
  TRANSPORT_RECORD = "REC",
  RECORD = "REC",
  TRANSPORT_STOP = "STOP",
  TRANSPORT_LOOP = "RESTART",
  TRANSPORT_ERASE = "ERASE",
  TRANSPORT_LEFT = "TRANSPORT_LEFT",
  TRANSPORT_RIGHT = "TRANSPORT_RIGHT",
  FIX_VELOCITY = "FIXED_VEL",
  FIXED_VELOCITY = "FIXED_VEL",
  FIX_VEL = "FIXED_VEL",
}

local HELD_NAMES = {
  SHIFT = { "SHIFT", "BUTTON_SHIFT" },
  TEMPO = { "TEMPO", "BUTTON_TEMPO" },
  VOLUME = { "VOLUME", "BUTTON_VOLUME" },
  SWING = { "SWING", "BUTTON_SWING" },
  FIXED_VEL = { "BUTTON_FIX_VELOCITY", "FIX_VELOCITY", "FIXED_VEL", "BUTTON_FIXED_VEL" },
  DUPLICATE = { "DUPLICATE", "BUTTON_DUPLICATE" },
  ERASE = { "ERASE", "BUTTON_ERASE", "BUTTON_TRANSPORT_ERASE", "TRANSPORT_ERASE" },
}

-- Shared controller state passed to all modules.
local st = {
  -- Base pad mode
  mode = "pad",              -- "pad" | "keyboard" | "chords" | "step"
  sixteen_vel = false,       -- SHIFT + FIXED VEL sub-mode
  strip_mode = "pitch",      -- "pitch" | "mod" | "perform" | "notes"
  octave = 0,                -- -3 .. +3
  step_segment = 0,          -- 0-based 16-step page in Step mode

  -- Keyboard & Chords state (matches Deckard's scale & chord tables)
  kbd_param = 1,             -- 1=SCALE (Bank+Scale), 2=ROOT (Root+Octave)
  chord_mode = 1,            -- 1=Harmonizer, 2=Chord Set, 3=User Chord
  chord_types = { chromatic = 4, scale = 4, set = 1, user = 1 },
  chord_position = 10,       -- 1..19 (10="Root", 1/19="Auto")
  chord_auto = nil,
  chord_auto_after = {},
  chord_param = 1,           -- 1=CHORD (Mode+Type), 2=POS, 3=SCALE (Bank+Scale), 4=ROOT (Root+Octave)

  -- Toggled modes
  browse = false,
  browse_field = 6,          -- 1=Kind, 2=Product, 3=Type, 4=SubType, 5=Char, 6=Results
  browse_prehear = true,
  rec_count_in = false,
  main_mode = "VOLUME",
  main_active = false,
  held_pad_mode = false,
  pad_mode_used = false,

  -- Active pad overlay: nil | "scene" | "pattern" | "events" | "variation" | "navigate" | "plugin" | "note_repeat" | "notes" | "lock"
  overlay = nil,
  overlay_pinned = false,
  overlay_used = false,
  nr_param = 1,
  nr_used = false,
  nr_shift_down = false,
  nr_strip_preset = nil,
  lock_param = 1,

  -- Orthogonal DUPLICATE state
  dup_active = false,
  dup_pinned = false,
  dup_used = false,
  dup = nil,
  dup_flash = nil,

  -- Per-overlay sub-state
  scene_bank = 1,
  pattern_bank = 1,
  group_bank = 1,
  events_param = 1,
  grid_param = 1,
  variation_knob = 1,
  mixer_view = false,
  sampling_open = false,
  sampling_seen_app = false,
  held_sampling = false,
  sampling_used = false,
  sampling_opened_on_down = false,
  sampling_item = 1,
  sampling_slice = nil,
  sampling_takes_pads = false,
  sampling_strip_slice = nil,

  -- Plug-in / Channel / Module Loader sub-state
  held_plugin = false,
  plugin_used = false,
  plugin_shift_down = false,
  plugin_knob = 1,
  plugin_wrap = nil,
  plugin_wrap_page = nil,
  plugin_loader = false,
  plugin_field = 4,
  plugin_kind = 1,
  plugin_format = "Internal",
  plugin_vendor = "DECKARD",
  plugin_chosen = {},

  -- Modifier holds & Quick Parameter modes (VOLUME/VELOCITY, SWING/POSITION, TEMPO/TUNE)
  quick_param = nil,         -- nil | "volume" | "velocity" | "swing" | "position" | "tempo" | "tune"
  quick_held = false,        -- false | "VOLUME" | "SWING" | "TEMPO"
  quick_used = false,
  quick_unlatch_on_up = false,
  last_held_pad = nil,
  held_group = false,
  held_nav = false,
  held_select = false,
  held_solo = false,
  held_mute = false,
  solo_latched = false,
  solo_used = false,
  mute_latched = false,
  mute_used = false,
  held_erase = false,
  held_fixed_vel = false,
  fixed_vel_used = false,
  auto_held = false,
  auto_used = false,
  scene_shift_down = false,
  held_pads = {},

  -- Strip & temporary OLED popup
  strip_pos = 0.0,
  strip_active = false,
  popup_text = "",
  popup_sub = "",
  popup_until = 0,
}

function st.clamp(v, min, max)
  if v < min then return min end
  if v > max then return max end
  return v
end

function st.normalize(name)
  if not name then return "" end
  local short = name:gsub("^BUTTON_", "")
  return ALIASES[short] or short
end

function st.held(canon)
  local list = HELD_NAMES[canon]
  if list then
    for _, raw in ipairs(list) do
      if deckard.held(raw) then return true end
    end
    return false
  end
  return deckard.held(canon) or deckard.held("BUTTON_" .. canon)
end

function st.shift()
  return st.held("SHIFT")
end

function st.popup(text, sub)
  st.popup_text = text or ""
  st.popup_sub = sub or ""
  st.popup_until = deckard.now() + POPUP_DURATION
end

local QUICK_MODES = {
  VOLUME = { primary = "volume", secondary = "velocity" },
  SWING  = { primary = "swing",  secondary = "position" },
  TEMPO  = { primary = "tempo",  secondary = "tune" },
}

local CHROMATIC_NAMES = { "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B" }

function st.note_label(s, pitch)
  if type(pitch) ~= "number" then return "--" end
  local sc = s and s.scale
  local ok, name = pcall(deckard.note_name, sc, (sc and sc.root) or 60, pitch)
  if ok and type(name) == "string" and name ~= "" then
    return name
  end
  return CHROMATIC_NAMES[pitch % 12 + 1] .. (pitch // 12 - 2)
end

function st.keyboard_base(s)
  local root = (s and s.scale and s.scale.root) or 60
  return root + (st.octave or 0) * 12
end

function st.scale_steps(s)
  local scale = (s and s.scale) or { bank = 1, kind = 1, root = 60 }
  local bank = deckard.scales.steps[scale.bank or 1]
  return (bank and bank[scale.kind or 1]) or deckard.scales.steps[1][1]
end

function st.degree_note(s, base, deg)
  local steps = st.scale_steps(s)
  local n = #steps
  local note = base + 12 * (deg // n) + steps[deg % n + 1]
  if note < 0 or note > 127 then return nil end
  return note
end

function st.chord_list(s)
  local sc = deckard.scales
  local scale = (s and s.scale) or { bank = 1, kind = 1 }
  if st.chord_mode == 2 then return sc.chord_sets, sc.chord_sets_short, "set" end
  if st.chord_mode == 3 then return sc.user_chord_sets, sc.user_chord_sets, "user" end
  if (scale.bank or 1) == 1 and (scale.kind or 1) == 1 then
    return sc.chords_chromatic, sc.chords_chromatic_short, "chromatic"
  end
  return sc.chords_scale, sc.chords_scale, "scale"
end

function st.mode_pad_pitches(s, pad, mode)
  local m = mode or st.mode
  local base = st.keyboard_base(s)
  if m == "keyboard" then
    local note = st.degree_note(s, base, pad - 1)
    if not note then return {}, nil, nil end
    return { note }, nil, note
  elseif m == "chords" then
    local note
    if st.chord_mode == 1 then
      note = st.degree_note(s, base, pad - 1)
    elseif pad <= 12 then
      local n = base + (pad - 1)
      if n >= 0 and n <= 127 then note = n end
    end
    if not note then return {}, nil, nil end
    local _, _, key = st.chord_list(s)
    local spec = {
      mode = st.chord_mode,
      type = st.chord_types[key],
      chromatic = st.chord_types.chromatic,
      position = st.chord_position,
      root = (s and s.scale and s.scale.root) or 60,
    }
    local pitches, after = deckard.chord(note, spec, st.chord_auto)
    return pitches or {}, after, note
  end
  return {}, nil, nil
end

local function step_scale_continuous(root, bank, kind, steps)
  local sc = deckard.scales
  local b = st.clamp(bank, 1, #sc.banks)
  local k = st.clamp(kind, 1, #(sc.names[b] or sc.names[1]))
  local rem = steps
  while rem > 0 do
    local n = #(sc.names[b] or sc.names[1])
    if k + rem <= n then
      k = k + rem
      rem = 0
    elseif b < #sc.banks then
      rem = rem - (n - k + 1)
      b = b + 1
      k = 1
    else
      k = n
      rem = 0
    end
  end
  while rem < 0 do
    if k + rem >= 1 then
      k = k + rem
      rem = 0
    elseif b > 1 then
      rem = rem + k
      b = b - 1
      k = #(sc.names[b] or sc.names[1])
    else
      k = 1
      rem = 0
    end
  end
  return b, k
end

local function adjust_keys_param(s, steps, shift)
  if steps == 0 then return false end
  local sc = deckard.scales
  local scale = (s and s.scale) or { root = 60, bank = 1, kind = 1 }
  local root = scale.root or 60
  local bank = scale.bank or 1
  local kind = scale.kind or 1

  if st.mode == "chords" then
    local p = st.chord_param
    if p == 1 then
      if shift then
        st.chord_mode = st.clamp(st.chord_mode + (steps > 0 and 1 or -1), 1, #sc.chord_modes)
        st.chord_auto = nil
      else
        local list, _, key = st.chord_list(s)
        st.chord_types[key] = st.clamp(st.chord_types[key] + steps, 1, #list)
      end
      return true
    elseif p == 2 then
      st.chord_position = st.clamp(st.chord_position + steps, 1, #sc.positions)
      st.chord_auto = nil
      return true
    elseif p == 3 then
      if shift then
        local to_bank = st.clamp(bank + (steps > 0 and 1 or -1), 1, #sc.banks)
        if to_bank ~= bank then deckard.scale(root, to_bank, 1) end
      else
        local to_bank, to_kind = step_scale_continuous(root, bank, kind, steps)
        if to_bank ~= bank or to_kind ~= kind then deckard.scale(root, to_bank, to_kind) end
      end
      return true
    elseif p == 4 then
      if shift then
        st.octave = st.clamp(st.octave + (steps > 0 and 1 or -1), -3, 3)
      else
        local to = st.clamp(root + steps, 0, 127)
        if to ~= root then deckard.scale(to, bank, kind) end
      end
      return true
    end
  elseif st.mode == "keyboard" then
    local p = st.kbd_param
    if p == 1 then
      if shift then
        local to_bank = st.clamp(bank + (steps > 0 and 1 or -1), 1, #sc.banks)
        if to_bank ~= bank then deckard.scale(root, to_bank, 1) end
      else
        local to_bank, to_kind = step_scale_continuous(root, bank, kind, steps)
        if to_bank ~= bank or to_kind ~= kind then deckard.scale(root, to_bank, to_kind) end
      end
      return true
    elseif p == 2 then
      if shift then
        st.octave = st.clamp(st.octave + (steps > 0 and 1 or -1), -3, 3)
      else
        local to = st.clamp(root + steps, 0, 127)
        if to ~= root then deckard.scale(to, bank, kind) end
      end
      return true
    end
  end
  return false
end

function st.clear_quick_param()
  st.quick_param = nil
  st.quick_held = false
  st.quick_used = false
  st.quick_unlatch_on_up = false
end

function st.active_quick_param()
  if not st.quick_param then return nil end
  if st.quick_held and st.shift() then
    local spec = QUICK_MODES[st.quick_held]
    if spec then return spec.secondary end
  end
  return st.quick_param
end

function st.held_pad_target()
  if st.last_held_pad and st.held_pads[st.last_held_pad] then
    return st.last_held_pad
  end
  for i = 1, 16 do
    if st.held_pads[i] then return i end
  end
  return nil
end

local function grp_label(g)
  if g >= 1 and g <= 26 then
    return "GRP " .. string.char(64 + g)
  end
  return string.format("GRP %d", g)
end

local function format_db(db)
  if not db or db <= -120.0 then return "-INF dB" end
  if math.abs(db) < 0.05 then return "0.0 dB" end
  return string.format("%+.1f dB", db)
end

function st.quick_target(s, qp)
  local pad = st.held_pad_target()
  if st.held_group then
    local g = pad and (((st.group_bank or 1) - 1) * 8 + pad) or (s.group or 1)
    if g < 1 or g > #(s.groups or {}) then return nil end
    return { kind = "group", group = g }
  end
  if pad then
    return { kind = "sound", group = s.group or 1, sound = pad }
  end
  if qp == "volume" then
    return { kind = "master" }
  end
  return { kind = "sound", group = s.group or 1, sound = s.sound or 1 }
end

function st.quick_info(s)
  local qp = st.active_quick_param()
  if not qp then return nil end
  if qp == "tempo" then
    return {
      mode = qp,
      header = "TEMPO",
      target = "MASTER",
      value = string.format("%.1f BPM", s.tempo or 120.0),
    }
  elseif qp == "swing" then
    return {
      mode = qp,
      header = "SWING",
      target = "MASTER",
      value = string.format("SWING: %d%%", math.floor((s.swing or 0) + 0.5)),
    }
  elseif qp == "velocity" then
    return {
      mode = qp,
      header = "VELOCITY",
      target = s.fixed_velocity and "FIXED VEL" or "PAD VEL",
      value = string.format("VEL: %d", s.velocity or 100),
    }
  elseif qp == "position" then
    local start = s.pattern_start or 0
    local pos = s.song_view
      and math.max(0, math.floor((s.position or 0) + 0.5))
      or math.max(0, math.floor((s.pattern_position or s.position or start) - start + 0.5))
    return {
      mode = qp,
      header = "POSITION",
      target = s.song_view and "ARRANGER" or string.format("PAT %d", s.pattern or 1),
      value = string.format("POS: %d", pos),
    }
  elseif qp == "volume" then
    local t = st.quick_target(s, qp)
    if not t then
      return { mode = qp, header = "VOLUME", target = "NONE", value = "--" }
    elseif t.kind == "group" then
      local grp = s.groups and s.groups[t.group]
      local db = (grp and grp.level) or 0.0
      return { mode = qp, header = "VOLUME", target = grp_label(t.group), value = format_db(db) }
    elseif t.kind == "sound" then
      local grp = s.groups and s.groups[t.group]
      local snd = grp and grp.sounds and grp.sounds[t.sound]
      local db = (snd and snd.level) or 0.0
      return { mode = qp, header = "VOLUME", target = string.format("SND %02d", t.sound), value = format_db(db) }
    else
      local db = s.volume_db or deckard.level_to_db(s.volume or 0.75)
      return { mode = qp, header = "VOLUME", target = "MASTER", value = format_db(db) }
    end
  elseif qp == "tune" then
    local t = st.quick_target(s, qp)
    if not t then
      return { mode = qp, header = "TUNE", target = "NONE", value = "--" }
    elseif t.kind == "group" then
      local grp = s.groups and s.groups[t.group]
      return { mode = qp, header = "TUNE", target = grp_label(t.group), value = string.format("%+.1f ST", (grp and grp.tune) or 0.0) }
    else
      local grp = s.groups and s.groups[t.group]
      local snd = grp and grp.sounds and grp.sounds[t.sound]
      return { mode = qp, header = "TUNE", target = string.format("SND %02d", t.sound), value = string.format("%+.1f ST", (snd and snd.tune) or 0.0) }
    end
  end
  return nil
end

function st.clear_overlays()
  st.clear_quick_param()
  st.overlay = nil
  st.overlay_pinned = false
  st.overlay_used = false
  st.nr_used = false
  st.nr_shift_down = false
  st.nr_strip_preset = nil
  st.held_plugin = false
  st.plugin_used = false
  st.plugin_shift_down = false
  st.plugin_loader = false
  st.plugin_wrap = nil
  st.plugin_wrap_page = nil
  st.dup_active = false
  st.dup_pinned = false
  st.dup_used = false
  st.dup = nil
  st.dup_flash = nil
end

function st.pad_silenced(s)
  if st.shift() then return true end
  if st.held_group or st.held_select or st.held_solo or st.held_mute or st.held_erase then
    return true
  end
  if st.dup_active then return true end
  if st.overlay == "scene" or st.overlay == "pattern" or st.overlay == "events"
      or st.overlay == "navigate" or st.overlay == "grid" or st.overlay == "perform"
      or st.overlay == "lock" then
    return true
  end
  if sampling.pad_silenced(st, s or deckard.state()) then return true end
  return false
end

function st.sampling_is_open(s)
  local sm = s and s.sampling
  local app_open = sm ~= nil and (
    sm.sample ~= nil or sm.no_sample ~= nil or (sm.pages and sm.pages[1] and #sm.pages[1] > 0)
  )
  if app_open then
    st.sampling_seen_app = true
    st.sampling_open = true
    return true
  end
  if st.sampling_seen_app then
    st.sampling_seen_app = false
    st.sampling_open = false
  end
  return st.sampling_open
end

-- 16 evenly spaced velocities: pad 1 = 20 .. pad 16 = 127.
function st.sixteen_velocity(pad)
  local lo, hi = 20, 127
  return math.floor(lo + (pad - 1) * (hi - lo) / 15 + 0.5)
end

-- Pad helper: converts col (1..4) and row (1..4, 1 top) to 1-based pad number (1..16, bottom-left first).
local function pad_num(col, row)
  return (4 - row) * 4 + col
end

-- Reverse: pad number (1..16) to col (1..4), row (1..4).
local function pad_coords(pad)
  local row_from_bottom = math.floor((pad - 1) / 4)
  local col = (pad - 1) % 4 + 1
  local row = 4 - row_from_bottom
  return col, row
end

function st.step_info(s)
  local step_ticks = math.max((s.grid and s.grid.step_ticks) or 240, 1)
  local p_start = s.pattern_start or 0
  local p_len = s.pattern_length or 3840
  local first = -(-p_start // step_ticks) * step_ticks
  local range_w = math.max(0, p_len - (first - p_start))
  local segments = math.max(1, -(-(p_len // step_ticks) // 16))
  local seg = st.step_segment or 0
  if s.follow and s.playing and s.pattern_position then
    seg = (s.pattern_position - p_start) // (step_ticks * 16)
  end
  seg = st.clamp(seg, 0, segments - 1)
  local playing_step = nil
  if s.playing and s.pattern_position then
    playing_step = (s.pattern_position - first) // step_ticks - seg * 16 + 1
  end
  return {
    step_ticks = step_ticks,
    first = first,
    range_w = range_w,
    segments = segments,
    seg = seg,
    playing_step = playing_step,
  }
end

function st.has_step_note(s, at, step_ticks)
  for _, n in ipairs(s.notes or {}) do
    if n.sound == s.sound and n.position >= at and n.position < at + step_ticks then
      return true
    end
  end
  return false
end

local function tap()
  local now = deckard.now()
  if #taps > 0 and now - taps[#taps] > TAP_RESET then taps = {} end
  taps[#taps + 1] = now
  if #taps > 5 then table.remove(taps, 1) end
  if #taps >= 2 then
    local beat = (taps[#taps] - taps[1]) / (#taps - 1)
    if beat > 0 then
      local bpm = math.floor(60 / beat * 10 + 0.5) / 10
      deckard.tempo(st.clamp(bpm, 20.0, 400.0))
    end
  end
end

function M.open()
  st.mode = "pad"
  st.sixteen_vel = false
  st.strip_mode = "pitch"
  st.octave = 0
  st.step_segment = 0
  st.kbd_param = 1
  st.chord_mode = 1
  st.chord_types = { chromatic = 4, scale = 4, set = 1, user = 1 }
  st.chord_position = 10
  st.chord_auto = nil
  st.chord_auto_after = {}
  st.chord_param = 1
  st.browse = false
  st.browse_field = 6
  st.browse_prehear = true
  st.clear_overlays()
  st.nr_param = 1
  st.lock_param = 1
  pcall(function()
    deckard.note_repeat("on", false)
    deckard.note_repeat("locked", false)
  end)
  notes_strip.reset(st)
  st.last_held_pad = nil
  st.scene_bank = 1
  st.pattern_bank = 1
  st.group_bank = 1
  st.events_param = 1
  st.grid_param = 1
  st.variation_knob = 1
  st.mixer_view = false
  st.sampling_open = false
  st.sampling_seen_app = false
  st.sampling_item = 1
  st.sampling_slice = nil
  st.sampling_takes_pads = false
  st.sampling_strip_slice = nil
  st.plugin_knob = 1
  st.plugin_kind = 1
  st.plugin_format = "Internal"
  st.plugin_vendor = "DECKARD"
  st.plugin_chosen = {}
  st.held_group = false
  st.held_nav = false
  st.held_select = false
  st.held_solo = false
  st.held_mute = false
  st.held_erase = false
  st.held_fixed_vel = false
  st.fixed_vel_used = false
  st.auto_held = false
  st.auto_used = false
  st.scene_shift_down = false
  st.held_pads = {}
  st.strip_active = false
  st.popup_text = ""
  st.popup_sub = ""
  st.popup_until = 0
end

function M.close()
  notes_strip.stop(st)
  st.strip_active = false
  if st.browse then
    st.browse = false
    deckard.library(false)
  end
end

function M.button(name, down)
  local s = deckard.state()
  local canon = st.normalize(name)

  -- Encoder push routed by priority: note_repeat -> notes_strip -> lock -> overlay -> plugin -> browse -> sampling -> quick_param unlatch
  if canon == "ENCODER_PRESS" then
    if not down then return end
    if note_repeat.encoder_press(st) then return end
    if notes_strip.encoder_press(st) then return end
    if lock_overlay.encoder_press(st) then return end
    if overlays.encoder_press(st) then return end
    if plugin.encoder_press(st) then return end
    if browse.encoder_press(st) then return end
    if sampling.encoder_press(st) then return end
    if st.quick_param then
      st.clear_quick_param()
      return
    end
    if st.mode == "keyboard" then
      local scale = (s and s.scale) or { root = 60, bank = 1, kind = 1 }
      if st.kbd_param == 1 then
        local to_bank = ((scale.bank or 1) % #deckard.scales.banks) + 1
        deckard.scale(scale.root or 60, to_bank, 1)
      else
        st.octave = 0
      end
      return
    elseif st.mode == "chords" then
      local scale = (s and s.scale) or { root = 60, bank = 1, kind = 1 }
      if st.chord_param == 1 then
        st.chord_mode = (st.chord_mode % #deckard.scales.chord_modes) + 1
        st.chord_auto = nil
      elseif st.chord_param == 2 then
        st.chord_position = 10
        st.chord_auto = nil
      elseif st.chord_param == 3 then
        local to_bank = ((scale.bank or 1) % #deckard.scales.banks) + 1
        deckard.scale(scale.root or 60, to_bank, 1)
      else
        st.octave = 0
      end
      return
    end
    return
  end

  -- VOLUME / SWING / TEMPO: hold-to-adjust or tap-to-latch (with SHIFT for VELOCITY / POSITION / TUNE)
  if QUICK_MODES[canon] then
    if down then
      local spec = QUICK_MODES[canon]
      local shift = st.shift()
      local target = shift and spec.secondary or spec.primary
      if st.quick_param == target or (not shift and (st.quick_param == spec.primary or st.quick_param == spec.secondary)) then
        st.quick_unlatch_on_up = true
      else
        st.quick_param = target
        st.quick_unlatch_on_up = false
      end
      st.quick_held = canon
      st.quick_used = false
    else
      if st.quick_held == canon then
        st.quick_held = false
        if st.quick_used or st.quick_unlatch_on_up then
          st.clear_quick_param()
        end
      end
    end
    return
  end

  -- Plug-in overlay handles PLUGIN and held-PLUGIN+MUTE/ERASE before base modifiers
  if plugin.button(st, canon, down) then return end

  -- NAV is a temporary Control-mode page-navigation modifier. Handle it
  -- before the overlay dispatcher so it cannot be mistaken for VIEW mode.
  if canon == "NAV" then
    st.held_nav = down
    return
  end

  -- NAV + LEFT/RIGHT has priority over view/overlay navigation.
  if st.held_nav and (canon == "LEFT" or canon == "RIGHT") then
    if down then
      if canon == "RIGHT" then deckard.next_page() else deckard.previous_page() end
      st.popup("NAV", canon == "RIGHT" and "NEXT PAGE" or "PREVIOUS PAGE")
    end
    return
  end

  -- Modifier holds
  if canon == "GROUP" then
    if down and st.shift() then
      -- MK2: SHIFT+GROUP = Step mode
      notes_strip.stop(st)
      if st.mode == "keyboard" or st.mode == "chords" then deckard.keyboard_mode(false) end
      st.mode = "step"
      st.sixteen_vel = false
      st.clear_overlays()
      st.held_group = false
      return
    end
    st.held_group = down
    return
  end
  if canon == "SELECT" then
    -- MK2's documented event-selection shortcut is SHIFT + SELECT + pad.  The
    -- EVENTS page is a Deckard editing page rather than a physical MK2 button,
    -- so enter it through the hardware shortcut and leave it pinned for the
    -- encoder/SHIFT-pad edits that follow.
    if down and st.shift() then
      st.held_select = false
      st.clear_quick_param()
      st.dup = nil
      if st.overlay == "events" and st.overlay_pinned then
        st.overlay = nil
        st.overlay_pinned = false
        st.overlay_used = false
      else
        st.overlay = "events"
        st.overlay_pinned = true
        st.overlay_used = false
        st.popup("EVENTS", "SELECT NOTES")
      end
      return
    end
    st.held_select = down
    return
  end
  if canon == "SOLO" then
    if down then
      st.held_solo = true
      st.solo_used = false
    else
      if not st.solo_used then
        st.solo_latched = not st.solo_latched
        if st.solo_latched then
          st.mute_latched = false
          st.held_mute = false
        end
        st.held_solo = st.solo_latched
        st.popup("SOLO", st.solo_latched and "LATCHED" or "OFF")
      else
        st.held_solo = st.solo_latched
      end
      st.solo_used = false
    end
    return
  end
  if canon == "MUTE" then
    if down then
      if st.shift() then
        deckard.choke_all()
        st.popup("CHOKE ALL")
        st.held_mute = false
        st.mute_latched = false
        st.mute_used = false
      else
        st.held_mute = true
        st.mute_used = false
      end
    else
      if not st.mute_used then
        st.mute_latched = not st.mute_latched
        if st.mute_latched then
          st.solo_latched = false
          st.held_solo = false
        end
        st.held_mute = st.mute_latched
        st.popup("MUTE", st.mute_latched and "LATCHED" or "OFF")
      else
        st.held_mute = st.mute_latched
      end
      st.mute_used = false
    end
    return
  end
  if canon == "ERASE" then
    st.held_erase = down
    return
  end

  -- Holding GROUP + LEFT/RIGHT cycles group banks (A-H, I-P, ...)
  if st.held_group and (canon == "LEFT" or canon == "RIGHT") then
    if down then
      local dir = canon == "RIGHT" and 1 or -1
      local max_bank = math.max(1, math.floor(#(s.groups or {}) / 8) + 1)
      st.group_bank = st.clamp((st.group_bank or 1) + dir, 1, max_bank)
    end
    return
  end

  -- AUTO: tap toggles Auto-write; hold + turn writes temporarily
  if canon == "AUTO" then
    if down then
      st.auto_held = not s.auto_write
      st.auto_used = false
      deckard.auto_write(not s.auto_write)
      st.popup("AUTO WRITE", (not s.auto_write) and "ON" or "OFF")
    elseif st.auto_held then
      st.auto_held = false
      if st.auto_used and s.auto_write then
        deckard.auto_write(false)
      end
    end
    return
  end

  -- SAMPLING: tap toggles open/closed; hold + Encoder flips tabs (RECORD/EDIT/SLICE/ZONE)
  if canon == "SAMPLING" then
    if down then
      if st.shift() then
        -- MK2: SHIFT+SAMPLING = save project
        deckard.file("save")
        st.popup("SAVE", "PROJECT")
        return
      end
      local open = st.sampling_is_open(s)
      st.held_sampling = true
      st.sampling_used = false
      if not open then
        st.sampling_opened_on_down = true
        st.sampling_open = true
        deckard.sampling(true)
        st.clear_overlays()
        st.browse = false
        st.popup("SAMPLING", "OPEN")
      else
        st.sampling_opened_on_down = false
      end
    elseif st.held_sampling then
      local keep_open = st.sampling_used or st.sampling_opened_on_down
      st.held_sampling = false
      st.sampling_used = false
      st.sampling_opened_on_down = false
      if not keep_open and st.sampling_is_open(s) then
        st.sampling_open = false
        deckard.sampling(false)
        st.popup("SAMPLING", "CLOSED")
      end
    end
    return
  end

  -- MK2: SHIFT+NOTE_REPEAT = tap tempo (no dedicated TAP button)
  if canon == "NOTE_REPEAT" and down and st.shift() then
    tap()
    st.popup("TAP TEMPO")
    return
  end

  -- PAD MODE hold: F1 = Fixed Velocity, F2 = 16 Velocities, F3 = Chords
  if canon == "PAD_MODE" then
    if down then
      if st.shift() then
        notes_strip.stop(st)
        if st.mode == "keyboard" then deckard.keyboard_mode(false); st.mode = "pad"
        else
          if st.mode ~= "chords" then deckard.keyboard_mode(true) end
          st.mode = "keyboard"
        end
        st.sixteen_vel = false
        st.clear_overlays()
        st.popup("PAD MODE", "KEYBOARD")
        st.held_pad_mode = false
        st.pad_mode_used = false
      else
        st.held_pad_mode = true
        st.pad_mode_used = false
      end
    else
      if st.held_pad_mode then
        local used = st.pad_mode_used
        st.held_pad_mode = false
        st.pad_mode_used = false
        if not used then
          notes_strip.stop(st)
          if st.mode == "keyboard" or st.mode == "chords" then deckard.keyboard_mode(false) end
          st.mode = "pad"
          st.sixteen_vel = false
          st.clear_overlays()
          st.popup("PAD MODE", "PAD")
        end
      end
    end
    return
  end
  if st.held_pad_mode and down and (canon == "F1" or canon == "F2" or canon == "F3") then
    local s = deckard.state()
    if canon == "F1" then
      st.pad_mode_used = true
      st.sixteen_vel = false
      local next_fv = not s.fixed_velocity
      deckard.fixed_velocity(next_fv)
      st.popup("FIXED VEL", next_fv and string.format("ON (%d)", s.velocity or 100) or "OFF")
    elseif canon == "F2" then
      st.pad_mode_used = true
      local next = not st.sixteen_vel
      if next then deckard.fixed_velocity(false) end
      st.sixteen_vel = next
      if next then
        if st.mode == "keyboard" or st.mode == "chords" then deckard.keyboard_mode(false) end
        st.mode = "pad"
      end
      st.popup("16 VELOCITIES", next and "ON" or "OFF")
    else
      st.pad_mode_used = true
      st.sixteen_vel = false
      notes_strip.stop(st)
      if st.mode == "chords" then
        deckard.keyboard_mode(false)
        st.mode = "pad"
        st.popup("CHORDS", "OFF")
      else
        if st.mode ~= "keyboard" then deckard.keyboard_mode(true) end
        st.mode = "chords"
        st.popup("CHORDS", "ON")
      end
      st.clear_overlays()
    end
    return
  end

  -- Delegate to note_repeat, notes_strip, lock, overlays, browse, then sampling
  if note_repeat.button(st, canon, down) then return end
  if notes_strip.button(st, canon, down) then return end
  if lock_overlay.button(st, canon, down) then return end
  if overlays.button(st, canon, down) then return end
  if browse.button(st, canon, down) then return end
  if sampling.button(st, canon, down) then return end

  if canon == "RESTART" then st.held_restart = down end

  if not down then return end

  if canon == "CONTROL" then
    if st.shift() or (st.overlay and not st.overlay_pinned) then
      -- PIN: keep current overlay/mode active.
      if st.overlay then
        st.overlay_pinned = not st.overlay_pinned
        st.popup("PIN", st.overlay_pinned and "ON" or "OFF")
      else
        st.control_pinned = not st.control_pinned
        st.popup("PIN", st.control_pinned and "ON" or "OFF")
      end
      return
    end
    notes_strip.stop(st)
    st.clear_quick_param()
    local c = s.control or {}
    if c.plugins then
      deckard.show_plugins(false)
      st.popup("CONTROL", "PARAMS")
    else
      deckard.show_plugins(true)
      st.popup("CONTROL", "PLUG-INS")
    end
    return
  end
  if canon == "MAIN" then
    if st.main_active then
      st.main_active = false
      st.popup("MAIN", "OFF")
    else
      st.main_active = true
      st.main_mode = st.main_mode or "VOLUME"
      st.popup("MAIN", st.main_mode)
    end
    return
  end
  if canon == "F1" then
    if st.shift() then
      st.popup("MIDI")
      return
    end
    if st.main_active or st.shift() == false then
      st.main_active = true
      st.main_mode = "VOLUME"
      st.popup("VOLUME")
      return
    end
  end
  if canon == "F2" then
    st.main_active = true
    st.main_mode = "SWING"
    st.popup("SWING")
    return
  end
  if canon == "F3" then
    st.main_active = true
    st.main_mode = "TEMPO"
    st.popup("TEMPO")
    return
  end

  -- Mode switching (exits pinned overlays and 16 Velocities)
  if canon == "KEYBOARD" then
    notes_strip.stop(st)
    if st.mode ~= "keyboard" and st.mode ~= "chords" then deckard.keyboard_mode(true) end
    st.mode = "keyboard"
    st.sixteen_vel = false
    st.clear_overlays()
  elseif canon == "CHORDS" then
    notes_strip.stop(st)
    if st.mode ~= "keyboard" and st.mode ~= "chords" then deckard.keyboard_mode(true) end
    st.mode = "chords"
    st.sixteen_vel = false
    st.clear_overlays()
  elseif canon == "STEP" then
    notes_strip.stop(st)
    if st.mode == "keyboard" or st.mode == "chords" then deckard.keyboard_mode(false) end
    st.mode = "step"
    st.sixteen_vel = false
    st.clear_overlays()

  -- Strip mode selection & SHIFT + PERFORM (Perform FX add / select)
  elseif canon == "PITCH" then
    notes_strip.stop(st)
    st.strip_mode = "pitch"
    if st.overlay == "perform" or st.overlay == "notes" then st.overlay = nil; st.overlay_pinned = false end
  elseif canon == "MOD" then
    notes_strip.stop(st)
    st.strip_mode = "mod"
    if st.overlay == "perform" or st.overlay == "notes" then st.overlay = nil; st.overlay_pinned = false end
  elseif canon == "PERFORM" then
    notes_strip.stop(st)
    st.strip_mode = "perform"
    local grp = s.groups and s.groups[s.group]
    if st.shift() then
      if st.overlay == "perform" then
        st.overlay = nil
        st.overlay_pinned = false
      else
        deckard.perform_fx()
        st.dup_active = false
        st.dup_pinned = false
        st.dup = nil
        st.overlay = "perform"
        st.overlay_pinned = true
        st.popup("PERFORM FX", (grp and grp.perform and grp.perform.name) or "Filter")
      end
    else
      if st.overlay == "perform" or st.overlay == "notes" then
        st.overlay = nil
        st.overlay_pinned = false
      end
      st.popup("PERFORM", (grp and grp.perform and grp.perform.name) or "SHIFT+PERF: FX")
    end

  -- Transport controls
  elseif canon == "PLAY" then
    if st.shift() then
      deckard.metronome(not s.metronome)
    else
      if s.playing then deckard.stop() else deckard.play() end
    end
  elseif canon == "REC" then
    local count_in = (st.shift() or st.rec_count_in) and not s.recording
    deckard.record(not s.recording, count_in)
  elseif canon == "STOP" then
    deckard.stop()
  elseif canon == "RESTART" then
    if st.shift() then deckard.set_loop(not s.looping) else deckard.restart() end
  elseif canon == "TRANSPORT_LEFT" then
    local step = st.shift() and 240 or 960
    deckard.seek(math.max(0, (s.position or 0) - step))
  elseif canon == "TRANSPORT_RIGHT" then
    local step = st.shift() and 240 or 960
    deckard.seek(math.max(0, (s.position or 0) + step))
  elseif canon == "TAP" then
    if st.shift() then deckard.metronome(not s.metronome) else tap() end
  elseif canon == "FOLLOW" then
    if st.shift() then
      if st.overlay == "grid" then
        st.overlay = nil
        st.overlay_pinned = false
      else
        st.overlay = "grid"
        st.overlay_pinned = true
        st.dup = nil
      end
    elseif st.overlay == "grid" then
      st.overlay = nil
      st.overlay_pinned = false
    else
      deckard.follow(not s.follow)
    end

  -- Step-page navigation, Keyboard/Chords category pages (LEFT/RIGHT) & Octave shift (SHIFT + LEFT/RIGHT)
  elseif canon == "LEFT" then
    if st.mode == "step" then
      local info = st.step_info(s)
      st.step_segment = st.clamp(info.seg - 1, 0, info.segments - 1)
    elseif st.mode == "keyboard" then
      if st.shift() then
        st.octave = st.clamp(st.octave - 1, -3, 3)
      else
        st.kbd_param = st.clamp((st.kbd_param or 1) - 1, 1, 2)
      end
    elseif st.mode == "chords" then
      if st.shift() then
        st.octave = st.clamp(st.octave - 1, -3, 3)
      else
        st.chord_param = st.clamp((st.chord_param or 1) - 1, 1, 4)
      end
    else
      st.octave = st.clamp(st.octave - 1, -3, 3)
    end
  elseif canon == "RIGHT" then
    if st.mode == "step" then
      local info = st.step_info(s)
      st.step_segment = st.clamp(info.seg + 1, 0, info.segments - 1)
    elseif st.mode == "keyboard" then
      if st.shift() then
        st.octave = st.clamp(st.octave + 1, -3, 3)
      else
        st.kbd_param = st.clamp((st.kbd_param or 1) + 1, 1, 2)
      end
    elseif st.mode == "chords" then
      if st.shift() then
        st.octave = st.clamp(st.octave + 1, -3, 3)
      else
        st.chord_param = st.clamp((st.chord_param or 1) + 1, 1, 4)
      end
    else
      st.octave = st.clamp(st.octave + 1, -3, 3)
    end
  end
end

function M.pad(col, row, down)
  local pad = pad_num(col, row)
  st.held_pads[pad] = down and true or false
  if down then
    st.last_held_pad = pad
  elseif st.last_held_pad == pad then
    st.last_held_pad = nil
  end
  if not down then return end
  if st.overlay == "note_repeat" and not st.overlay_pinned then
    st.nr_used = true
  end

  local s = deckard.state()
  local qp = st.active_quick_param()

  -- Active overlays / duplicate / sampling handle pads first
  if lock_overlay.pad(st, pad) then return end
  if overlays.pad(st, pad) then return end
  if sampling.pad(st, pad) then return end

  -- GROUP + Pad picks/mutes/solos/deletes Group, and pad (#groups + 1) creates a new group
  -- (or targets that Group while VOLUME / TUNE quick-param mode is active).
  if st.held_group then
    if (qp == "volume" or qp == "tune") and not (st.held_erase or st.held_mute or st.held_solo) then
      return
    end
    local base = ((st.group_bank or 1) - 1) * 8
    local g = base + pad
    local count = #(s.groups or {})
    if st.held_erase then
      if g <= count then
        deckard.delete_group(g)
        st.popup("DELETE GROUP", string.format("GRP %d", g))
      end
    elseif st.held_mute then
      st.mute_used = true
      if g <= count then deckard.mute_group(g) end
    elseif st.held_solo then
      st.solo_used = true
      if g <= count then deckard.solo_group(g) end
    elseif g <= count then
      deckard.focus_group(g)
    elseif g == count + 1 then
      deckard.add_group()
    end
    return
  end

  -- MUTE / SOLO modifiers
  if st.held_mute then
    st.mute_used = true
    deckard.mute_sound(pad)
    return
  end
  if st.held_solo then
    st.solo_used = true
    deckard.solo_sound(pad)
    return
  end

  -- Base-mode ERASE + Pad
  if st.held_erase then
    if st.mode == "keyboard" or st.mode == "chords" then
      local pitches = st.mode_pad_pitches(s, pad)
      for _, pitch in ipairs(pitches) do
        deckard.events("erase_pitch", pitch)
      end
    elseif st.shift() then
      deckard.reset_sound(pad)
    else
      deckard.erase_sound(pad)
    end
    return
  end

  -- Base-mode SELECT + Pad silently focuses sound without triggering audio or toggling a step
  if st.held_select then
    deckard.focus_sound(pad)
    return
  end

  -- Silkscreen Pad Shortcuts: SHIFT + Pads 1..16
  if st.shift() then
    if pad == 1 then
      deckard.edit("undo"); st.popup("UNDO")
    elseif pad == 2 then
      deckard.edit("redo"); st.popup("REDO")
    elseif pad == 3 then
      deckard.edit("undo_step"); st.popup("UNDO STEP")
    elseif pad == 4 then
      deckard.edit("redo_step"); st.popup("REDO STEP")
    elseif pad == 5 then
      deckard.events("quantize"); st.popup("QUANTIZE")
    elseif pad == 6 then
      deckard.events("quantize_half"); st.popup("QUANTIZE 50%")
    elseif pad == 7 then
      deckard.events("nudge_shown", -1); st.popup("NUDGE -")
    elseif pad == 8 then
      deckard.events("nudge_shown", 1); st.popup("NUDGE +")
    elseif pad == 9 then
      deckard.events("clear"); st.popup("CLEAR NOTES")
    elseif pad == 10 then
      deckard.edit("clear_modulation"); st.popup("CLEAR MOD")
    elseif pad == 11 then
      deckard.edit("copy"); st.popup("COPY")
    elseif pad == 12 then
      deckard.edit("paste"); st.popup("PASTE")
    elseif pad == 13 then
      deckard.events("transpose", -1); st.popup("SEMITONE -1")
    elseif pad == 14 then
      deckard.events("transpose", 1); st.popup("SEMITONE +1")
    elseif pad == 15 then
      deckard.events("transpose", -12); st.popup("OCTAVE -1")
    elseif pad == 16 then
      deckard.events("transpose", 12); st.popup("OCTAVE +1")
    end
    return
  end

  -- While VOLUME or TUNE quick-param mode is active, holding a pad targets that Sound cleanly
  -- without toggling sequencer steps.
  if qp == "volume" or qp == "tune" then
    return
  end

  -- Advance Auto chord voice-leading when striking a pad in Chords mode
  if st.mode == "chords" and not st.pad_silenced() and st.chord_auto_after[pad] then
    if st.chord_position == 1 or st.chord_position == #deckard.scales.positions then
      st.chord_auto = st.chord_auto_after[pad]
    end
  end

  -- Base mode pad handling (empty pads in Pad mode must not become selected)
  if st.mode == "pad" then
    if not st.sixteen_vel then
      local grp = s.groups and s.groups[s.group]
      local snd = grp and grp.sounds and grp.sounds[pad]
      if snd and snd.used then
        deckard.focus_sound(pad)
      end
    end
  elseif st.mode == "step" then
    local info = st.step_info(s)
    local at = info.first + (pad - 1 + info.seg * 16) * info.step_ticks
    deckard.step(at, info.step_ticks, s.velocity or 100)
  end
end

function M.strip(_strip_idx, _finger, kind, pos)
  st.strip_pos = pos
  st.strip_active = (kind ~= "up")
  if st.auto_held and kind ~= "up" then st.auto_used = true end
  if note_repeat.strip(st, kind, pos) then return end

  local s = deckard.state()
  if sampling.strip(st, s, kind, pos) then return end
  if notes_strip.strip(st, s, kind, pos) then return end

  if st.strip_mode == "pitch" then
    local bend = (pos - 0.5) * 2.0
    if kind == "up" then bend = 0.0 end
    deckard.strip("pitch", bend)
  elseif st.strip_mode == "mod" then
    deckard.strip("mod", pos)
  elseif st.strip_mode == "perform" then
    if kind == "down" then
      deckard.strip("perform_touch", pos)
    elseif kind == "up" then
      deckard.strip("perform_release", pos)
    else
      deckard.strip("perform", pos)
    end
  end
end

function M.encoder(steps)
  local s = deckard.state()
  local shift = st.shift()
  if st.auto_held and steps ~= 0 then st.auto_used = true end

  -- 1. Active / held quick parameter modes (highest priority)
  local qp = st.active_quick_param()
  if qp then
    if steps ~= 0 then
      st.quick_used = true
    end
    if qp == "tempo" then
      local bpm = st.clamp(s.tempo + steps * 1.0, 20.0, 400.0)
      deckard.tempo(bpm)
      st.popup(string.format("TEMPO: %.1f BPM", bpm))
    elseif qp == "tune" then
      local t = st.quick_target(s, qp)
      if t then
        if t.kind == "group" then
          local grp = s.groups and s.groups[t.group]
          local cur = (grp and grp.tune) or 0.0
          local to = st.clamp(cur + steps * 1.0, -36.0, 36.0)
          deckard.set_tune(t.group, nil, to)
          st.popup(grp_label(t.group), string.format("%+.1f ST", to))
        else
          local grp = s.groups and s.groups[t.group]
          local snd = grp and grp.sounds and grp.sounds[t.sound]
          local cur = (snd and snd.tune) or 0.0
          local to = st.clamp(cur + steps * 1.0, -36.0, 36.0)
          deckard.set_tune(t.group, t.sound, to)
          st.popup(string.format("SND %02d", t.sound), string.format("%+.1f ST", to))
        end
      end
    elseif qp == "volume" then
      local t = st.quick_target(s, qp)
      if t then
        local function step_channel_db(level_db)
          local cur_db = math.max(level_db or 0.0, -60.0)
          local raw = st.clamp(cur_db + steps * 1.0, -60.0, 10.0)
          local to_db = math.floor(raw * 100 + 0.5) / 100
          if to_db <= -60.0 then to_db = -120.0 end
          return to_db
        end
        if t.kind == "group" then
          local grp = s.groups and s.groups[t.group]
          local to_db = step_channel_db(grp and grp.level)
          deckard.set_level(t.group, nil, to_db)
          st.popup(grp_label(t.group), format_db(to_db))
        elseif t.kind == "sound" then
          local grp = s.groups and s.groups[t.group]
          local snd = grp and grp.sounds and grp.sounds[t.sound]
          local to_db = step_channel_db(snd and snd.level)
          deckard.set_level(t.group, t.sound, to_db)
          st.popup(string.format("SND %02d", t.sound), format_db(to_db))
        else
          local vol = st.clamp(s.volume + steps * 0.05, 0.0, 1.0)
          deckard.volume(vol)
          st.popup("MASTER", format_db(deckard.level_to_db(vol)))
        end
      end
    elseif qp == "velocity" then
      local vel = st.clamp((s.velocity or 100) + steps * 5, 1, 127)
      deckard.velocity(vel)
      st.popup(string.format("VELOCITY: %d", vel))
    elseif qp == "swing" then
      local sw = st.clamp(s.swing + steps * 5, 0.0, 100.0)
      deckard.swing(sw)
      st.popup(string.format("SWING: %d%%", math.floor(sw + 0.5)))
    elseif qp == "position" then
      local step_ticks = (s.grid and s.grid.step_ticks) or 240
      local start = s.pattern_start or 0
      local len = math.max(1, s.pattern_length or 3840)
      local to
      if s.song_view then
        to = math.max(0, math.floor((s.position or 0) + 0.5) + steps * step_ticks)
      else
        local rel = math.max(0, math.floor((s.pattern_position or s.position or start) - start + 0.5))
        to = st.clamp(rel + steps * step_ticks, 0, len - 1)
      end
      deckard.seek(to)
      st.popup(string.format("POS: %d", to))
    end
    return
  end

  -- Holding GROUP + encoder cycles group banks (A-H, I-P, ...)
  if st.held_group and steps ~= 0 then
    local max_bank = math.max(1, math.floor(#(s.groups or {}) / 8) + 1)
    st.group_bank = st.clamp((st.group_bank or 1) + (steps > 0 and 1 or -1), 1, max_bank)
    return
  end

  -- Holding SAMPLING + encoder flips Sampling tabs (RECORD/EDIT/SLICE/ZONE)
  if st.held_sampling and sampling.encoder(st, steps) then
    return
  end

  -- 2. Active overlays (including Note Repeat/Arp, Notes Strum, Extended Lock, held FIXED VEL, and PLUG-IN)
  if note_repeat.encoder(st, steps) then return end
  if notes_strip.encoder(st, steps) then return end
  if lock_overlay.encoder(st, steps) then return end
  if overlays.encoder(st, steps) then return end
  if plugin.encoder(st, steps) then return end

  -- 3. BROWSE toggle active
  if browse.encoder(st, steps) then return end

  -- Sampling view active: edit focused parameter / slice / zone / layer / tab
  if sampling.encoder(st, steps) then return end

  -- Mixer view: encoder adjusts channel/group/master volume by default.
  if st.mixer_view and st.overlay == nil and not st.browse then
    local t = st.quick_target(s, "volume")
    if shift then
      t = { kind = "master" }
    elseif t and t.kind == "master" then
      t = { kind = "sound", group = s.group or 1, sound = s.sound or 1 }
    end
    if t then
      local function step_channel_db(level_db)
        local cur_db = math.max(level_db or 0.0, -60.0)
        local raw = st.clamp(cur_db + steps * 1.0, -60.0, 10.0)
        local to_db = math.floor(raw * 100 + 0.5) / 100
        if to_db <= -60.0 then to_db = -120.0 end
        return to_db
      end
      if t.kind == "group" then
        local grp = s.groups and s.groups[t.group]
        local to_db = step_channel_db(grp and grp.level)
        deckard.set_level(t.group, nil, to_db)
        st.popup(grp_label(t.group), format_db(to_db))
      elseif t.kind == "sound" then
        local grp = s.groups and s.groups[t.group]
        local snd = grp and grp.sounds and grp.sounds[t.sound]
        local to_db = step_channel_db(snd and snd.level)
        deckard.set_level(t.group, t.sound, to_db)
        st.popup(string.format("SND %02d", t.sound), format_db(to_db))
      else
        local vol = st.clamp(s.volume + steps * 0.05, 0.0, 1.0)
        deckard.volume(vol)
        st.popup("MASTER", format_db(deckard.level_to_db(vol)))
      end
    end
    return
  end

  -- Keyboard / Chords parameter editing (active parameter cycled by Encoder Press or SHIFT + LEFT/RIGHT)
  if adjust_keys_param(s, steps, shift) then
    return
  end

  -- MAIN mode (MK2): F1=Volume, F2=Swing, F3=Tempo
  if st.main_active then
    if st.main_mode == "VOLUME" then
      local function step_channel_db(level_db)
        local cur_db = math.max(level_db or 0.0, -60.0)
        local raw = st.clamp(cur_db + steps * 1.0, -60.0, 10.0)
        local to_db = math.floor(raw * 100 + 0.5) / 100
        if to_db <= -60.0 then to_db = -120.0 end
        return to_db
      end
      local g = s.group or 1
      local grp = s.groups and s.groups[g]
      local snd = grp and grp.sounds and grp.sounds[s.sound or 1]
      if snd then
        local to_db = step_channel_db(snd.level)
        deckard.set_level(g, s.sound, to_db)
        st.popup(string.format("SND %02d", s.sound or 1), format_db(to_db))
      elseif grp then
        local to_db = step_channel_db(grp.level)
        deckard.set_level(g, nil, to_db)
        st.popup(grp_label(g), format_db(to_db))
      end
      return
    elseif st.main_mode == "SWING" then
      local sw = st.clamp((s.swing or 0) + steps * 5, 0.0, 100.0)
      deckard.swing(sw)
      st.popup(string.format("SWING: %d%%", math.floor(sw + 0.5)))
      return
    elseif st.main_mode == "TEMPO" then
      local bpm = st.clamp((s.tempo or 120) + steps * 1.0, 20.0, 400.0)
      deckard.tempo(bpm)
      st.popup(string.format("TEMPO: %.1f BPM", bpm))
      return
    end
  end

  -- 4. Idle fallback: navigate sounds / groups
  if shift then
    deckard.focus_group(st.clamp(s.group + steps, 1, math.max(1, #s.groups)))
  else
    deckard.focus_sound(st.clamp(s.sound + steps, 1, 16))
  end
end

-- Fast-path pad notes map for low-latency triggering straight from USB thread.
function M.pads()
  local s = deckard.state()
  local map = {
    velocity = s.velocity or 100,
    fixed_velocity = (s.fixed_velocity == true),
  }

  -- Silence fast-path audio whenever pads are consumed by a modifier or overlay.
  if st.pad_silenced(s) then
    return map
  end

  if st.mode == "pad" then
    if st.sixteen_vel then
      for i = 1, 16 do
        local col, row = pad_coords(i)
        local key = col + (row - 1) * 8
        map[key] = { s.group, s.sound, 60, velocity = st.sixteen_velocity(i) }
      end
    else
      for i = 1, 16 do
        local col, row = pad_coords(i)
        local key = col + (row - 1) * 8
        map[key] = { s.group, i, 60 }
      end
    end
  elseif st.mode == "keyboard" or st.mode == "chords" then
    for i = 1, 16 do
      local pitches, after = st.mode_pad_pitches(s, i)
      st.chord_auto_after[i] = after
      if #pitches > 0 then
        local col, row = pad_coords(i)
        local key = col + (row - 1) * 8
        local entry = { s.group, s.sound }
        for _, p in ipairs(pitches) do
          entry[#entry + 1] = p
        end
        map[key] = entry
      end
    end
  end

  return map
end

function M.leds()
  local s = deckard.state()

  -- Transport & Mode LEDs
  deckard.led("PLAY", s.playing and "on" or "dim")
  deckard.led("REC", s.recording and "on" or "off")
  deckard.led("STOP", s.playing and "dim" or "off")
  deckard.led("RESTART", (s.looping or st.held_restart) and "on" or "off")
  deckard.led("TAP", (s.metronome or st.held("TAP")) and "on" or "dim")
  deckard.led("FOLLOW", (s.follow or st.overlay == "grid") and "on" or "dim")
  deckard.led("SHIFT", st.shift() and "on" or "dim")
  local qp = st.active_quick_param()
  deckard.led("VOLUME", (qp == "volume" or qp == "velocity" or st.held("VOLUME")) and "on" or "dim")
  deckard.led("SWING", (qp == "swing" or qp == "position" or st.held("SWING")) and "on" or "dim")
  deckard.led("TEMPO", (qp == "tempo" or qp == "tune" or st.held("TEMPO")) and "on" or "dim")
  deckard.led("SAMPLING", st.sampling_is_open(s) and "on" or "dim")
  deckard.led("AUTO", s.auto_write and "on" or "dim")
  local lock_lit = (s.lock and s.lock.active) or st.overlay == "lock"
  deckard.led("LOCK", lock_lit and "on" or "dim")
  local nr = s.note_repeat
  local nr_lit = (nr and (nr.active or nr.locked)) or st.overlay == "note_repeat"
  deckard.led("NOTE_REPEAT", nr_lit and "on" or "dim")
  local ggrp = s.groups and s.groups[s.group]
  deckard.led("GROUP", (ggrp and ggrp.palette) or WHITE, st.held_group and "on" or "dim")
  deckard.led("SELECT", (st.held_select or st.overlay == "events") and "on" or "dim")
  deckard.led("SOLO", st.held_solo and "on" or "dim")
  deckard.led("MUTE", st.held_mute and "on" or "dim")
  deckard.led("ERASE", st.held_erase and "on" or "dim")

  local main = st.main_active
  local padm = st.held_pad_mode
  deckard.led("F1", ((main and st.main_mode == "VOLUME") or padm) and "on" or "dim")
  deckard.led("F2", ((main and st.main_mode == "SWING") or padm) and "on" or "dim")
  deckard.led("F3", ((main and st.main_mode == "TEMPO") or padm) and "on" or "dim")

  -- Mode buttons
  deckard.led("PAD_MODE", st.mode == "pad" and "on" or "dim")
  deckard.led("KEYBOARD", st.mode == "keyboard" and "on" or "dim")
  deckard.led("CHORDS", st.mode == "chords" and "on" or "dim")
  deckard.led("STEP", st.mode == "step" and "on" or "dim")

  -- NAV and VIEW/NAVIGATE are separate physical LEDs on the MK2. NAV shows
  -- only while its page-navigation modifier is held; MIX and the software
  -- view overlay continue to use the flashing/steady VIEW LED.
  deckard.led("NAV", st.held_nav and "on" or "dim")
  local view_led = "dim"
  if st.mixer_view then
    view_led = (math.floor(deckard.now() * 4) % 2 == 0) and "on" or "dim"
  elseif st.overlay == "navigate" then
    view_led = "on"
  end
  deckard.led("NAVIGATE", view_led)

  -- Strip mode buttons
  deckard.led("PITCH", st.strip_mode == "pitch" and "on" or "dim")
  deckard.led("MOD", st.strip_mode == "mod" and "on" or "dim")
  deckard.led("PERFORM", st.strip_mode == "perform" and "on" or "dim")
  deckard.led("NOTES", st.strip_mode == "notes" and "on" or "dim")

  -- Touch strip 25 LEDs
  if notes_strip.strip_leds(st, s) then
    -- handled by notes_strip
  elseif st.strip_active then
    local seg = math.floor(st.strip_pos * 24 + 0.5) + 1
    for i = 1, 25 do
      if st.strip_mode == "pitch" then
        local center = 13
        local lit = (seg >= center and i >= center and i <= seg) or
                    (seg < center and i <= center and i >= seg)
        deckard.strip_led(i, lit and "on" or "off")
      else
        deckard.strip_led(i, i <= seg and "on" or "off")
      end
    end
  elseif st.strip_mode == "perform" then
    local grp = s.groups and s.groups[s.group]
    if grp and grp.perform then
      local seg = math.floor((grp.perform.pos or 0.5) * 24 + 0.5) + 1
      for i = 1, 25 do
        local near = math.abs(i - seg) <= 1
        deckard.strip_led(i, near and (grp.perform.touched and "on" or "dim") or "off")
      end
    else
      for i = 1, 25 do deckard.strip_led(i, "off") end
    end
  else
    for i = 1, 25 do deckard.strip_led(i, "off") end
  end

  -- Navigation arrow LEDs (default off; lit in keyboard/chords for octave and held GROUP for banks)
  if st.held_group then
    local max_bank = math.max(1, math.floor(#(s.groups or {}) / 8) + 1)
    local bank = st.group_bank or 1
    deckard.led("LEFT", bank > 1 and "on" or "dim")
    deckard.led("RIGHT", bank < max_bank and "on" or "dim")
  elseif st.mode == "keyboard" then
    if st.shift() then
      deckard.led("LEFT", st.held("LEFT") and "on" or (st.octave > -3 and "on" or "dim"))
      deckard.led("RIGHT", st.held("RIGHT") and "on" or (st.octave < 3 and "on" or "dim"))
    else
      local p = st.kbd_param or 1
      deckard.led("LEFT", st.held("LEFT") and "on" or (p > 1 and "on" or "dim"))
      deckard.led("RIGHT", st.held("RIGHT") and "on" or (p < 2 and "on" or "dim"))
    end
  elseif st.mode == "chords" then
    if st.shift() then
      deckard.led("LEFT", st.held("LEFT") and "on" or (st.octave > -3 and "on" or "dim"))
      deckard.led("RIGHT", st.held("RIGHT") and "on" or (st.octave < 3 and "on" or "dim"))
    else
      local p = st.chord_param or 1
      deckard.led("LEFT", st.held("LEFT") and "on" or (p > 1 and "on" or "dim"))
      deckard.led("RIGHT", st.held("RIGHT") and "on" or (p < 4 and "on" or "dim"))
    end
  elseif st.mode == "step" then
    local info = st.step_info(s)
    deckard.led("LEFT", info.seg > 0 and "on" or "dim")
    deckard.led("RIGHT", info.seg < info.segments - 1 and "on" or "dim")
  else
    deckard.led("LEFT", "on")
    deckard.led("RIGHT", "on")
  end

  -- Browse & Overlay button LEDs
  note_repeat.leds(st, s)
  notes_strip.leds(st)
  browse.leds(st, s)
  plugin.leds(st, s)

  -- Base Pad LEDs (may be overridden by overlays.leds below)
  if st.held_group then
    local muting_grp = st.held_mute or st.held_solo
    local base = ((st.group_bank or 1) - 1) * 8
    local count = #(s.groups or {})
    for i = 1, 16 do
      local gidx = base + i
      if gidx <= count then
        local g = s.groups[gidx]
        local bright = (muting_grp and (not g.muted)) or (not muting_grp and gidx == s.group)
        local shade = (s.playing and g.playing and not st.held_pads[i]) and "flash" or (bright and "on" or "dim")
        deckard.pad_led(i, g.palette or WHITE, shade)
      elseif gidx == count + 1 then
        deckard.pad_led(i, WHITE, "dim")
      else
        deckard.pad_led(i, "off")
      end
    end
  elseif st.mode == "pad" or st.held_mute or st.held_solo or st.held_select then
    local grp = s.groups[s.group]
    local sounds = (grp and grp.sounds) or {}
    local muting = st.held_mute or st.held_solo
    if st.sixteen_vel and not (st.held_mute or st.held_solo or st.held_select) then
      local spal = (grp and grp.palette) or WHITE
      local snd = sounds[s.sound]
      local any_held = false
      for i = 1, 16 do if st.held_pads[i] then any_held = true break end end
      local hit_pad = {}
      if snd and snd.hit_vels then
        for _, v in ipairs(snd.hit_vels) do
          local best, best_d = 1, 999
          for j = 1, 16 do
            local pv = st.sixteen_velocity(j)
            local d = math.abs(v - pv)
            if d < best_d then best_d = d; best = j end
          end
          hit_pad[best] = true
        end
      elseif snd and snd.playing then
        for i = 1, 16 do hit_pad[i] = true end
      end
      for i = 1, 16 do
        local bright = math.floor(10 + (i - 1) * (127 - 10) / 15 + 0.5)
        if st.held_pads[i] then
          deckard.pad_led(i, WHITE, "on")
        elseif (not any_held) and hit_pad[i] then
          deckard.pad_led(i, WHITE, "on")
        else
          deckard.pad_led(i, spal, bright)
        end
      end
    else
      for i = 1, 16 do
        local sound = sounds[i]
        local held = st.held_pads[i]
        local gpal = (grp and grp.palette) or WHITE
        if not sound or not sound.used then
          deckard.pad_led(i, "off")
        elseif muting then
          if held then
            deckard.pad_led(i, WHITE, "on")
          elseif sound.playing then
            deckard.pad_led(i, WHITE, "on")
          else
            deckard.pad_led(i, gpal, (not sound.muted) and "on" or "dim")
          end
        else
          local chosen = sound.selected or i == s.sound
          if held or sound.playing then
            deckard.pad_led(i, WHITE, "on")
          else
            deckard.pad_led(i, gpal, chosen and "on" or "dim")
          end
        end
      end
    end
  elseif st.mode == "keyboard" or st.mode == "chords" then
    local grp = s.groups[s.group]
    local snd = grp and grp.sounds and grp.sounds[s.sound]
    -- Keyboard/Chords use the focused Sound's colour, as the normal pad
    -- view does.  White is reserved for root-note highlighting and the
    -- dedicated 16-Velocities interaction below.
    local pal = (snd and snd.used and snd.palette) or (grp and grp.palette) or WHITE
    local root_pc = ((s.scale and s.scale.root) or 60) % 12
    local active_pitches = {}
    if snd and snd.hits then
      for _, p in ipairs(snd.hits) do active_pitches[p] = true end
    end
    if snd and snd.held then
      for _, p in ipairs(snd.held) do active_pitches[p] = true end
    end
    if snd and snd.held_notes then
      for _, p in ipairs(snd.held_notes) do active_pitches[p] = true end
    end
    for i = 1, 16 do
      if st.held_pads[i] then
        local pitches = st.mode_pad_pitches(s, i)
        for _, p in ipairs(pitches) do active_pitches[p] = true end
      end
    end
    for i = 1, 16 do
      local pitches, _, note = st.mode_pad_pitches(s, i)
      if #pitches == 0 then
        deckard.pad_led(i, "off")
      else
        local held = st.held_pads[i]
        local active = false
        if st.mode == "keyboard" then
          for _, p in ipairs(pitches) do
            if active_pitches[p] then active = true break end
          end
        else
          active = (note and active_pitches[note]) or false
        end
        if held or active then
          deckard.pad_led(i, pal, "on")
        elseif note and note % 12 == root_pc then
          -- Root markers are white only while idle.  A pressed or sounding
          -- root pad must stay in the Keyboard/Chords palette.
          deckard.pad_led(i, WHITE, "on")
        else
          deckard.pad_led(i, pal, "dim")
        end
      end
    end
  elseif st.mode == "step" then
    local info = st.step_info(s)
    local grp = s.groups and s.groups[s.group]
    local pal = (grp and grp.palette) or WHITE
    for i = 1, 16 do
      local offset = (i - 1 + info.seg * 16) * info.step_ticks
      local has_step = offset < info.range_w and st.has_step_note(s, info.first + offset, info.step_ticks)
      if info.playing_step == i then
        deckard.pad_led(i, WHITE, "on")
      elseif has_step then
        deckard.pad_led(i, pal, st.held_pads[i] and "flash" or "on")
      else
        deckard.pad_led(i, "off")
      end
    end
  end

  overlays.leds(st, s)
  lock_overlay.leds(st, s)
  if not st.held_group and not st.dup_active then
    sampling.leds(st, s)
  end
end

function M.screen()
  screen.draw(st, deckard.state())
end

return M
