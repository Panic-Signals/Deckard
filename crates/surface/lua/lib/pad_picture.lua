-- A pad's picture in its tile (Pad mode's page): its sample with where it's playing, or
-- the signal its sound has just made (the newest at the right), and an icon for an
-- instrument (a keyboard) or an effect ("FX"). `pic` is `deckard.pad_picture(n)`:
-- { kind = "sample" | "instrument" | "effect" | "other", wave = { low, high, … }, head }.

local pad_picture = {}

-- How wide the icon is beside the tile's name (0: none).
function pad_picture.icon_width(pic)
  return (pic.kind == "instrument" or pic.kind == "effect") and 19 or 0
end

-- `ink` at `alpha` (0-255).
local function faint(ink, alpha)
  return { ink[1], ink[2], ink[3], alpha }
end

-- The icon, its top left at (`x`, `y`): 15 × 10.
function pad_picture.icon(screen, x, y, pic, ink)
  if pic.kind == "instrument" then
    -- A keyboard: four white keys, black keys between the first two and the last two.
    screen:rect(x, y, 15, 1, ink)
    screen:rect(x, y + 9, 15, 1, ink)
    for k = 0, 4 do
      local kx = x + math.min(14, k * 4 - (k > 2 and 1 or 0))
      screen:rect(kx, y, 1, 10, ink)
    end
    screen:rect(x + 3, y + 1, 3, 5, ink)
    screen:rect(x + 10, y + 1, 3, 5, ink)
  elseif pic.kind == "effect" then
    screen:label(x, y - 2, 16, 13, "FX", { size = 10, color = ink }, "left", "center")
  end
end

-- The wave in `w` × `h` at (`x`, `y`), in `ink`. A sample: faint, and bright up to
-- where it's playing, with a line there. A signal: bright, on a faint middle line.
function pad_picture.wave(screen, x, y, w, h, pic, ink)
  local wave = pic.wave
  local n = #wave // 2
  if n == 0 or w < 4 then return end
  local mid, half = y + h / 2, h / 2
  local sample = pic.kind == "sample"
  local dim = faint(ink, 105)
  local head = sample and pic.head and math.max(0, math.min(w - 1, math.floor(pic.head * w)))
  if not sample then screen:rect(x, math.floor(mid), w, 1, faint(ink, 60)) end
  for c = 0, w - 1 do
    local i = math.min(n - 1, c * n // w)
    local lo, hi = wave[2 * i + 1], wave[2 * i + 2]
    if hi - lo > 0.01 then
      local top = math.floor(mid - math.min(1, hi) * half)
      local bottom = math.ceil(mid - math.max(-1, lo) * half)
      local lit = not sample or (head and c <= head)
      screen:rect(x + c, top, 1, math.max(1, bottom - top), lit and ink or dim)
    end
  end
  if head then screen:rect(x + head, y, 1, h, ink) end
end

return pad_picture
