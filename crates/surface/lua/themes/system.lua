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

return {
  base = "maschine",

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
