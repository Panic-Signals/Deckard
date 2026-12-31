-- The full-size MK3's dedicated DUPLICATE is a modifier on the current page.
local widgets = require("lib.widgets")

local duplicate = {}
local source, source_group, destination, target_group
local with_events = false
local mode, pinned
local pattern_chord, scene_chord
local group_bank
local copy_pads = {}

local function reset(next_mode)
  source, source_group, destination, target_group = nil, nil, nil, nil
  with_events = false
  mode = next_mode
  group_bank = nil
end

local function arranger_mode()
  return deckard.state().song_view and "section" or "scene"
end

local function arranger(s)
  if mode == "scene" then return require("pages.scene"), s.scenes end
  if mode == "section" then return require("pages.song"), s.sections end
end

function duplicate.section_mode()
  return mode == "section"
end

function duplicate.active()
  return pinned or deckard.held("DUPLICATE")
end

function duplicate.button(name, down)
  if name == "DUPLICATE" then
    if down then
      if pinned then
        pinned = false
        reset(nil)
      elseif deckard.held("SHIFT") then
        reset(nil)
        deckard.pattern_edit("double")
      elseif deckard.held("SCENE") then
        reset(arranger_mode())
      else
        reset(deckard.page() == "pattern" and "pattern" or "sound")
      end
    elseif not pinned then
      reset(nil)
    end
    return true
  end
  if name == "PATTERN" and not down and pattern_chord then
    pattern_chord = false
    return true
  end
  if name == "SCENE" and not down and scene_chord then
    scene_chord = false
    return true
  end
  if not mode then return end
  if down and (name == "PATTERN" or name == "SCENE") then
    if not deckard.held("DUPLICATE") then
      -- A page opened on its own takes over from the pinned copy.
      pinned = false
      reset(nil)
      return
    end
    -- The explicit chord changes copy context without taking a source along.
    local next_mode = name == "PATTERN" and "pattern" or arranger_mode()
    if mode ~= next_mode then reset(next_mode) end
    if name == "PATTERN" then pattern_chord = true else scene_chord = true end
    return true
  end
  if name == "SCREEN_1" then
    if down then
      pinned = not pinned
      if not duplicate.active() then reset(nil) end
    end
    return true
  end
  local scene_page = arranger(deckard.state())
  if scene_page and name:match("^SCREEN_[2-8]$") then
    if down and (name == "SCREEN_7" or name == "SCREEN_8") then scene_page.button(name, true) end
    return true
  end
  if mode == "pattern" and (name == "SCREEN_7" or name == "SCREEN_8") then
    if down then require("pages.pattern").button(name, true) end
    return true
  end
  if (mode == "sound" or mode == "group") and name == "SCREEN_5" then
    if down then with_events = not with_events end
    return true
  end
  if (mode == "group" or (mode == "sound" and not source)) and (name == "SCREEN_3" or name == "SCREEN_4") then
    if down then
      local s = deckard.state()
      local bank = group_bank or ((s.group - 1) // 8)
      group_bank = math.max(0, math.min(#s.groups // 8, bank + (name == "SCREEN_4" and 1 or -1)))
    end
    return true
  end
  local letter = name:match("^GROUP_(%u)$")
  if not letter then return end
  if mode ~= "sound" and mode ~= "group" then return true end
  if down then
    local s = deckard.state()
    local i = string.byte(letter) - string.byte("A") + 1
    local bank = ((target_group or s.group) - 1) // 8
    if not source or mode == "group" then
      group_bank = group_bank or bank
      local g = group_bank * 8 + i
      if mode == "group" then
        if g ~= source and g <= #s.groups + 1 then
          deckard.duplicate_group(source, g, with_events)
          destination = g
        end
      elseif s.groups[g] then
        mode, source = "group", g
      end
      return true
    end
    local group = deckard.held("SHIFT") and #s.groups >= 8 and (i - 1) * 8 + 1 or bank * 8 + i
    if s.groups[group] then
      -- Focus goes through the app after this input batch; use it for the next tap now.
      target_group = group
      destination = nil
      deckard.focus_group(group)
    end
  end
  return true
end

function duplicate.pad(n)
  if not duplicate.active() then return end
  copy_pads[n] = true
  local s = deckard.state()
  if mode == "pattern" then
    local at = require("pages.pattern").pad_slot(n)
    local group = s.groups[source_group or s.group]
    if not source then
      for _, p in ipairs(group and group.patterns or {}) do
        if p.slot == at then source, source_group = at, s.group end
      end
    elseif at ~= source then
      deckard.copy_pattern(source_group, source, at)
      destination = at
    end
    return true
  end
  local page, items = arranger(s)
  if page then
    local at = page.pad_slot(n)
    if not source then
      if items[at] then source = at end
    elseif at == math.max(#items, destination or 0) + 1 then
      if mode == "scene" then deckard.duplicate_scene(source, at)
      else deckard.duplicate_section(source, at) end
      -- A following tap can arrive before the display view is refreshed.
      destination = at
    end
    return true
  end
  if mode ~= "sound" then return true end
  local g = target_group or s.group
  local group = s.groups[g]
  local sound = group and group.sounds[n]
  if not sound then return true end
  if not source then
    if sound.used then source, source_group = n, g end
  elseif source_group ~= g or source ~= n then
    deckard.duplicate_sound(source_group, source, g, n, with_events)
    destination = n
  end
  return true
end

function duplicate.pad_off(n)
  local copying = copy_pads[n]
  copy_pads[n] = nil
  return copying
end

function duplicate.leds()
  if not mode then return end
  local s = deckard.state()
  local g = target_group or s.group
  local group = s.groups[g]
  local bright = deckard.now() % 1 < 0.5
  deckard.led("DUPLICATE", "on")
  deckard.led("SCREEN_1", pinned and "on" or "dim")
  if mode == "group" or (mode == "sound" and not source) then
    local bank = group_bank or ((s.group - 1) // 8)
    for i = 1, 8 do
      local n = bank * 8 + i
      local name = "GROUP_" .. string.char(string.byte("A") + i - 1)
      local active = mode == "group" and (n == source or n == destination)
      if s.groups[n] then
        deckard.led(name, s.groups[n].palette, active and bright)
      elseif n == #s.groups + 1 then
        deckard.led(name, 16, active and bright)
      else
        deckard.led(name, "off")
      end
    end
    deckard.led("SCREEN_3", bank > 0 and "dim" or "off")
    deckard.led("SCREEN_4", bank < #s.groups // 8 and "dim" or "off")
  end
  if mode == "pattern" then
    local page = require("pages.pattern")
    local colours = {}
    for _, p in ipairs(group and group.patterns or {}) do colours[p.slot] = p.palette end
    colours[destination or 0] = colours[source]
    for i = 1, 16 do
      local slot = page.pad_slot(i)
      local colour = colours[slot]
      if colour then deckard.led("PAD_" .. i, colour, (slot == source or slot == destination) and bright)
      else deckard.led("PAD_" .. i, "off") end
    end
    deckard.led("SCREEN_7", page.pad_slot(1) > 1 and "dim" or "off")
    deckard.led("SCREEN_8", "dim")
    return
  end
  local page, items = arranger(s)
  if page then
    for i = 1, 16 do
      local at = page.pad_slot(i)
      local item = items[at]
      if at == destination then item = items[source] end
      local scene = item and (mode == "scene" and item or s.scenes[item.scene])
      local name = "PAD_" .. i
      if item then deckard.led(name, scene and scene.palette or 16, (at == source or at == destination) and bright)
      elseif at == math.max(#items, destination or 0) + 1 then deckard.led(name, 16, false)
      else deckard.led(name, "off") end
    end
    return
  end
  deckard.led("SCREEN_5", with_events and "on" or "dim")
  if mode == "group" then
    for i = 1, 16 do deckard.led("PAD_" .. i, "off") end
    return
  end
  for i = 1, 16 do
    local sound = group and group.sounds[i]
    local blinking = (g == source_group and i == source) or i == destination
    local name = "PAD_" .. i
    if blinking then
      deckard.led(name, sound and sound.palette or 16, bright)
    elseif sound and sound.used then
      deckard.led(name, sound.palette, false)
    else
      deckard.led(name, "off")
    end
  end
end

function duplicate.draw(screen, theme)
  if not mode then return end
  local buttons = { [1] = { text = "PIN", selected = pinned == true, opaque = true } }
  local page, items = arranger(deckard.state())
  if mode == "pattern" or page then
    page = page or require("pages.pattern")
    local bank = (page.pad_slot(1) - 1) // 16 + 1
    buttons[7] = { arrows = true, text = "BANK " .. bank, left = bank > 1,
      right = not items or #items >= bank * 16, opaque = true }
  else
    buttons[5] = { text = "+EVENTS", selected = with_events, opaque = true }
    if mode == "group" or not source then
      local s = deckard.state()
      local bank = group_bank or ((s.group - 1) // 8)
      buttons[3] = { arrows = true, text = "GROUP BANK " .. (bank + 1), left = bank > 0, right = bank < #s.groups // 8, opaque = true }
    end
  end
  widgets.buttons(screen, theme, buttons)
end

return duplicate
