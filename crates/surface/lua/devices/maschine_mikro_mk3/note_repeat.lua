-- Maschine Mikro MK3 Note Repeat & Arpeggiator overlay.
-- Clean-room Deckard Lua script.

local N = {}

N.REPEAT_PARAMS = {
  { key = "rate",      label = "RATE" },
  { key = "rate_unit", label = "UNIT" },
  { key = "gate",      label = "GATE" },
  { key = "hold",      label = "HOLD", toggle = true },
  { key = "locked",    label = "LOCK", toggle = true },
}

-- Matches Deckard's Arp Main (1..9) + Advanced (10..15) pages.
N.ARP_PARAMS = {
  { key = "type",      label = "TYPE" },
  { key = "rate",      label = "RATE" },
  { key = "rate_unit", label = "UNIT" },
  { key = "sequence",  label = "SEQUENCE" },
  { key = "octaves",   label = "OCTAVES" },
  { key = "dynamic",   label = "DYNAMIC" },
  { key = "gate",      label = "GATE" },
  { key = "hold",      label = "HOLD", toggle = true },
  { key = "locked",    label = "LOCK", toggle = true },
  { key = "retrigger", label = "RETRIGGER" },
  { key = "repeat",    label = "REPEAT" },
  { key = "offset",    label = "OFFSET" },
  { key = "inversion", label = "INVERSION" },
  { key = "min_key",   label = "MIN. KEY" },
  { key = "max_key",   label = "MAX. KEY" },
}

local ARP_ADV_INDEX = 10

local STRIP_ZONES = {
  { 1, 6 },
  { 8, 12 },
  { 14, 18 },
  { 20, 25 },
}

function N.is_arp(st)
  return st.mode == "keyboard" or st.mode == "chords"
end

function N.params(st)
  return N.is_arp(st) and N.ARP_PARAMS or N.REPEAT_PARAMS
end

