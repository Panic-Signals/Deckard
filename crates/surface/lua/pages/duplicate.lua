-- Hold DUPLICATE and choose a loaded pad, then an empty pad in the same group.

local pin = require("lib.pin")
local widgets = require("lib.widgets")

local duplicate = {}
local source, source_group

function duplicate.shown()
  source, source_group = nil, nil
end

function duplicate.pads()
  return { play = false }
end

function duplicate.pad(n)
  local s = deckard.state()
  local group = s.groups[s.group]
  local sound = group and group.sounds[n]
  if not sound then return true end
  if source_group == s.group and group.sounds[source] and group.sounds[source].used then
    if not sound.used then deckard.duplicate_sound(s.group, source, n) end
  elseif sound.used then
    source, source_group = n, s.group
  end
  return true
end

function duplicate.leds()
  deckard.led("DUPLICATE", "on")
  deckard.led("SCREEN_1", pin.on() and "on" or "dim")
  local s = deckard.state()
  local group = s.groups[s.group]
  for i = 1, 16 do
    local sound = group and group.sounds[i]
    local name = "PAD_" .. i
    if sound and sound.used then
      deckard.led(name, sound.palette, s.group == source_group and i == source)
    else
      deckard.led(name, "off")
    end
  end
end

function duplicate.draw(screen, theme)
  local s = deckard.state()
  local group = s.groups[s.group]
  local selected = source_group == s.group and group and group.sounds[source]
  local list = widgets.sound_pads(s)
  for i, pad in ipairs(list) do pad.on = selected and i == source end

  widgets.buttons(screen, theme, { { text = "DUPLICATE", pin = true, selected = pin.on() } })
  local prompt = selected and ("Copy " .. selected.name .. " to an empty pad") or "Select a sound to copy"
  screen:label(10, 106, 460, 60, prompt, { size = 20, color = "text" }, "center", "center")
  widgets.pad_grid(screen, theme, list)
end

return duplicate
