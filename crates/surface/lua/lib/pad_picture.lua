-- A pad's picture in its tile (Pad mode's page): its sample with where it's playing, or
-- the signal its sound has just made (the newest at the right), and an icon for an
-- instrument (a keyboard) or an effect ("FX"). `pic` is `deckard.pad_picture(n)`:
-- { kind = "sample" | "instrument" | "effect" | "other", wave, head }, `wave` read as
-- `low, high, …` (`#wave`, `wave[i]`).

local pad_picture = {}

-- How wide the icon is beside the tile's name (0: none).
function pad_picture.icon_width(pic)
  return (pic.kind == "instrument" or pic.kind == "effect") and 19 or 0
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
-- (`screen:wave` draws it in DECKARD: column by column here, sixteen of them a frame
-- took a third of the UI's time.)
function pad_picture.wave(screen, x, y, w, h, pic, ink)
  screen:wave(x, y, w, h, pic.wave, ink, pic.kind == "sample", pic.head)
end

return pad_picture
