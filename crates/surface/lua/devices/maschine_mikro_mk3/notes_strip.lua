-- Maschine Mikro MK3 Smart Strip NOTES (Strum) mode & optional Strum Setup overlay.
-- Clean-room Deckard Lua script.

local N = {}

N.MODES = { "auto", "chord", "scale" }
N.MODE_LABELS = { auto = "AUTO", chord = "CHORD STRINGS", scale = "SCALE" }
N.PARAMS = { "MODE", "SPREAD" }

local STRUM_VELOCITY = 100

local function ensure_state(st)
  if not st.notes_strum then
    st.notes_strum = {
      mode = "auto",
      spread = 1,
      param = 1,
      sounding = nil,
      zone = nil,
      last_pos = nil,
      last_time = nil,
    }
  end
  return st.notes_strum
end

function N.reset(st)
  st.notes_strum = {
    mode = "auto",
    spread = 1,
    param = 1,
    sounding = nil,
    zone = nil,
    last_pos = nil,
    last_time = nil,
  }
end

function N.stop(st)
  local ns = ensure_state(st)
  local playing = ns.sounding
  if not playing then return end
  ns.sounding = nil
  for _, p in ipairs(playing.pitches) do
    deckard.strip_note(playing.sound, p, playing.velocity, false)
  end
end

