-- The full-size MK3's dedicated DUPLICATE is a modifier on the current page.
local widgets = require("lib.widgets")

local duplicate = {}
local source, source_group, destination, target_group
local with_events = false
local copy_pads = {}

function duplicate.button(name, down)
  if name == "DUPLICATE" then
    source, source_group, destination, target_group = nil, nil, nil, nil
    with_events = false
    return true
  end
  if not deckard.held("DUPLICATE") then return end
  if name == "SCREEN_5" then
    if down then with_events = not with_events end
    return true
  end
  local letter = name:match("^GROUP_(%u)$")
  if not letter then return end
  if down then
    local s = deckard.state()
    local i = string.byte(letter) - string.byte("A") + 1
    local bank = ((target_group or s.group) - 1) // 8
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
  if not deckard.held("DUPLICATE") then return end
  copy_pads[n] = true
  local s = deckard.state()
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
  if not deckard.held("DUPLICATE") then return end
  local s = deckard.state()
  local g = target_group or s.group
  local group = s.groups[g]
  local bright = deckard.now() % 1 < 0.5
  deckard.led("DUPLICATE", "on")
  deckard.led("SCREEN_5", with_events and "on" or "dim")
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
  if deckard.held("DUPLICATE") then
    widgets.buttons(screen, theme, { [5] = { text = "+EVENTS", selected = with_events, opaque = true } })
  end
end

return duplicate