function N.current(st)
  local list = N.params(st)
  local idx = st.clamp(st.nr_param or 1, 1, #list)
  return list[idx], idx, #list
end

function N.param_display(s, param)
  local r = (s and s.note_repeat) or {}
  if param.key == "hold" then
    return param.label, (r.hold == true) and "ON" or "OFF"
  elseif param.key == "locked" then
    return param.label, (r.locked == true) and "ON" or "OFF"
  end
  local set = r.settings and r.settings[param.key]
  if set then
    return set.name or param.label, set.text or "--"
  end
  return param.label, "--"
end

local function mark_used(st)
  if st.overlay == "note_repeat" and not st.overlay_pinned then
    st.nr_used = true
  end
end

local function close_overlay(st)
  st.overlay = nil
  st.overlay_pinned = false
  st.nr_used = false
  st.nr_strip_preset = nil
end

function N.button(st, canon, down)
  local s = deckard.state()
  local r = s.note_repeat or {}
  local shift = st.shift()

  if canon == "NOTE_REPEAT" then
    if down then
      st.clear_quick_param()
      st.dup_active = false
      st.dup_pinned = false
      st.dup = nil
      st.dup_flash = nil
      if shift then
        st.nr_shift_down = true
        local is_keys = N.is_arp(st)
        local arp_running = is_keys and ((st.overlay == "note_repeat" and r.active) or (r.locked == true and r.active == true))
        if arp_running then
          close_overlay(st)
          deckard.note_repeat("locked", false)
          deckard.note_repeat("on", false)
          st.popup("ARP", "OFF")
        else
          if not is_keys then
            st.mode = "keyboard"
            deckard.keyboard_mode(true)
          else
            deckard.keyboard_mode(true)
          end
          st.sixteen_vel = false
          st.overlay = "note_repeat"
          st.overlay_pinned = true
          st.nr_used = false
          st.nr_strip_preset = nil
          st.nr_param = st.nr_param or 1
          deckard.note_repeat("locked", true)
          deckard.note_repeat("on", true)
          st.popup("ARP", "LOCKED ON")
        end
      else
        st.nr_shift_down = false
        if st.overlay == "note_repeat" and st.overlay_pinned then
          close_overlay(st)
          deckard.note_repeat("on", false)
          st.popup(N.is_arp(st) and "ARP" or "NOTE REPEAT", r.locked and "LOCKED" or "OFF")
        else
          st.overlay = "note_repeat"
          st.overlay_pinned = false
          st.nr_used = false
          st.nr_strip_preset = nil
          st.nr_param = st.nr_param or 1
          deckard.note_repeat("on", true)
          st.popup(N.is_arp(st) and "ARP" or "NOTE REPEAT", "ON")
        end
      end
    else
      if st.nr_shift_down then
        st.nr_shift_down = false
        return true
      end
      if st.overlay == "note_repeat" and not st.overlay_pinned then
        if st.nr_used then
          close_overlay(st)
          if not r.locked then
            deckard.note_repeat("on", false)
          end
        else
          st.overlay_pinned = true
        end
      end
    end
    return true
  end

  if st.overlay ~= "note_repeat" then
    return false
  end

  if canon == "LEFT" or canon == "RIGHT" then
    if not down then return true end
    mark_used(st)
    local list = N.params(st)
    local cur = st.clamp(st.nr_param or 1, 1, #list)
    local dir = canon == "RIGHT" and 1 or -1
    if shift and N.is_arp(st) then
      if dir > 0 then
        st.nr_param = cur < ARP_ADV_INDEX and ARP_ADV_INDEX or #list
      else
        st.nr_param = cur >= ARP_ADV_INDEX and 1 or 1
      end
    elseif shift then
      st.nr_param = dir > 0 and #list or 1
    else
      st.nr_param = st.clamp(cur + dir, 1, #list)
    end
    return true
  end

  return false
end

function N.encoder(st, steps)
  if st.overlay ~= "note_repeat" or steps == 0 then return false end
  mark_used(st)
  local s = deckard.state()
  local r = s.note_repeat or {}
  local param, idx = N.current(st)
  st.nr_param = idx

  if param.key == "hold" then
    local next_hold = steps > 0
    if next_hold ~= (r.hold == true) then
      deckard.note_repeat("hold", next_hold)
    end
    return true
  elseif param.key == "locked" then
    local next_lock = steps > 0
    if next_lock ~= (r.locked == true) then
      deckard.note_repeat("locked", next_lock)
    end
    return true
  end

  local set = r.settings and r.settings[param.key]
  if not set then return true end
  local step = set.step or 1
  local mult = (step < 0.1 and not st.shift()) and 5 or 1
  local raw = st.clamp((set.value or set.min) + steps * mult * step, set.min, set.max)
  local to = math.floor((raw - set.min) / step + 0.5) * step + set.min
  to = st.clamp(math.floor(to * 100 + 0.5) / 100, set.min, set.max)
  if to ~= set.value then
    deckard.note_repeat(param.key, to)
  end
  return true
end

function N.encoder_press(st)
  if st.overlay ~= "note_repeat" then return false end
  mark_used(st)
  local s = deckard.state()
  local r = s.note_repeat or {}
  local param = N.current(st)

  if st.shift() or param.key == "hold" then
    local next_hold = not (r.hold == true)
    deckard.note_repeat("hold", next_hold)
    st.popup("HOLD", next_hold and "ON" or "OFF")
    return true
  end

  if param.key == "gate" then
    deckard.note_repeat("gate", 1.0)
    st.popup("GATE RESET", "100%")
    return true
  end

  local next_lock = not (r.locked == true)
  deckard.note_repeat("locked", next_lock)
  st.popup("REPEAT LOCK", next_lock and "ON" or "OFF")
  return true
end

function N.strip(st, kind, pos)
  if st.overlay ~= "note_repeat" then return false end
  if kind == "up" then
    st.nr_strip_preset = nil
    return true
  end
  mark_used(st)
  local s = deckard.state()
  local r = s.note_repeat or {}
  local count = (r.presets and #r.presets > 0) and math.min(#r.presets, #STRIP_ZONES) or #STRIP_ZONES
  local preset = st.clamp(math.floor(pos * count) + 1, 1, count)
  if kind == "down" or preset ~= st.nr_strip_preset then
    st.nr_strip_preset = preset
    deckard.note_repeat("preset", preset)
    local pname = (r.presets and r.presets[preset]) or ("PRESET " .. preset)
    st.popup("RATE PRESET", pname)
  end
  return true
end

function N.leds(st, s)
  if st.overlay ~= "note_repeat" then return false end
  local _, idx, count = N.current(st)
  local active_left = idx > 1
  local active_right = idx < count
  deckard.led("LEFT", active_left and (st.held("LEFT") and "on" or "dim") or "off")
  deckard.led("RIGHT", active_right and (st.held("RIGHT") and "on" or "dim") or "off")

  -- Light the 4 Rate preset zones across the 25-LED touch strip (with 1-LED gaps).
  local r = (s and s.note_repeat) or {}
  local active_preset = st.nr_strip_preset or r.preset or 0
  for i = 1, 25 do
    deckard.strip_led(i, "off")
  end
  for p = 1, #STRIP_ZONES do
    local z = STRIP_ZONES[p]
    local state = (active_preset == p) and "on" or "dim"
    for i = z[1], z[2] do
      deckard.strip_led(i, state)
    end
  end
  return true
end

return N
