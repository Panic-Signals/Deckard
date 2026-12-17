-- Naming a project (FILE ▸ SAVE COPY, the Save page's SAVE AS, and SAVE for a project
-- with no file yet), as Maschine+ names one: the name on the left display, the
-- characters on the right.
--
--   jog wheel         turn: the character along the row; press: type it
--   jog wheel up / down
--                     the row above / below (A–Z, a–z, 0–9, symbols)
--   display 5         SPACE
--   display 6         BACKSPACE; SHIFT: clear the name
--   display 7         CANCEL: back without saving
--   display 8         SAVE (REPLACE when a project has the name already)
--
-- It's saved in the user folder's Projects (on the Maschine+, the SD card's
-- Native Instruments/Maschine 3/Projects); the app says when it's saved
-- (`naming.saved` goes up), and the page goes back.

local widgets = require("lib.widgets")
local back = require("lib.back")

local name = {}

-- The characters, a row each: what a file name can hold on every computer.
local ROWS = {
  "ABCDEFGHIJKLMNOPQRSTUVWXYZ",
  "abcdefghijklmnopqrstuvwxyz",
  "0123456789",
  "-_.,()[]&+!#@'",
}
local MAX = 64

local text, row, col = "", 1, 1
-- "as" or "copy"; where to go once saved or cancelled ("back": the page FILE was
-- pressed on; else that page); the `naming.saved` count when ENTER was pressed.
local mode, after, waiting = "as", "back", nil
-- Opened since the scripts loaded (a theme change reloads them, the page staying up).
local opened = false

local function char()
  return ROWS[row]:sub(col, col)
end

-- Name the project: `how` "as" (it becomes the project's file) or "copy"; `then_to`
-- "back" (FILE's pages) or a page to show after.
function name.open(how, then_to)
  local s = deckard.state()
  mode, after, waiting, opened = how, then_to or "back", nil, true
  text = (s.project ~= "" and s.project) or "Untitled"
  if how == "copy" then text = text .. " Copy" end
  text = text:sub(1, MAX)
  row, col = 1, 1
  deckard.show_page("name")
end

local function leave()
  waiting = nil
  if after == "back" then
    back.go()
  else
    deckard.show_page(after)
  end
end

local function taken(s)
  return waiting and s.naming.taken ~= "" and s.naming.taken == text
end

local function save(replace)
  if text:match("^%s*$") then return end
  waiting = deckard.state().naming.saved
  deckard.save_named(text, mode == "copy", replace)
end

function name.button(button, down)
  local s = deckard.state()
  if button == "WHEEL" then
    if down and #text < MAX then text = text .. char() end
    return true
  end
  if button == "WHEEL_UP" or button == "WHEEL_DOWN" then
    if down then
      row = math.max(1, math.min(#ROWS, row + (button == "WHEEL_UP" and -1 or 1)))
      col = math.min(col, #ROWS[row])
    end
    return true
  end
  local n = tonumber(button:match("^SCREEN_(%d)$"))
  if not n then
    -- (The transport and the pads go on; another page waits until this one's done.)
    return button ~= "SHIFT" and button ~= "PLAY" and button ~= "STOP" and button ~= "REC" and button ~= "RESTART"
  end
  if not down then return true end
  if n == 5 and #text < MAX then
    text = text .. " "
  elseif n == 6 then
    text = deckard.held("SHIFT") and "" or text:sub(1, -2)
  elseif n == 7 then
    leave()
  elseif n == 8 then
    save(taken(s) and true or false)
  end
  if n == 5 or n == 6 then waiting = nil end
  return true
end

function name.wheel(steps)
  col = math.max(1, math.min(#ROWS[row], col + steps))
  return true
end

function name.knob()
  return true
end

-- Closes once the app has saved (asked for in the draw: the view is fresh there).
local function check(s)
  if waiting and s.naming.saved ~= waiting then leave() end
end

function name.leds()
  for i = 1, 4 do deckard.led("SCREEN_" .. i, i == 1 and "on" or "off") end
  for i = 5, 8 do deckard.led("SCREEN_" .. i, "dim") end
  deckard.led("WHEEL_UP", row > 1 and 16 or 0)
  deckard.led("WHEEL_DOWN", row < #ROWS and 16 or 0)
end

function name.draw(screen, theme)
  local s = deckard.state()
  if not opened then
    -- (Reloaded while it showed: the project's name again, saved as its file.)
    opened, text = true, ((s.project ~= "" and s.project) or "Untitled"):sub(1, MAX)
  end
  check(s)
  if deckard.page() ~= "name" then return end
  local replace = taken(s)
  widgets.buttons(screen, theme, {
    [1] = { text = mode == "copy" and "SAVE COPY" or "SAVE AS", pin = true, selected = true },
    [5] = { text = "SPACE" },
    [6] = { text = "BACKSPACE" },
    [7] = { text = "CANCEL" },
    [8] = { text = replace and "REPLACE" or "SAVE", disabled = text:match("^%s*$") ~= nil },
  })
  widgets.info_bar(screen, theme, { number = "M", palette = 16, name = mode == "copy" and "Save a copy of the project" or "Name the project" })

  -- The name, in a field across the left display, the cursor after it.
  local st = theme.styles.param_value or theme.styles.default
  screen:label(12, 72, 300, 16, "NAME", theme.styles.info_title or theme.styles.default, "left", "bottom")
  screen:rect(10, 92, 460, 40, "pad_empty", theme.corner)
  local w = math.min(screen:text_width(text, st), 440)
  screen:label(18, 92, 444, 40, text, st, "left", "center")
  screen:rect(18 + w + 2, 100, 2, 24, "text")
  local note
  if replace then
    note = "\"" .. text .. "\" is a project already. REPLACE it, or change the name."
  elseif waiting and s.naming.error ~= "" then
    note = "Not saved: " .. s.naming.error
  end
  if note then
    screen:label(12, 144, 456, 24, note, theme.styles.default, "left", "center")
  end
  screen:label(12, 240, 456, 20, "Saved in Maschine 3/Projects", theme.styles.info_title or theme.styles.default, "left", "center")

  -- The characters on the right display, a row each, the chosen one filled.
  local cell, top = 18, 60
  for r, chars in ipairs(ROWS) do
    local y = top + (r - 1) * 44
    if r == row then screen:rect(480, y - 4, 480, 40, "button_off") end
    for i = 1, #chars do
      local x = 480 + 4 + (i - 1) * cell
      local on = r == row and i == col
      if on then screen:rect(x - 1, y - 1, cell, 34, "button_selected", theme.corner) end
      screen:label(x, y, cell - 2, 32, chars:sub(i, i), on and theme.styles.head_selected or theme.styles.default, "center", "center")
    end
  end
end

return name
