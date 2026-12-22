-- The Settings page (SETTINGS): the app's preferences, a tab at a time.
--
--   display 1         SETTINGS
--   display 5 / 6     the tab before / after (GENERAL, AUDIO, MIDI, HARDWARE; WI-FI,
--                     VIRTUAL JAM, NI ACCOUNT)
--   jog wheel ◀ ▶     the same
--   jog wheel ▲ ▼     the row of tabs above / below (four a row)
--   LEFT / RIGHT      the tab's knob pages
--   knobs             its settings (one DECKARD doesn't have yet shows "-")
--
-- AUDIO's DEVICE knob, touched: every interface on the right display, with its inputs
-- and outputs; turned, the highlight moves; let go, the highlighted one is used.
--
-- WI-FI (the Maschine+; elsewhere the computer sets its own): the networks around,
-- searched for on opening the tab.
--   jog wheel         turn: the network; press: connect to it (as display 8)
--   display 1         PASSWORDS: the next three buttons as with SHIFT; again, back
--   display 2         SSH: on, the login on the left display; again, off. The first time
--                     it asks for root's password (one made up, kept or typed over), kept
--                     from then on; SHIFT: change it
--   display 3         FILES: the file server, the SD card in a browser, its address on the
--                     left display; again, off. Its password as SSH's
--   display 4         HOTSPOT: the Maschine+ makes its own network for others to join
--                     (no router needed), its name and password on the left display;
--                     SHIFT: unpair the desktops that sync
--   display 7         SEARCH again
--   display 8         CONNECT: a secured network not joined before asks its password
--                     first, typed on the naming page's keyboard

local widgets = require("lib.widgets")
local knobs = require("lib.knobs")
local paged = require("lib.paged")
local name = require("pages.name")

local settings = {}

local function value(name)
  return deckard.state().settings.values[name] or "-"
end

-- A knob for one of the app's settings: a step a tenth of a turn (`each`: a step for
-- every turn, for a level).
local function setting(name, key, each)
  return { name = name, value = function() return value(key) end, key = key, each = each }
end

-- A knob for a setting DECKARD doesn't have (yet): its name, nothing to turn.
local function absent(name)
  return { name = name, value = function() return "-" end }
end

local function on_off(on)
  return on and "On" or "Off"
end

-- The routings of four channels (from `first`, 1-based): IN 1L, IN 1R …
local function routings(dir, first)
  local page = { groups = { { text = (dir == "in" and "Input" or "Output") .. " Routings (" .. first .. "-" .. first + 3 .. ")", at = 1 } }, knobs = {} }
  for k = 1, 8 do
    local n = first + (k - 1) // 2
    local ch = (n - 1) * 2 + (k - 1) % 2 + 1
    local key = dir .. "_route"
    local own = dir:upper() .. " " .. n .. (k % 2 == 1 and "L" or "R")
    page.knobs[k] = {
      -- (Its name where it has one, as Preferences ▸ Audio ▸ Routing gives it.)
      name = function()
        local alias = value(dir .. "_alias_" .. ch)
        return (alias ~= "-" and alias ~= "") and alias:upper() or own
      end,
      own = own,
      dir = dir,
      value = function() return value(key .. "_" .. ch) end,
      key = key,
      index = ch,
    }
  end
  return page
end

-- MIDI's device chosen to switch (1 the first), inputs and outputs.
local chosen = { midi_inputs = 1, midi_outputs = 1 }

local function ports(list)
  return deckard.state().settings[list]
end

