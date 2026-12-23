-- The mark on a muted sound's or group's tile: a crossed-out speaker in its middle, in
-- the tile's own colour.

local mute_mark = {}

local function round(v) return math.floor(v + 0.5) end

-- The mark in the middle of the `w` × `h` tile at (`x`, `y`), as high as the tile allows:
-- the speaker in `ink`, and an edge of `fill` (the tile's) that keeps the stroke apart
-- from the speaker it crosses.
function mute_mark.draw(screen, x, y, w, h, ink, fill)
  -- (Drawn on a 20 × 20 grid, `u` pixels a cell: the speaker faces right, a little right
  -- of the middle, so the stroke crosses the whole of it.)
  local u = math.max(24, math.min(40, h * 0.55)) / 20
  local cx, cy = x + w / 2, y + h / 2
  local function at(gx, gy) return cx + gx * u, cy + gy * u end
  local x0, y0 = at(-9, -9)
  local x1, y1 = at(9, 9)
  -- Its magnet, and the cone widening from it.
  local mx, my = at(-6, -3)
  screen:rect(round(mx), round(my), round(4 * u), round(6 * u), ink, 0)
  local tx, ty = at(-5, -8)
  screen:triangle(round(tx), round(ty), round(8 * u), round(16 * u), "left", ink)
  screen:line(x0, y0, x1, y1, 4.5 * u, fill)
  screen:line(x0, y0, x1, y1, 1.8 * u, ink)
end

return mute_mark