local function held_pad_list(st)
  local out = {}
  for i = 1, 16 do
    if st.held_pads and st.held_pads[i] then
      out[#out + 1] = i
    end
  end
  return out
end

local function expand_chord_strings(st, s, pitches, spread)
  local seen = {}
  local uniq = {}
  for _, p in ipairs(pitches or {}) do
    if p >= 0 and p <= 127 and not seen[p] then
      seen[p] = true
      uniq[#uniq + 1] = p
    end
  end
  table.sort(uniq)
  if spread >= 2 then
    local base_len = #uniq
    for i = 1, base_len do
      local oct = uniq[i] + 12
      if oct <= 127 and not seen[oct] then
        seen[oct] = true
        uniq[#uniq + 1] = oct
      end
    end
    table.sort(uniq)
  end
  local out = {}
  for i, p in ipairs(uniq) do
    out[#out + 1] = {
      id = "cstr:" .. i .. ":" .. p,
      sound = s.sound or 1,
      pitches = { p },
      label = st.note_label(s, p),
    }
  end
  return out
end

function N.targets(st, s)
  local ns = ensure_state(st)
  local held = held_pad_list(st)
  local snd_idx = s.sound or 1

  if ns.mode == "chord" then
    local pad = (#held > 0) and held[1] or 1
    local pitches = st.mode_pad_pitches(s, pad, "chords")
    if #pitches == 0 then
      local base = st.keyboard_base(s)
      pitches = deckard.chord(base, {
        mode = 1,
        type = st.chord_types and st.chord_types.chromatic or 4,
        position = st.chord_position or 10,
        root = (s.scale and s.scale.root) or 60,
      }, st.chord_auto) or { base }
    end
    return expand_chord_strings(st, s, pitches, ns.spread)
  end

  if ns.mode == "scale" then
    local list = (#held > 0) and held or { 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16 }
    local base = st.keyboard_base(s)
    local out = {}
    for _, pad in ipairs(list) do
      local p = st.degree_note(s, base, pad - 1)
      if p then
        out[#out + 1] = {
          id = "scale:" .. pad .. ":" .. p,
          sound = snd_idx,
          pitches = { p },
          label = st.note_label(s, p),
        }
      end
    end
    return out
  end

  -- Default "auto" mode matching hardware manual:
  -- Chords (1 pad held) -> guitar-style chord strings;
  -- Chords (0 or 2+ held) -> strum chord pads;
  -- Keyboard -> strum scale notes; Pad/Step -> strum held or all 16 sounds.
  if st.mode == "chords" then
    if #held == 1 then
      local pitches = st.mode_pad_pitches(s, held[1], "chords")
      if #pitches > 0 then
        return expand_chord_strings(st, s, pitches, ns.spread)
      end
    end
    local list = (#held > 0) and held or { 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16 }
    local out = {}
    for _, pad in ipairs(list) do
      local pitches = st.mode_pad_pitches(s, pad, "chords")
      if #pitches > 0 then
        out[#out + 1] = {
          id = "cpad:" .. pad,
          sound = snd_idx,
          pitches = pitches,
          label = string.format("CHD %02d", pad),
        }
      end
    end
    return out
  elseif st.mode == "keyboard" then
    local list = (#held > 0) and held or { 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16 }
    local out = {}
    for _, pad in ipairs(list) do
      local pitches = st.mode_pad_pitches(s, pad, "keyboard")
      if #pitches > 0 then
        out[#out + 1] = {
          id = "kpad:" .. pad .. ":" .. pitches[1],
          sound = snd_idx,
          pitches = pitches,
          label = st.note_label(s, pitches[1]),
        }
      end
    end
    return out
  end

  local list = (#held > 0) and held or { 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16 }
  local grp = s.groups and s.groups[s.group]
  local out = {}
  for _, pad in ipairs(list) do
    local snd = grp and grp.sounds and grp.sounds[pad]
    local pitch = (snd and snd.base_key) or 60
    out[#out + 1] = {
      id = "pad:" .. pad,
      sound = pad,
      pitches = { pitch },
      label = string.format("SND %02d", pad),
    }
  end
  return out
end

local function strum_velocity(st, s, kind, pos, now)
  local ns = ensure_state(st)
  local fixed_vel = st.clamp(math.floor((s.velocity or STRUM_VELOCITY) + 0.5), 1, 127)
  if s.fixed_velocity then
    ns.last_pos = pos
    ns.last_time = now
    return fixed_vel
  end
  local vel = STRUM_VELOCITY
  if kind == "move" and ns.last_pos ~= nil and ns.last_time ~= nil then
    local dt = now - ns.last_time
    if dt > 0.0005 then
      local speed = math.abs(pos - ns.last_pos) / dt
      vel = st.clamp(math.floor(64 + math.min(speed / 10.0, 1.0) * 63 + 0.5), 64, 127)
    end
  end
  ns.last_pos = pos
  ns.last_time = now
  return vel
end

function N.button(st, canon, down)
  local s = deckard.state()
  local ns = ensure_state(st)
  local shift = st.shift()

  if canon == "NOTES" then
    if not down then return true end
    st.strip_mode = "notes"
    if shift then
      st.clear_quick_param()
      if st.overlay == "notes" then
        st.overlay = nil
        st.overlay_pinned = false
      else
        st.dup_active = false
        st.dup_pinned = false
        st.dup = nil
        st.overlay = "notes"
        st.overlay_pinned = true
        st.popup("NOTES STRUM", N.MODE_LABELS[ns.mode] or "AUTO")
      end
    else
      if st.overlay == "perform" or st.overlay == "notes" then
        st.overlay = nil
        st.overlay_pinned = false
      end
      local list = N.targets(st, s)
      st.popup("NOTES STRIP", string.format("%d ZONES", #list))
    end
    return true
  end

  if st.overlay == "notes" and (canon == "LEFT" or canon == "RIGHT") then
    if not down then return true end
    local dir = canon == "RIGHT" and 1 or -1
    ns.param = st.clamp((ns.param or 1) + dir, 1, #N.PARAMS)
    return true
  end

  return false
end

function N.encoder(st, steps)
  if st.overlay ~= "notes" or steps == 0 then return false end
  local ns = ensure_state(st)
  local dir = steps > 0 and 1 or -1
  if (ns.param or 1) == 1 then
    local idx = 1
    for i, m in ipairs(N.MODES) do
      if m == ns.mode then idx = i; break end
    end
    ns.mode = N.MODES[((idx - 1 + dir) % #N.MODES) + 1]
    N.stop(st)
  else
    ns.spread = ns.spread == 1 and 2 or 1
    N.stop(st)
  end
  return true
end

function N.encoder_press(st)
  if st.overlay ~= "notes" then return false end
  local ns = ensure_state(st)
  ns.spread = ns.spread == 1 and 2 or 1
  N.stop(st)
  st.popup("CHORD SPREAD", ns.spread == 2 and "2 OCTAVES" or "1 OCTAVE")
  return true
end

function N.strip(st, s, kind, pos)
  if st.strip_mode ~= "notes" then return false end
  local ns = ensure_state(st)
  if kind == "up" then
    N.stop(st)
    ns.zone = nil
    ns.last_pos = nil
    ns.last_time = nil
    return true
  end

  local now = deckard.now()
  local targets = N.targets(st, s)
  if #targets == 0 then
    N.stop(st)
    ns.zone = nil
    return true
  end

  local z = st.clamp(math.floor(pos * #targets) + 1, 1, #targets)
  local item = targets[z]
  ns.zone = z
  if ns.sounding and ns.sounding.id == item.id and kind ~= "down" then
    strum_velocity(st, s, kind, pos, now)
    return true
  end

  N.stop(st)
  local vel = strum_velocity(st, s, kind, pos, now)
  ns.sounding = {
    id = item.id,
    sound = item.sound,
    pitches = item.pitches,
    velocity = vel,
    label = item.label,
  }
  for _, p in ipairs(item.pitches) do
    deckard.strip_note(item.sound, p, vel, true)
  end
  return true
end

function N.strip_leds(st, s)
  if st.strip_mode ~= "notes" then return false end
  local ns = ensure_state(st)
  local targets = N.targets(st, s)
  local count = math.max(1, #targets)

  for i = 1, 25 do
    deckard.strip_led(i, "off")
  end

  -- Light subtle dim markers for available strings/zones when <= 8, or endpoints otherwise.
  if count <= 8 then
    for k = 1, count do
      local c = st.clamp(math.floor(((k - 0.5) * 25 / count) + 0.5), 1, 25)
      deckard.strip_led(c, "dim")
    end
  else
    deckard.strip_led(1, "dim")
    deckard.strip_led(13, "dim")
    deckard.strip_led(25, "dim")
  end

  if st.strip_active then
    local z = ns.zone or st.clamp(math.floor((st.strip_pos or 0) * count) + 1, 1, count)
    local a = st.clamp(math.floor((z - 1) * 25 / count) + 1, 1, 25)
    local b = st.clamp(math.max(a, math.floor(z * 25 / count)), 1, 25)
    for i = a, b do
      deckard.strip_led(i, "on")
    end
  end
  return true
end

function N.leds(st)
  if st.overlay ~= "notes" then return false end
  local ns = ensure_state(st)
  local p = ns.param or 1
  deckard.led("LEFT", p > 1 and (st.held("LEFT") and "on" or "dim") or "off")
  deckard.led("RIGHT", p < #N.PARAMS and (st.held("RIGHT") and "on" or "dim") or "off")
  return true
end

return N
