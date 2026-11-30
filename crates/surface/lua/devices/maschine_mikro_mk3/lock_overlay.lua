-- Maschine Mikro MK3 Extended Lock overlay (SHIFT + LOCK):
-- 64-slot Lock Snapshots across 4 Banks, UPDATE / ERASE-slot delete, and Morph settings.
-- Clean-room Deckard Lua script.

local L = {}

local WHITE = 16
local RED = 0
local BANKS = 4

L.MODES = { "Travel", "Target" }
L.TIMES = { "1/2 Bar", "1 Bar", "2 Bars", "4 Bars", "8 Bars", "16 Bars" }
L.GRIDS = { "1/8", "1/4", "1/2", "Bar" }

function L.params(l)
  if l and l.morph then
    return { "BANK", "MORPH", "MODE", "TIME", "UPDATE" }
  end
  return { "BANK", "MORPH", "UPDATE" }
end

function L.current_param(st, l)
  local list = L.params(l)
  local idx = st.clamp(st.lock_param or 1, 1, #list)
  return list[idx], idx, #list
end

function L.button(st, canon, down)
  local s = deckard.state()
  local l = s.lock or {}
  local shift = st.shift()

  if canon == "LOCK" then
    if not down then return true end
    if st.overlay == "lock" then
      st.overlay = nil
      st.overlay_pinned = false
      return true
    end
    if shift then
      st.clear_overlays()
      st.overlay = "lock"
      st.overlay_pinned = true
      st.lock_param = st.lock_param or 1
      st.popup("EXTENDED LOCK", string.format("BANK %d/%d", l.bank or 1, math.max(1, l.banks or 1)))
      return true
    end
    deckard.lock("button")
    st.popup("LOCK", l.active and "OFF" or "ON")
    return true
  end

  if st.overlay ~= "lock" then
    return false
  end

  if canon == "LEFT" or canon == "RIGHT" then
    if not down then return true end
    local _, idx, count = L.current_param(st, l)
    local dir = canon == "RIGHT" and 1 or -1
    st.lock_param = st.clamp(idx + dir, 1, count)
    return true
  end

  return false
end

function L.pad(st, pad)
  if st.overlay ~= "lock" then return false end
  local s = deckard.state()
  local l = s.lock or {}
  local bank = l.bank or 1
  local slot = (bank - 1) * 16 + pad
  local taken = l.slots and l.slots[slot]

  if st.held_erase then
    if taken then
      deckard.lock("delete_slot", slot)
      st.popup("DEL SNAPSHOT", string.format("SLOT %d", slot))
    end
    return true
  end

  deckard.lock("pad", pad)
  st.popup(taken and "LOCK RECALL" or "LOCK SAVED", string.format("SLOT %d", slot))
  return true
end

function L.encoder(st, steps)
  if st.overlay ~= "lock" or steps == 0 then return false end
  local s = deckard.state()
  local l = s.lock or {}
  local param, idx = L.current_param(st, l)
  st.lock_param = idx
  local dir = steps > 0 and 1 or -1

  if param == "BANK" then
    local bank = l.bank or 1
    if (dir < 0 and bank > 1) or (dir > 0 and bank < BANKS) then
      deckard.lock("bank", dir)
    end
  elseif param == "MORPH" then
    local want = dir > 0
    if want ~= (l.morph == true) then
      deckard.lock("morph", want and 1 or 0)
    end
  elseif param == "MODE" and l.morph then
    local to = st.clamp((l.mode or 0) + dir, 0, #L.MODES - 1)
    if to ~= (l.mode or 0) then
      deckard.lock("morph_mode", to)
    end
  elseif param == "TIME" and l.morph then
    if (l.mode or 0) == 1 then
      local to = st.clamp((l.grid or 0) + steps, 0, #L.GRIDS - 1)
      if to ~= (l.grid or 0) then deckard.lock("morph_grid", to) end
    else
      local to = st.clamp((l.time or 0) + steps, 0, #L.TIMES - 1)
      if to ~= (l.time or 0) then deckard.lock("morph_time", to) end
    end
  elseif param == "UPDATE" and l.focus then
    deckard.lock("update")
    st.popup("LOCK UPDATED", string.format("SLOT %d", l.focus))
  end
  return true
end

function L.encoder_press(st)
  if st.overlay ~= "lock" then return false end
  local s = deckard.state()
  local l = s.lock or {}

  if st.held_erase then
    if l.focus then
      deckard.lock("delete")
      st.popup("DEL SNAPSHOT", string.format("SLOT %d", l.focus))
    end
    return true
  end

  if st.shift() then
    if l.focus then
      deckard.lock("update")
      st.popup("LOCK UPDATED", string.format("SLOT %d", l.focus))
    end
    return true
  end

  local param = L.current_param(st, l)
  if param == "MORPH" then
    local next_m = not (l.morph == true)
    deckard.lock("morph", next_m and 1 or 0)
    st.popup("MORPH", next_m and "ON" or "OFF")
  elseif param == "MODE" and l.morph then
    local next_mode = (l.mode or 0) == 0 and 1 or 0
    deckard.lock("morph_mode", next_mode)
    st.popup("MORPH MODE", L.MODES[next_mode + 1])
  elseif param == "TIME" and l.morph then
    if (l.mode or 0) == 1 then
      local next_g = ((l.grid or 0) + 1) % #L.GRIDS
      deckard.lock("morph_grid", next_g)
    else
      local next_t = ((l.time or 0) + 1) % #L.TIMES
      deckard.lock("morph_time", next_t)
    end
  elseif l.focus then
    deckard.lock("update")
    st.popup("LOCK UPDATED", string.format("SLOT %d", l.focus))
  end
  return true
end

function L.leds(st, s)
  if st.overlay ~= "lock" then return false end
  local l = (s and s.lock) or {}
  local _, idx, count = L.current_param(st, l)
  deckard.led("LEFT", idx > 1 and (st.held("LEFT") and "on" or "dim") or "off")
  deckard.led("RIGHT", idx < count and (st.held("RIGHT") and "on" or "dim") or "off")

  local bank = l.bank or 1
  local pal = st.held_erase and RED or WHITE
  for i = 1, 16 do
    local at = (bank - 1) * 16 + i
    if l.slots and l.slots[at] then
      deckard.pad_led(i, pal, (l.focus == at and not st.held_erase) and "on" or "dim")
    else
      deckard.pad_led(i, "off")
    end
  end
  return true
end

return L