local function port_knobs(list, key)
  local function port()
    return ports(list)[chosen[list]]
  end
  return {
    name = "SELECT",
    value = function() local p = port() return p and p.name or "-" end,
    turn = function(step) chosen[list] = math.max(1, math.min(#ports(list), chosen[list] + step)) end,
  }, {
    name = "STATUS",
    value = function() local p = port() return p and on_off(p.on) or "-" end,
    turn = function(step) if port() then deckard.setting(key, step, chosen[list]) end end,
  }
end

local in_select, in_status = port_knobs("midi_inputs", "midi_in")
local out_select, out_status = port_knobs("midi_outputs", "midi_out")

local TABS = {
  {
    name = "GENERAL",
    icon = "general",
    pages = {
      {
        groups = { { text = "Metronome", at = 1 }, { text = "Count-In", at = 5 }, { text = "Time Signature", at = 6 } },
        knobs = {
          {
            name = "ENABLED",
            value = function() return on_off(deckard.state().metronome) end,
            turn = function(step) if (step > 0) ~= deckard.state().metronome then deckard.metronome(step > 0) end end,
          },
          setting("VOLUME", "metronome_volume", true),
          setting("TIMESIGNATURE", "metronome_ticks"),
          setting("AUTOENABLE", "metronome_auto"),
          setting("COUNTINLENGTH", "count_in"),
          { name = "NUMERATOR", value = function() return tostring(deckard.state().numerator) end, key = "numerator" },
          { name = "DENOMINATOR", value = function() return tostring(deckard.state().denominator) end, key = "denominator" },
        },
      },
      {
        groups = { { text = "Metronome", at = 1 } },
        knobs = {
          setting("ADVANCED", "metronome_advanced"),
          setting("SOUND", "metronome_sound"),
          setting("8THS", "metronome_eighths"),
          setting("SWING", "metronome_swing"),
        },
      },
      {
        groups = { { text = "Project", at = 1 }, { text = "Quantize", at = 3 }, { text = "Scene / Section", at = 5 }, { text = "Pattern", at = 7 } },
        knobs = {
          setting("RELOAD", "reload_last"), setting("AUTO BACKUP", "auto_backup"), setting("QUANTIZEMODE", "quantize"), nil,
          setting("DUPLICATE", "duplicate"), setting("LINK WHEN DUPL", "link_duplicates"),
          -- (A bar a step; with SHIFT, a sixteenth.)
          {
            name = "LENGTH",
            value = function() return value("pattern_length") end,
            turn = function(step) deckard.setting(deckard.held("SHIFT") and "pattern_length_fine" or "pattern_length", step) end,
          },
          setting("GROW", "pattern_grow"),
        },
      },
      {
        groups = { { text = "Colors", at = 1 } },
        knobs = { absent("SCENE"), absent("GROUP"), absent("SOUND"), absent("LOAD COLORS") },
      },
    },
  },
  {
    name = "AUDIO",
    icon = "audio",
    pages = {
      {
        groups = { { text = "Interface", at = 1 } },
        knobs = {
          { name = "DRIVER", value = function() return value("driver") end },
          setting("DEVICE", "device"),
          { name = "SAMPLE RATE", value = function() return value("sample_rate") end },
          setting("BUFFER SIZE", "buffer_size"),
        },
      },
      routings("in", 1), routings("in", 5), routings("in", 9), routings("in", 13),
      routings("out", 1), routings("out", 5), routings("out", 9), routings("out", 13),
    },
  },
  {
    name = "MIDI",
    icon = "midi",
    pages = {
      {
        groups = { { text = "MIDI Sync", at = 1 }, { text = "MIDI Input", at = 3 }, { text = "Input Devices", at = 5 }, { text = "Output Devices", at = 7 } },
        knobs = {
          setting("MODE", "midi_sync"),
          -- (CLOCK OFFSET only while syncing.)
          { name = "CLOCK OFFSET", value = function() return value("clock_offset") end, key = "clock_offset", shown = function() return value("midi_sync") ~= "Off" end },
          setting("DEFAULT", "default_input"),
          nil,
          in_select, in_status, out_select, out_status,
        },
      },
      {
        groups = { { text = "MIDI Change", at = 1 }, { text = "Link", at = 5 } },
        knobs = {
          absent("TYPE"), absent("TRIGGER"), nil, nil,
          { name = "ENABLED", value = function() return on_off(deckard.state().settings.link) end, key = "link" },
          { name = "START SYNC", value = function() return value("link_start_stop") end, key = "link_start_stop" },
        },
      },
    },
  },
  {
    name = "HARDWARE",
    icon = "hardware",
    pages = {
      {
        groups = { { text = "Pads", at = 1 }, { text = "LEDs", at = 3 }, { text = "Touchstrip", at = 4 }, { text = "Display", at = 5 },
          { text = "MK3 Outputs", at = 6 }, { text = "Touch-Sensitive Knobs", at = 7 } },
        knobs = {
          setting("SENSITIVITY", "sensitivity", true),
          setting("SCALING", "velocity_scaling"),
          setting("BRIGHTNESS", "led_brightness", true),
          setting("SHOW POSITION", "strip_position"),
          setting("BRIGHTNESS", "display_brightness", true),
          -- (DECKARD keeps the headphones to their own output.)
          { name = "MAIN", value = function() return "Line Out" end },
          setting("AUTO-WRITE", "touch_auto_write"),
          -- (The screens', pads' and groups' colours, as Preferences' Hardware theme.)
          setting("THEME", "theme"),
        },
      },
      {
        groups = { { text = "Pad Mode", at = 1 } },
        knobs = {
          -- (Each pad's sample or sound in its tile on the Pad mode page.)
          setting("PICTURES", "pad_pictures"),
        },
      },
    },
  },
}

-- (WI-FI: no knobs; the networks fill the right display.)
table.insert(TABS, { name = "WI-FI", wifi = true, pages = { { groups = {}, knobs = {} } } })
-- (VIRTUAL JAM: the Jam's page for a tablet or phone, its QR code on the right display;
-- display 8 starts and stops it.)
table.insert(TABS, { name = "VIRTUAL JAM", jam = true, pages = { { groups = {}, knobs = {} } } })
-- (NI ACCOUNT, the Maschine+: Native Instruments' plug-ins activated for the drive, with a
-- code to approve on a phone. Display 8 signs in, or stops; 7 signs out; the jog wheel
-- scrolls the products.)
table.insert(TABS, { name = "NI ACCOUNT", ni = true, pages = { { groups = {}, knobs = {} } } })
local ROW = 4

-- (The tab and the network chosen are kept across a reload: a new theme reloads the
-- scripts while this page shows.)
local tab = math.min(tonumber(deckard.recall("settings.tab") or "") or 1, #TABS)
local pages = paged.new(#TABS[tab].pages)
-- The network chosen on the WI-FI tab, by name (the list changes under it).
local chosen_ssid = deckard.recall("settings.wifi")

local function wifi()
  return deckard.state().wifi
end

-- NI ACCOUNT: the first product shown.
local NI_ROWS = 7
local ni_first = 1

-- PASSWORDS pressed: the WI-FI tab's buttons do what they do with SHIFT.
local changing = false
-- HOTSPOT was pressed while on a network: whether to leave it.
local asking = false

local function shifted()
  return changing or deckard.held("SHIFT")
end

-- Whether there's a password here to change.
local function has_passwords()
  return wifi().ssh_available or wifi().files_available
end

local function select(n)
  if n < 1 or n > #TABS or n == tab then return end
  tab = n
  changing, asking = false, false
  deckard.remember("settings.tab", tostring(n))
  pages = paged.new(#TABS[n].pages)
  if TABS[n].wifi and wifi().available then deckard.wifi_look() end
end

-- The networks, and the chosen one's place among them.
local function networks()
  local nets = wifi().networks
  for i, n in ipairs(nets) do
    if n.ssid == chosen_ssid then return nets, i end
  end
  return nets, 1
end

-- A password to keep: ten letters and digits, none to mistake for another.
local function made_up()
  local chars = "abcdefghjkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789"
  local out = {}
  for i = 1, 10 do
    local n = math.random(#chars)
    out[i] = chars:sub(n, n)
  end
  return table.concat(out)
end

-- SSH's or FILES' button: `on` now, with the password `kept` ("": none yet). Off, or on
-- with the password there is; with none, or SHIFT, the password is typed first.
-- `set(on, password)`.
local function switch(opts, on, kept, set)
  if not shifted() and (on or kept ~= "") then
    set(not on)
    return
  end
  changing, asking = false, false
  name.text({
    title = opts.title,
    field = opts.field,
    text = kept ~= "" and kept or made_up(),
    ok = on and "SAVE" or "TURN ON",
    info = opts.info,
    note = kept ~= "" and "Kept until you change it" or "Keep this password, or type your own",
    min = 8,
    after = "settings",
    done = function(password) set(true, password) end,
  })
end

local function ssh()
  local w = wifi()
  if not w.ssh_available then return end
  switch({ title = "SSH", field = "ROOT PASSWORD", info = "SSH: log in as root" }, w.ssh, w.ssh_password, deckard.ssh)
end

local function files()
  local w = wifi()
  if not w.files_available then return end
  switch({ title = "FILES", field = "PASSWORD FOR THE FILES", info = "The files in a browser" }, w.files, w.files_password, deckard.files)
end

local function connect()
  local nets, i = networks()
  local n = nets[i]
  if not wifi().available or not n then return end
  if n.secure and not n.saved and not n.in_use then
    local ssid = n.ssid
    name.text({
      title = "WI-FI",
      field = "PASSWORD FOR " .. ssid:upper(),
      ok = "CONNECT",
      info = "Join " .. ssid,
      note = "The password is kept on the Maschine+",
      min = 8,
      after = "settings",
      done = function(password) deckard.wifi_connect(ssid, password) end,
    })
  else
    deckard.wifi_connect(n.ssid)
  end
end

-- The network it's on, and whether the page asks about leaving it for the hotspot.
local function joined()
  for _, n in ipairs(wifi().networks) do
    if n.in_use and not wifi().hotspot then return n.ssid end
  end
end
local function leaving() return asking and joined() ~= nil end

-- The network chosen is the one it's on. (On the hotspot, it's on none.)
local function on_chosen()
  local nets, i = networks()
  return nets[i] ~= nil and nets[i].in_use and not wifi().hotspot
end

local function page()
  return TABS[tab].pages[pages.at]
end

-- DEVICE held: { knob = n, at = the highlighted interface }.
local picking = nil
-- The knob last touched or turned: a routing page's NAME names its channel.
local last_knob = 1

-- The routing knob NAME would name, if this page is a routing page.
local function naming_knob()
  local k = page().knobs[last_knob] or page().knobs[1]
  return k and k.dir and k or nil
end

-- The output knob CV would switch (the last touched), if this page routes outputs.
local function cv_knob()
  local k = naming_knob()
  return k and k.dir == "out" and k or nil
end

-- Whether that output carries control voltage rather than audio.
local function is_cv(k)
  return value("out_cv_" .. k.index) == "On"
end

local function name_channel()
  local k = naming_knob()
  if not k then return end
  local alias = value(k.dir .. "_alias_" .. k.index)
  local input = k.dir == "in"
  name.text({
    title = "NAME",
    field = "NAME FOR " .. k.own,
    text = alias ~= "-" and alias or "",
    ok = "SAVE",
    info = input and "Name an input" or "Name an output",
    note = "Shown wherever it's offered; none: " .. k.own,
    min = 0,
    after = "settings",
    done = function(text) deckard.channel_name(input, k.index, text) end,
  })
end

local function audio_devices()
  return deckard.state().settings.audio_devices
end

-- The interface in use's place in the list (1 if it isn't there).
local function device_at()
  for i, d in ipairs(audio_devices()) do
    if d.name == value("device") then return i end
  end
  return 1
end

-- A touch on a knob: DEVICE's lists the interfaces, and letting go chooses.
local function touched(n, down)
  if down then last_knob = n end
  local k = page().knobs[n]
  if not (k and k.key == "device") then return end
  if down then
    picking = { knob = n, at = device_at() }
  elseif picking and picking.knob == n then
    if picking.at ~= device_at() and audio_devices()[picking.at] then deckard.setting("device_at", 0, picking.at) end
    picking = nil
  end
end

function settings.button(name, down)
  local cap = tonumber(name:match("^CAP_(%d)$"))
  if cap then
    touched(cap, down)
    return true
  end
  if name == "LEFT" or name == "RIGHT" then
    if down then paged.button(pages, name) end
    return true
  end
  if name == "WHEEL_LEFT" or name == "WHEEL_RIGHT" then
    if down then select(tab + (name == "WHEEL_RIGHT" and 1 or -1)) end
    return true
  end
  -- (The rows of tabs, four a row: down from a row's end, the last tab.)
  if name == "WHEEL_UP" or name == "WHEEL_DOWN" then
    if down then
      local to = tab + (name == "WHEEL_DOWN" and ROW or -ROW)
      if to > #TABS and (tab - 1) // ROW < (#TABS - 1) // ROW then to = #TABS end
      select(to)
    end
    return true
  end
  local on_wifi = TABS[tab].wifi
  if down and TABS[tab].jam and name == "SCREEN_8" then
    deckard.jam_share(not deckard.state().jam_share.on)
    return true
  end
  if down and TABS[tab].ni and (name == "SCREEN_7" or name == "SCREEN_8") then
    local ni = deckard.state().ni
    if not ni.available then return true end
    if name == "SCREEN_8" then
      if ni.busy then deckard.ni_cancel() elseif ni.restart then deckard.ni_restart() else deckard.ni_sign_in() end
    elseif ni.account ~= "" and not ni.busy then
      deckard.ni_sign_out()
    end
    return true
  end
  if name == "WHEEL" then
    if down and on_wifi and not leaving() then connect() end
    return true
  end
  local n = tonumber(name:match("^SCREEN_(%d)$"))
  if not n then return end
  if down and (n == 5 or n == 6) then select(tab + (n == 6 and 1 or -1)) end
  if down and on_wifi and leaving() and (n == 7 or n == 8) then
    asking = false
    if n == 8 then deckard.wifi_hotspot(true) end
    return true
  end
  if down and on_wifi and n == 7 and wifi().available then deckard.wifi_scan() end
  if down and on_wifi and n == 8 then
    if on_chosen() then deckard.wifi_disconnect() else connect() end
  end
  if down and not on_wifi and n == 8 then name_channel() end
  if down and not on_wifi and n == 7 and cv_knob() then deckard.setting("out_cv", 1, cv_knob().index) end
  if down and on_wifi and n == 1 and has_passwords() then changing = not changing end
  if down and on_wifi and n == 2 then ssh() end
  if down and on_wifi and n == 3 then files() end
  if down and on_wifi and n == 4 and wifi().available then
    -- (SHIFT: forget the paired desktops; every display button here is taken.)
    if not shifted() then
      asking = joined() ~= nil and not asking
      if joined() == nil then deckard.wifi_hotspot(not wifi().hotspot) end
    elseif #wifi().paired > 0 then
      deckard.sync_forget()
      changing = false
    end
  end
  return true
end

function settings.wheel(steps)
  if TABS[tab].ni then
    ni_first = math.max(1, math.min(#deckard.state().ni.products - NI_ROWS + 1, ni_first + steps))
  end
  if TABS[tab].wifi then
    local nets, i = networks()
    local n = nets[math.max(1, math.min(#nets, i + steps))]
    if n then
      chosen_ssid = n.ssid
      deckard.remember("settings.wifi", n.ssid)
    end
  end
  return true
end

function settings.knob(n, amount)
  last_knob = n
  if picking and picking.knob == n then
    local step = knobs.gather(n, amount)
    picking.at = math.max(1, math.min(#audio_devices(), picking.at + step))
    return true
  end
  local k = page().knobs[n]
  if not k or (k.shown and not k.shown()) or not (k.key or k.turn) then return true end
  local step = k.each and knobs.each(amount) or knobs.gather(n, amount)
  if step == 0 then return true end
  if k.turn then
    k.turn(step)
  else
    deckard.setting(k.key, step, k.index)
  end
  return true
end

function settings.leds()
  deckard.led("SCREEN_1", "on")
  for i = 2, 8 do deckard.led("SCREEN_" .. i, "off") end
  deckard.led("SCREEN_5", tab > 1 and "dim" or "off")
  deckard.led("SCREEN_6", tab < #TABS and "dim" or "off")
  deckard.led("WHEEL_LEFT", tab > 1 and 16 or "off")
  deckard.led("WHEEL_RIGHT", tab < #TABS and 16 or "off")
  deckard.led("WHEEL_UP", tab > ROW and 16 or "off")
  deckard.led("WHEEL_DOWN", (tab - 1) // ROW < (#TABS - 1) // ROW and 16 or "off")
  if TABS[tab].wifi and wifi().available then
    if has_passwords() then deckard.led("SCREEN_1", shifted() and "on" or "dim") end
    deckard.led("SCREEN_4", wifi().hotspot and "on" or "dim")
    if wifi().ssh_available then deckard.led("SCREEN_2", wifi().ssh and "on" or "dim") end
    if wifi().files_available then deckard.led("SCREEN_3", wifi().files and "on" or "dim") end
    deckard.led("SCREEN_7", "dim")
    deckard.led("SCREEN_8", #wifi().networks > 0 and "dim" or "off")
  end
  if TABS[tab].jam then deckard.led("SCREEN_8", deckard.state().jam_share.on and "on" or "dim") end
  local ni = deckard.state().ni
  if TABS[tab].ni and ni.available then
    deckard.led("SCREEN_8", ni.busy and "on" or "dim")
    if ni.account ~= "" and not ni.busy then deckard.led("SCREEN_7", "dim") end
  end
  local cv = not TABS[tab].wifi and cv_knob()
  if cv then deckard.led("SCREEN_7", is_cv(cv) and "on" or "dim") end
  paged.leds(pages)
end

-- Each tab's picture, drawn about (cx, cy) in the right screen's left column.
local ICONS = {}

function ICONS.general(screen, cx, cy, c)
  for i = 0, 7 do
    local a = i * math.pi / 4
    screen:line(cx + math.cos(a) * 22, cy + math.sin(a) * 22, cx + math.cos(a) * 36, cy + math.sin(a) * 36, 13, c)
  end
  screen:circle(cx, cy, 27, c)
  screen:circle(cx, cy, 13, "background")
end

function ICONS.audio(screen, cx, cy, c)
  screen:rect(cx - 40, cy - 10, 14, 20, c)
  screen:triangle(cx - 30, cy - 28, 28, 56, "left", c)
  screen:rect(cx + 6, cy - 14, 3, 28, c)
  screen:rect(cx + 16, cy - 22, 3, 44, c)
  screen:rect(cx + 26, cy - 30, 3, 60, c)
end

function ICONS.midi(screen, cx, cy, c)
  screen:circle(cx, cy, 34, c)
  for i = 0, 4 do
    local a = math.pi + i * math.pi / 4
    screen:circle(cx + math.cos(a) * 20, cy + math.sin(a) * 20, 5, "background")
  end
  screen:circle(cx, cy, 5, "background")
  screen:rect(cx - 7, cy + 24, 14, 12, "background")
end

function ICONS.hardware(screen, cx, cy, c)
  screen:frame(cx - 38, cy - 34, 76, 68, c, 2)
  screen:rect(cx - 32, cy - 28, 64, 12, c)
  for r = 0, 3 do
    for col = 0, 3 do screen:rect(cx + 2 + col * 8, cy - 8 + r * 8, 6, 6, c) end
    screen:rect(cx - 32, cy - 8 + r * 8, 28, 5, c)
  end
end

-- An arrow up a line to (x, y).
local function arrow_up(screen, x, y, h, c)
  screen:rect(x - 1, y + 6, 2, h - 6, c)
  screen:triangle(x - 4, y, 8, 8, "up", c)
end

-- The interfaces, as DEVICE chooses among them: the highlighted one filled.
local function draw_devices(screen, theme)
  local list = audio_devices()
  local style, small = theme.styles.default, theme.styles.info_title or theme.styles.default
  if #list == 0 then
    screen:label(480, 100, 480, 24, "No audio interfaces", style, "center", "center")
    return
  end
  local shown = 6
  local first = math.max(1, math.min(picking.at - 2, #list - shown + 1))
  local in_use = device_at()
  for i = first, math.min(#list, first + shown - 1) do
    local d = list[i]
    local y = 36 + (i - first) * 38
    local on = i == picking.at
    if on then screen:rect(484, y, 472, 34, "button_selected", theme.corner) end
    screen:label(496, y, 300, 34, d.name, theme.styles[on and "head_selected" or "head"] or style, "left", "center")
    local channels = d.ins .. " in · " .. d.outs .. " out"
    screen:label(800, y, 146, 34, channels, on and theme.styles.head_selected or small, "right", "center")
    if i == in_use and not on then screen:rect(486, y + 8, 3, 18, "text") end
  end
end

local function draw_tab(screen, theme, s)
  local t = TABS[tab]
  if picking and t.name == "AUDIO" then
    draw_devices(screen, theme)
    return
  end
  ICONS[t.icon](screen, 600, 120, "button")
  local style = theme.styles.default
  local small = theme.styles.pad_label
  if t.name == "AUDIO" then
    -- (The device's status; its latencies, smaller; their total.)
    local lines = s.settings.audio_status
    if lines[1] then screen:label(720, 72, 240, 24, lines[1], style, "center", "center") end
    for i = 2, #lines - 1 do
      screen:label(720, 96 + (i - 2) * 14, 240, 14, lines[i], small, "center", "center")
    end
    if #lines > 1 then screen:label(720, 148, 240, 16, lines[#lines], small, "center", "center") end
  elseif t.name == "MIDI" then
    local link = "LINK OFF"
    if s.settings.link then
      local n = s.settings.link_peers
      link = n == 1 and "1 LINK" or (n .. " LINKS")
    end
    screen:label(720, 100, 240, 24, link, style, "center", "center")
  elseif t.name == "HARDWARE" then
    -- (The MK3's outputs: Main on 1 and 2, the headphones on 3 and 4.)
    screen:label(786, 22, 12, 16, "L", small, "center", "center")
    screen:label(802, 22, 12, 16, "R", small, "center", "center")
    screen:circle(789, 42, 5, "text")
    screen:circle(808, 42, 5, "text")
    arrow_up(screen, 798, 54, 92, "text")
    screen:label(758, 154, 80, 18, "Main", theme.styles.knob_name, "center", "center")
    screen:label(758, 172, 80, 14, "1, 2", theme.styles.info_title, "center", "center")
    screen:circle(880, 36, 10, "text", 2)
    screen:rect(869, 36, 5, 9, "text")
    screen:rect(886, 36, 5, 9, "text")
    arrow_up(screen, 880, 54, 92, "text")
    screen:label(840, 154, 80, 18, "Phones", theme.styles.knob_name, "center", "center")
    screen:label(840, 172, 80, 14, "3, 4", theme.styles.info_title, "center", "center")
  end
end

-- The tabs, as the left screen lists them, four a row: the one shown filled.
local function draw_categories(screen, theme)
  local rows = (#TABS - 1) // ROW + 1
  local h = rows > 1 and 36 or 44
  local top = rows > 1 and 76 or 104
  for i, t in ipairs(TABS) do
    local x = 12 + (i - 1) % ROW * 117
    local y = top + (i - 1) // ROW * (h + 6)
    if i == tab then
      screen:rect(x, y, 111, h, "button_selected", theme.corner)
      widgets.chase(screen, theme, x, y, 111, h)
    else
      screen:frame(x, y, 111, h, "button", theme.corner)
    end
    screen:label(x, y, 111, h, t.name, theme.styles[i == tab and "head_selected" or "head"])
  end
end

-- A network's strength: four bars from (x, y), its top.
local function signal(screen, x, y, strength, c)
  for b = 1, 4 do
    local h = 4 + b * 4
    local lit = strength >= b * 25 - 10
    if lit then
      screen:rect(x + (b - 1) * 6, y + 20 - h, 4, h, c)
    else
      screen:frame(x + (b - 1) * 6, y + 20 - h, 4, h, c, 1)
    end
  end
end

-- A padlock at (x, y), for a network with a password.
local function padlock(screen, x, y, c)
  screen:frame(x + 2, y, 8, 9, c, 2)
  screen:rect(x, y + 7, 12, 10, c)
end

-- WI-FI: how it is on the left display, the networks on the right.
local function draw_wifi(screen, theme)
  local w = wifi()
  local style, small = theme.styles.default, theme.styles.info_title or theme.styles.default
  if not w.available then
    screen:label(480, 100, 480, 24, "Wi-Fi is set on the Maschine+", style, "center", "center")
    screen:label(480, 128, 480, 18, "Here, the computer's own settings join a network", small, "center", "center")
    return
  end
  screen:label(12, 150, 456, 24, w.status, style, "left", "center")
  local y = 176
  local at = w.address ~= "" and w.address or "deckard-plus.local"
  if w.hotspot then
    -- (What another device joins with: the network, its password.)
    screen:label(12, y, 100, 20, "HOTSPOT", small, "left", "center")
    screen:label(112, y, 200, 20, w.hotspot_name, style, "left", "center")
    screen:label(312, y, 156, 20, w.hotspot_password, style, "left", "center")
    y = y + 23
  end
  if w.files then
    -- (The address to open in a browser, and the password it asks for.)
    screen:label(12, y, 100, 20, "FILES", small, "left", "center")
    local url = "http://" .. at .. (w.files_port ~= 80 and (":" .. w.files_port) or "")
    screen:label(112, y, 230, 20, url, style, "left", "center")
    screen:label(342, y, 126, 20, w.files_password, style, "left", "center")
    y = y + 23
  end
  if w.ssh then
    -- (How to log in: the command, and root's password.)
    screen:label(12, y, 100, 20, "SSH", small, "left", "center")
    screen:label(112, y, 230, 20, "ssh root@" .. at, style, "left", "center")
    screen:label(342, y, 126, 20, w.ssh_password, style, "left", "center")
    y = y + 23
  end
  if #w.paired > 0 then
    -- (The desktops that sync with this Maschine+; SHIFT + HOTSPOT forgets them.)
    screen:label(12, y, 100, 20, "PAIRED", small, "left", "center")
    screen:label(112, y, 356, 20, table.concat(w.paired, ", "), style, "left", "center")
  end
  if leaving() then
    screen:label(480, 84, 480, 24, "Disconnect from " .. joined() .. "?", theme.styles.head or style, "center", "center")
    screen:label(480, 116, 480, 18, "The Maschine+ can't be on Wi-Fi and a hotspot at once.", small, "center", "center")
    screen:label(480, 138, 480, 18, "Computers and tablets join the hotspot instead.", small, "center", "center")
    return
  end
  local nets, at = networks()
  if #nets == 0 then
    screen:label(480, 100, 480, 24, w.busy and "Searching…" or "No networks found", style, "center", "center")
    return
  end
  local shown = 7
  local first = math.max(1, math.min(at - 3, #nets - shown + 1))
  for i = first, math.min(#nets, first + shown - 1) do
    local n = nets[i]
    local y = 36 + (i - first) * 33
    local on = i == at
    if on then screen:rect(484, y, 472, 30, "button_selected", theme.corner) end
    local c = on and "background" or "text"
    if n.secure then padlock(screen, 494, y + 7, c) end
    screen:label(514, y, 300, 30, n.ssid, theme.styles[on and "head_selected" or "head"] or style, "left", "center")
    local tag = n.in_use and "Connected" or (n.saved and "Saved" or "")
    if tag ~= "" then screen:label(810, y, 100, 30, tag, small, "right", "center") end
    signal(screen, 920, y + 5, n.signal, c)
  end
end

-- A QR code (its rows of '1' and '0') on the right display.
local function draw_qr(screen, qr)
  local n = #qr
  -- (Black on white in every theme, each module a whole number of pixels: cameras need both.)
  local each = 236 // n
  local side = n * each
  local left, top = 480 + (480 - side) // 2, 32 + (238 - side) // 2
  screen:rect(left, top, side, side, { 255, 255, 255 })
  for r, line in ipairs(qr) do
    local from = 1
    while true do
      local a, b = line:find("1+", from)
      if not a then break end
      screen:rect(left + (a - 1) * each, top + (r - 1) * each, (b - a + 1) * each, each, { 0, 0, 0 })
      from = b + 1
    end
  end
end

-- VIRTUAL JAM: how to join it on the left display, the QR code on the right.
local function draw_jam(screen, theme, s)
  local j, w = s.jam_share, s.wifi
  local style, small = theme.styles.default, theme.styles.info_title or theme.styles.default
  if not j.on then
    local says = j.note ~= "" and j.note or "Play the Jam on a tablet or phone"
    screen:label(480, 100, 480, 24, says, style, "center", "center")
    screen:label(480, 128, 480, 18, "Press START, then scan the code with its camera", small, "center", "center")
    return
  end
  local joined = j.connected > 0 and (j.connected .. " connected") or "Waiting for a tablet or phone"
  screen:label(12, 150, 456, 24, joined, style, "left", "center")
  local y = 176
  local function row(title, text, more)
    screen:label(12, y, 100, 20, title, small, "left", "center")
    screen:label(112, y, more and 200 or 356, 20, text, style, "left", "center")
    if more then screen:label(312, y, 156, 20, more, style, "left", "center") end
    y = y + 23
  end
  -- (On the Maschine+'s own network, that's joined first.)
  if w.hotspot then row("JOIN FIRST", w.hotspot_name, w.hotspot_password) end
  if j.address ~= "" then
    row("ADDRESS", j.address)
    row("CODE", j.code)
  end
  local n = #j.qr
  if n == 0 then
    screen:label(480, 112, 480, 24, j.note, style, "center", "center")
    return
  end
  draw_qr(screen, j.qr)
end

-- NI ACCOUNT: how it is on the left display; on the right, the code to approve, or the
-- products.
local function draw_ni(screen, theme, s)
  local ni = s.ni
  local style, small = theme.styles.default, theme.styles.info_title or theme.styles.default
  if not ni.available then
    screen:label(480, 100, 480, 24, "For NI's plug-ins on the Maschine+", style, "center", "center")
    screen:label(480, 128, 480, 18, "On a computer, Native Access activates them", small, "center", "center")
    return
  end
  screen:label(12, 150, 456, 24, ni.status, style, "left", "center")
  local y = 176
  local function row(title, text)
    screen:label(12, y, 100, 20, title, small, "left", "center")
    screen:label(112, y, 356, 20, text, style, "left", "center")
    y = y + 23
  end
  if ni.code ~= "" then
    row("OPEN", ni.address)
    row("CODE", ni.code)
    row("SIGN IN", "with the account you use on the Maschine+")
    if #ni.qr > 0 then draw_qr(screen, ni.qr) end
    return
  end
  if ni.account ~= "" then row("ACCOUNT", ni.account) end
  if #ni.products == 0 then
    screen:label(480, 100, 480, 24, "Activate NI's plug-ins for this drive", style, "center", "center")
    screen:label(480, 128, 480, 18, "Without it they run as demos, for 30 minutes", small, "center", "center")
    return
  end
  local first = math.max(1, math.min(ni_first, #ni.products - NI_ROWS + 1))
  for i = first, math.min(#ni.products, first + NI_ROWS - 1) do
    local p = ni.products[i]
    local y = 36 + (i - first) * 33
    screen:label(494, y, 290, 30, p.title, theme.styles.head or style, "left", "center")
    screen:label(790, y, 158, 30, p.tag, small, "right", "center")
  end
end

function settings.draw(screen, theme)
  local s = deckard.state()
  local t = TABS[tab]
  local buttons = {
    [1] = { text = "SETTINGS", selected = true },
    [5] = { arrows = true, text = t.name, left = tab > 1, right = tab < #TABS },
  }
  local k = naming_knob()
  if k then buttons[8] = { text = "NAME " .. k.own } end
  local cv = cv_knob()
  if cv then buttons[7] = { text = "CV " .. cv.own, selected = is_cv(cv) } end
  if t.wifi and s.wifi.available then
    buttons[4] = { text = "HOTSPOT", selected = s.wifi.hotspot }
    if s.wifi.ssh_available then buttons[2] = { text = "SSH", selected = s.wifi.ssh } end
    if s.wifi.files_available then buttons[3] = { text = "FILES", selected = s.wifi.files } end
    if has_passwords() then buttons[1] = { text = "PASSWORDS", selected = shifted() } end
    if shifted() then
      if buttons[2] then buttons[2].text = "CHANGE SSH" end
      if buttons[3] then buttons[3].text = "CHANGE FILES" end
      buttons[4] = #s.wifi.paired > 0 and { text = "UNPAIR" } or nil
    end
    buttons[7] = { text = s.wifi.busy and "SEARCHING" or "SEARCH" }
    buttons[8] = { text = on_chosen() and "DISCONNECT" or "CONNECT", disabled = #s.wifi.networks == 0 }
    if leaving() then
      buttons[4].selected = true
      buttons[7], buttons[8] = { text = "CANCEL" }, { text = "START", selected = true }
    end
  end
  if t.jam then buttons[8] = { text = s.jam_share.on and "STOP" or "START", selected = s.jam_share.on } end
  if t.ni and s.ni.available then
    local ask = s.ni.busy and "CANCEL" or s.ni.restart and "RESTART" or s.ni.account ~= "" and "ACTIVATE" or "SIGN IN"
    buttons[8] = { text = ask, selected = s.ni.busy or s.ni.restart }
    if s.ni.account ~= "" and not s.ni.busy then buttons[7] = { text = "SIGN OUT" } end
  end
  widgets.buttons(screen, theme, buttons)
  widgets.info_bar(screen, theme, widgets.focus_info(s))
  draw_categories(screen, theme)
  if t.wifi then
    draw_wifi(screen, theme)
    return
  end
  if t.jam then
    draw_jam(screen, theme, s)
    return
  end
  if t.ni then
    draw_ni(screen, theme, s)
    return
  end
  draw_tab(screen, theme, s)
  local p = page()
  local sides = { {}, {} }
  for k = 1, 8 do
    local knob = p.knobs[k]
    if knob and (not knob.shown or knob.shown()) then
      local label = type(knob.name) == "function" and knob.name() or knob.name
      sides[(k - 1) // 4 + 1][(k - 1) % 4 + 1] = { name = label, value = knob.value() }
    end
  end
  local groups = { {}, {} }
  for _, g in ipairs(p.groups) do
    table.insert(groups[(g.at - 1) // 4 + 1], { text = g.text, at = (g.at - 1) % 4 + 1 })
  end
  widgets.params(screen, theme, 0, groups[1], nil, sides[1])
  widgets.params(screen, theme, 480, groups[2], pages.count > 1 and paged.label(pages) or nil, sides[2])
end

return settings
