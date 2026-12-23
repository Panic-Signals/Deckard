-- System: the colours of your desktop's theme. On Omarchy, the current theme's whole
-- palette; elsewhere on Linux, dark or light and the accent colour your desktop sets
-- (GNOME, KDE and others). Switch the desktop's theme and the screens follow within a
-- second or two. With no colours from the desktop, it draws as Maschine.
--
-- SYSTEM holds them: `mode` ("dark" or "light") and named colours, each {r, g, b}:
-- always background, foreground and accent; from Omarchy also selection, muted,
-- dark_background, lighter_background, red, green, yellow, orange, blue, cyan,
-- magenta and their bright_ versions. Copy this file under a new name to map them
-- differently.

local S = SYSTEM
if not S then
  return { base = "maschine" }
end

local function mix(a, b, t)
  local function m(i)
    return math.floor(a[i] * (1 - t) + b[i] * t + 0.5)
  end
  return { m(1), m(2), m(3) }
end

local BG = S.background
local FG = S.foreground
local ACCENT = S.accent
-- Panels a step off the ground, lines further, quiet text half way to the ground.
local DEEP = S.dark_background or mix(BG, { 0, 0, 0 }, 0.35)
local PANEL = S.lighter_background or mix(BG, FG, 0.07)
local LINE = mix(BG, FG, 0.22)
local COMMENT = S.muted or mix(FG, BG, 0.5)
local MUTED = mix(FG, BG, 0.35)
local TEXT = mix(FG, BG, 0.12)
local BRIGHT = S.bright_foreground or FG
local SELECTED = S.selection or ACCENT
local RED = S.red or { 0xe0, 0x3c, 0x3c }
local SECOND = S.cyan or S.blue or mix(ACCENT, FG, 0.4)

-- The project's colours as text. On a light screen Maschine's bright yellows and
-- greens vanish, so each one that doesn't read takes the desktop theme's own nearest
-- hue instead (a light Omarchy theme's palette is already deeper, made for its
-- ground), deepened only as far as it takes to read (4.5 : 1). A theme with no
-- colours of its own (White) writes them all in its text colour. On a dark screen
-- they stay Maschine's.
local MASCHINE = {
  { 0xff, 0x00, 0x1e }, { 0xff, 0x74, 0x42 }, { 0xfc, 0x98, 0x24 }, { 0xff, 0xdd, 0x1a },
  { 0xff, 0xff, 0x19 }, { 0xa3, 0xff, 0x18 }, { 0x53, 0xff, 0x53 }, { 0x19, 0xea, 0xa3 },
  { 0x19, 0xea, 0xeb }, { 0x18, 0xce, 0xff }, { 0x4d, 0x94, 0xff }, { 0x84, 0x72, 0xff },
  { 0xb6, 0x6e, 0xff }, { 0xdf, 0x5f, 0xff }, { 0xff, 0x53, 0xf0 }, { 0xff, 0x48, 0x80 },
  { 0xff, 0xff, 0xff },
}

local function luminance(c)
  local function ch(v)
    v = v / 255
    if v <= 0.04045 then return v / 12.92 end
    return ((v + 0.055) / 1.055) ^ 2.4
  end
  return 0.2126 * ch(c[1]) + 0.7152 * ch(c[2]) + 0.0722 * ch(c[3])
end

local function contrast(a, b)
  local x, y = luminance(a), luminance(b)
  if x < y then x, y = y, x end
  return (x + 0.05) / (y + 0.05)
end

-- Hue (0..360) and saturation (0..1).
local function hue(c)
  local r, g, b = c[1] / 255, c[2] / 255, c[3] / 255
  local hi, lo = math.max(r, g, b), math.min(r, g, b)
  local d = hi - lo
  if hi == 0 or d == 0 then return 0, 0 end
  local h
  if hi == r then
    h = ((g - b) / d) % 6
  elseif hi == g then
    h = (b - r) / d + 2
  else
    h = (r - g) / d + 4
  end
  return h * 60, d / hi
end

local HUES = {}
for _, name in ipairs({ "red", "orange", "yellow", "green", "cyan", "blue", "magenta" }) do
  for _, n in ipairs({ name, "bright_" .. name }) do
    local c = S[n]
    if c and select(2, hue(c)) > 0.2 then HUES[#HUES + 1] = c end
  end
end

local function nearest(c)
  local h = hue(c)
  local best, far = nil, 361
  for _, o in ipairs(HUES) do
    local d = math.abs(hue(o) - h)
    d = math.min(d, 360 - d)
    if d < far then best, far = o, d end
  end
  return best
end

local LIGHT = luminance(BG) > luminance(FG)
local PALETTE_TEXT = {}
for i, c in ipairs(MASCHINE) do
  if not LIGHT or contrast(c, BG) >= 4.5 then
    PALETTE_TEXT[i] = c
  elseif i == #MASCHINE or #HUES == 0 then
    PALETTE_TEXT[i] = FG
  else
    local own = nearest(c)
    local w = own
    for step = 1, 20 do
      if contrast(w, BG) >= 4.5 then break end
      w = mix(own, { 0, 0, 0 }, step / 20)
    end
    PALETTE_TEXT[i] = w
  end
end

return {
  base = "maschine",
  palette_text = PALETTE_TEXT,

  colors = {
    background = BG,
    panel = PANEL,
    text = BRIGHT,
    weak = COMMENT,
    accent = ACCENT,
    record = RED,
    on_colour = BG,
    button = LINE,
    button_text = TEXT,
    button_selected = ACCENT,
    button_selected_text = BG,
    button_off = PANEL,
    arrow_off = LINE,
    bar = BG,
    tile_off = PANEL,
    pad_empty = PANEL,
    pad_empty_text = MUTED,
    pad_add = LINE,
    separator = COMMENT,
    wave_off = mix(BG, FG, 0.15),
    wave_unsliced = mix(BG, FG, 0.35),
    wave_selection = mix(BG, SELECTED, 0.25),
    slice_focus = mix(BG, SELECTED, 0.35),
    slice_marker = MUTED,
    meter_empty = PANEL,
    marker = SECOND,
    zone_white = PANEL,
    zone_black = DEEP,
    zone_line = DEEP,
    mixer_name = TEXT,
    mixer_on = BRIGHT,
    mixer_headroom = COMMENT,
    mixer_scale = COMMENT,
    mixer_track = PANEL,
    mixer_zero = MUTED,
    mixer_focused = DEEP,
    muted = COMMENT,
    mixer_value_muted = COMMENT,
    mixer_add = MUTED,
    ideas_bg = BG,
    ideas_line = LINE,
    ideas_tab_edge = DEEP,
    ideas_tile_top = LINE,
    ideas_faded = PANEL,
    ideas_group_name = TEXT,
    song_bg = BG,
    song_tick = COMMENT,
    song_empty = BG,
    song_bar_line = DEEP,
    song_section_edge = DEEP,
    song_tab = PANEL,
    song_tab_focus = LINE,
    song_tab_edge = DEEP,
    song_tab_text = TEXT,
    browse_bracket = SECOND,
    browse_param_none = COMMENT,
    browse_param_all = MUTED,
    browse_row = BG,
    browse_tile = LINE,
  },
}
