-- What the jog wheel changed (TEMPO, SWING, VOLUME, or held-step VELOCITY), as the info
-- bar shows it instead of the tempo and scene: the value, then its name ("3.0 %",
-- "MASTER SWING"), as Maschine's quick edit. It shows from the first turn while the
-- wheel's mode is on (or while a step pad is held), and lingers briefly after. Pages
-- without an info bar (Mixer, Arrange) get a matching inline bar strip via `draw_overlay`.

local wheel = require("lib.wheel")

local quick_edit = {}

local shown, changed_at = nil, nil
local LINGER = 1.5

-- Held-step velocity state: label ("STEP 3 VELOCITY"), whether a step pad/button is
-- still held, when the wheel last turned (or the pad/button was released), and whether
-- the current draw pass already rendered it inside an info bar / info_on_row.
local vel_label, vel_held, vel_at = nil, false, nil
local VEL_LINGER = 0.8
local bar_drawn = false

-- The wheel changed `what` ("tempo", "swing" or "volume").
function quick_edit.changed(what)
  shown, changed_at = what, deckard.now()
  if what ~= "velocity" then
    vel_label, vel_held, vel_at = nil, false, nil
  end
  -- (Drawn again when it's due to go.)
  if deckard.redraw_until then deckard.redraw_until(changed_at + LINGER + 0.03) end
end

-- The wheel changed the held step(s)' velocity: show `label` (e.g. "STEP 3 VELOCITY")
-- while held and briefly after the last turn or release.
function quick_edit.step_velocity(label, held)
  local now = deckard.now()
  vel_label = label or "STEP VELOCITY"
  vel_held = held == true
  vel_at = now
  shown, changed_at = "velocity", now
  if deckard.redraw_until then deckard.redraw_until(now + VEL_LINGER + 0.03) end
end

-- The last held step pad/button was released: let the velocity readout linger briefly
-- then disappear.
function quick_edit.step_velocity_release()
  if not vel_label then return end
  vel_held = false
  local now = deckard.now()
  vel_at = now
  changed_at = now
  if deckard.redraw_until then deckard.redraw_until(now + VEL_LINGER + 0.03) end
end

-- Hide the step velocity readout immediately (e.g. when turning a knob or changing page).
function quick_edit.clear_step_velocity()
  vel_label, vel_held, vel_at = nil, false, nil
  if shown == "velocity" then shown = nil end
end

-- Min and max velocity across the selected notes in the pattern's span.
local function selected_velocity(s)
  if not s or not s.notes then return nil, nil end
  local a = s.pattern_start or 0
  local b = a + math.max(1, s.pattern_length or 1)
  local lo, hi = nil, nil
  for _, n in ipairs(s.notes) do
    if n.selected and n.position >= a and n.position < b then
      local v = n.velocity
      if not lo or v < lo then lo = v end
      if not hi or v > hi then hi = v end
    end
  end
  return lo, hi
end

local function velocity_text(lo, hi)
  if not lo then return nil end
  if lo == hi then return tostring(lo) end
  return lo .. "-" .. hi
end

local function db_text(db)
  if db == -math.huge or db < -120 then return "-inf dB" end
  return string.format("%.1f dB", db)
end

-- The info bar's values while it shows, else nil.
function quick_edit.values(s)
  local now = deckard.now()
  if shown == "velocity" then
    local lingers = vel_at and now - vel_at < VEL_LINGER
    if not vel_held and not lingers then
      shown, vel_label, vel_at = nil, nil, nil
      return nil
    end
    local text = velocity_text(selected_velocity(s))
    if not text then return nil end
    bar_drawn = true
    return { { text = text }, { text = vel_label or "VELOCITY", title = true } }
  end
  local lingers = changed_at and now - changed_at < LINGER
  if not shown or (wheel.mode ~= shown and not lingers) then
    shown = nil
    return nil
  end
  local value, title
  if shown == "tempo" then
    value, title = string.format("%.2f BPM", s.tempo), "TEMPO"
  elseif shown == "swing" then
    value, title = string.format("%.1f %%", s.swing), "MASTER SWING"
  else
    value, title = db_text(s.volume_db), "MASTER VOL"
  end
  bar_drawn = true
  return { { text = value }, { text = title, title = true } }
end

-- Inline fallback for pages without an info bar (e.g. Mixer, Arrange): matches the
-- top-bar TEMPO quick-edit style rather than drawing a modal box over the page.
-- Pages with `widgets.info_bar` / `widgets.info_on_row` already drew it, so this is a
-- no-op there.
function quick_edit.draw_overlay(screen, theme)
  local drew_in_bar = bar_drawn
  bar_drawn = false
  if drew_in_bar or shown ~= "velocity" or not vel_label then return end
  local page = deckard.page()
  if page == "browse" or page == "ask" then return end
  local now = deckard.now()
  if not vel_held and (not vel_at or now - vel_at >= VEL_LINGER) then
    shown, vel_label, vel_at = nil, nil, nil
    return
  end
  local s = deckard.state()
  local text = velocity_text(selected_velocity(s))
  if not text then return end
  local val_st = (theme.styles and theme.styles.default) or {}
  local title_st = (theme.styles and theme.styles.info_title) or val_st
  local vw = screen:text_width(text, val_st)
  local tw = screen:text_width(vel_label, title_st)
  local pad = 10
  local total = vw + 4 + tw
  local right = theme.info_in_tabs and 954 or 470
  local bx = right - total - pad
  local bw = total + pad * 2
  screen:rect(bx, 35, bw, 24, "bar", theme.corner)
  screen:label(right - tw, 39, tw, 16, vel_label, title_st, "center", "bottom")
  screen:label(right - tw - 4 - vw, 38, vw, 18, text, val_st, "center", "bottom")
end

return quick_edit
