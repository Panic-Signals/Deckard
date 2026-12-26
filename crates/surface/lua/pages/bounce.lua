-- A bounce (Pad mode's SHIFT + BOUNCE, or the Sound menu's), as Maschine shows it on
-- the controller: first the question its dialog asks, then how far the bounce is. It
-- shows over whatever page is up while `deckard.state().bounce` is there, and that
-- page comes back when the bounce is refused, done or cancelled (here or on the
-- computer).
--
--   display 6         DON'T ALLOW
--   display 7         ALLOW ONCE
--   display 8         ALWAYS ALLOW (no question for the rest of the session);
--                     while it bounces, CANCEL

local widgets = require("lib.widgets")

local bounce = {}

local ANSWERS = { [6] = "no", [7] = "once", [8] = "always" }

local function running()
  local b = deckard.state().bounce
  return b and b.progress
end

function bounce.button(name, down)
  local n = tonumber(name:match("^SCREEN_(%d)$"))
  if not n then
    -- (Nothing else is pressed under it: not another page.)
    return name ~= "SHIFT"
  end
  if not down then return true end
  if running() then
    if n == 8 then deckard.bounce_answer("cancel") end
  elseif ANSWERS[n] then
    deckard.bounce_answer(ANSWERS[n])
  end
  return true
end

function bounce.wheel()
  return true
end

function bounce.knob()
  return true
end

function bounce.pad()
  return true
end

function bounce.leds()
  for i = 1, 8 do deckard.led("SCREEN_" .. i, "off") end
  if running() then
    deckard.led("SCREEN_8", "dim")
  else
    deckard.led("SCREEN_6", "dim")
    deckard.led("SCREEN_7", "on")
    deckard.led("SCREEN_8", "dim")
  end
end

function bounce.draw(screen, theme)
  local b = deckard.state().bounce
  if not b then return end
  local big = { font = "roboto-bold", size = 22, color = "text" }
  local st = { font = theme.styles.default.font, size = 18, color = "text" }
  if b.progress then
    widgets.buttons(screen, theme, { [8] = { text = "CANCEL" } })
    screen:label(10, 106, 460, 60, "Bounce in Progress", big, "center", "center")
    local f = math.max(0, math.min(1, b.progress))
    screen:label(580, 136, 280, 24, math.floor(f * 100 + 0.5) .. "%", st, "center", "center")
    local edge = theme.colors.text
    screen:frame(580, 166, 280, 20, { edge[1], edge[2], edge[3], 76 }, 1)
    local w = math.floor(272 * f)
    if w > 0 then screen:rect(584, 170, w, 12, { edge[1], edge[2], edge[3], 179 }) end
    return
  end
  widgets.buttons(screen, theme, {
    [6] = { text = "DON'T ALLOW" },
    [7] = { text = "ALLOW ONCE", selected = true },
    [8] = { text = "ALWAYS ALLOW" },
  })
  screen:label(10, 106, 460, 60, "Bounce", big, "center", "center")
  local weak = { size = 18, color = "weak" }
  screen:label(490, 76, 460, 24, "Bouncing renders the sound's patterns to audio", st, "center", "center")
  screen:label(490, 102, 460, 24, "and replaces its plug-ins with an Audio", st, "center", "center")
  screen:label(490, 128, 460, 24, "plug-in playing them.", st, "center", "center")
  screen:label(490, 168, 460, 24, "You can undo it while this project is open.", weak, "center", "center")
end

return bounce
