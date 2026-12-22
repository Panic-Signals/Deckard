-- The Folders page (FILE ▸ FOLDERS): the folders and projects on the SD card (on the
-- desktop, the home folder), one folder at a time.
--
--   display 1         FILE: back to the File page
--   display 2, LEFT   UP: back up a folder (not above the card)
--   display 8         OPEN the chosen one: into a folder, or load a project
--   jog wheel, knob 8 choose one; the wheel's push opens it

local widgets = require("lib.widgets")
local knobs = require("lib.knobs")
local file = require("pages.file")

local folders = {}

-- The one chosen (1 the first), and the folder it was in (a new folder starts at 1).
local focus = 1
local shown = nil

local function view()
  return deckard.state().folders
end

-- Keep `focus` on the list: the first of a folder newly shown, or the folder just come
-- back up from.
local function settle()
  local f = view()
  if f.path ~= shown then
    shown, focus = f.path, 1
    for i, e in ipairs(f.entries) do
      if e.folder and e.name == f.from then focus = i end
    end
  end
  focus = math.max(1, math.min(focus, #f.entries))
end

local function choose(steps)
  settle()
  focus = math.max(1, math.min(#view().entries, focus + steps))
end

local function open()
  settle()
  if view().entries[focus] then deckard.folder_open(focus) end
end

local function up()
  if not view().top then deckard.folder_up() end
end

function folders.button(name, down)
  if name == "WHEEL" then
    if down then open() end
    return true
  end
  if name == "LEFT" then
    if down then up() end
    return true
  end
  local n = tonumber(name:match("^SCREEN_(%d)$"))
  if not n then return end
  if not down then return true end
  if n == 1 then
    deckard.show_page("file")
  elseif n == 2 then
    up()
  elseif n == 8 then
    open()
  end
  return true
end

function folders.wheel(steps)
  choose(steps)
  return true
end

function folders.knob(n, amount)
  if n == 8 then
    local steps = knobs.gather(n, amount, 0.05)
    if steps ~= 0 then choose(steps) end
  end
  return true
end

function folders.leds()
  local f = view()
  deckard.led("SCREEN_1", "on")
  deckard.led("SCREEN_2", f.top and "off" or "dim")
  for i = 3, 7 do deckard.led("SCREEN_" .. i, "off") end
  deckard.led("SCREEN_8", #f.entries > 0 and "dim" or "off")
  deckard.led("LEFT", f.top and "off" or "dim")
  deckard.led("RIGHT", "off")
end

-- A folder's name as the list shows it: in capitals, as Maschine shows folders.
local function label(e)
  return e.folder and e.name:upper() or e.name
end

function folders.draw(screen, theme)
  local s = deckard.state()
  local f = s.folders
  settle()
  widgets.buttons(screen, theme, {
    [1] = { text = "FILE", pin = true, selected = true },
    [2] = { text = "UP", disabled = f.top },
    [8] = { text = "OPEN", disabled = #f.entries == 0 },
  })
  widgets.info_bar(screen, theme, file.project_info(s))
  -- Where: the top folder's name, then the folders down to this one.
  local where = f.root:upper()
  for part in f.path:gmatch("[^/]+") do where = where .. " / " .. part:upper() end
  screen:label(9, 80, 462, 30, where, theme.styles.head or theme.styles.default, "left", "center")
  if #f.entries == 0 then
    screen:label(9, 112, 462, 26, "No folders or projects here", theme.styles.default, "left", "center")
  end
  -- The folders, then the projects, down the right display, the chosen one lit.
  local rows = 9
  local first = math.max(1, math.min(focus - rows // 2, #f.entries - rows + 1))
  for i = first, math.min(#f.entries, first + rows - 1) do
    local y = 41 + (i - first) * 26
    local e = f.entries[i]
    if i == focus then screen:rect(481, y, 479, 26, "button_selected") end
    local style = theme.styles[i == focus and "head_selected" or (e.folder and "head" or "default")] or theme.styles.default
    screen:label(489, y, 400, 26, label(e), style, "left", "center")
    if e.folder then screen:label(889, y, 63, 26, "›", style, "right", "center") end
  end
end

return folders
