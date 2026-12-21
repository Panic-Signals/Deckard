-- Keyboard mode's pitch rows on the screens, as the software's piano roll has them:
-- every pitch, or with Fold to Scale on (`s.scale.fold`) only the scale's pitches and
-- any the focused sound's notes are on, so no note is hidden. Rows outside the scale
-- are shaded (red, as the software's piano roll).

local rows = {}

-- A row's and a key's shade outside the scale.
rows.OUT, rows.KEY_OUT = { 58, 22, 22 }, { 130, 50, 50 }

-- Whether `pitch` is in the scale (every pitch is in Main's Chromatic).
function rows.in_scale(s, pitch)
  local sc = s.scale
  local from = (pitch - (sc.root or 60)) % 12
  for _, st in ipairs(deckard.scales.steps[sc.bank][sc.kind]) do
    if st % 12 == from then return true end
  end
  return false
end

-- The focused sound's pitches sounding now (just started, or held down live), as a
-- set, and its colour: the rows the software's piano roll lights.
function rows.lit(s)
  local group = s.groups[s.group]
  local sound = group and group.sounds[s.sound]
  local set = {}
  if not sound then return set, { 255, 255, 255 } end
  for _, p in ipairs(sound.hits or {}) do set[p] = true end
  for _, p in ipairs(sound.held or {}) do set[p] = true end
  return set, sound.color or { 255, 255, 255 }
end

-- A lit row's shade, a fifth of the sound's colour (as the software's), and its key's.
function rows.LIT(c) return { c[1] // 5, c[2] // 5, c[3] // 5 } end
function rows.KEY_LIT(c) return { c[1], c[2], c[3] } end

-- (The pitches shown, by state: drawing asks for them many times a frame.)
local made = setmetatable({}, { __mode = "k" })

-- The pitches shown, the highest first, and each pitch's place among them.
function rows.list(s)
  local had = made[s]
  if had then return had.list, had.at end
  local used = {}
  if s.scale.fold then
    for _, n in ipairs(s.notes) do
      if n.sound == s.sound then used[n.pitch] = true end
    end
  end
  local list, at = {}, {}
  for p = 127, 0, -1 do
    if not s.scale.fold or used[p] or rows.in_scale(s, p) then
      list[#list + 1] = p
      at[p] = #list
    end
  end
  made[s] = { list = list, at = at }
  return list, at
end

-- The place of `pitch` among those shown, or of the nearest shown under it.
local function place(s, pitch)
  local list, at = rows.list(s)
  if at[pitch] then return at[pitch] end
  for i, p in ipairs(list) do
    if p < pitch then return i end
  end
  return #list
end

-- The place of the top row, `n` rows shown from about `high` down.
local function first(s, high, n)
  local list = rows.list(s)
  return math.max(1, math.min(place(s, high), #list - n + 1))
end

-- The pitch at the top of `n` rows from `high` (a pitch shown, `n` rows fitting).
function rows.top(s, high, n)
  return rows.list(s)[first(s, high, n)]
end

-- The pitch on row `r` (from 1) of `n` rows from `high`.
function rows.pitch(s, high, n, r)
  return rows.list(s)[first(s, high, n) + r - 1]
end

-- The row (from 1) a pitch is on, `n` rows from `high`; nil if it isn't shown.
function rows.row(s, high, n, pitch)
  local _, at = rows.list(s)
  return at[pitch] and at[pitch] - first(s, high, n) + 1
end

-- The top row's pitch moved up `steps` rows (down, negative).
function rows.scroll(s, high, steps, n)
  local list = rows.list(s)
  local i = math.max(1, math.min(first(s, high, n) - steps, #list - n + 1))
  return list[i]
end

-- The top row's pitch with `n` rows centred on the focused sound's notes (C3 without
-- any).
function rows.centred(s, n)
  local low, high
  for _, x in ipairs(s.notes) do
    if x.sound == s.sound then low, high = math.min(low or x.pitch, x.pitch), math.max(high or x.pitch, x.pitch) end
  end
  local list = rows.list(s)
  local i = place(s, low and (low + high) // 2 or 60) - n // 2
  return list[math.max(1, math.min(i, #list - n + 1))]
end

-- The top row's pitch moved as little as it takes to show `low`..`high`.
function rows.show(s, top, low, high, n)
  local i = first(s, top, n)
  local hi, lo = place(s, high), place(s, low)
  if hi < i then i = hi end
  if lo > i + n - 1 then i = lo - n + 1 end
  local list = rows.list(s)
  return list[math.max(1, math.min(i, #list - n + 1))]
end

-- Whether row `r` of `n` from `high` is the lowest shown of its octave (its C is named
-- there when folded).
function rows.octave_base(s, high, n, r)
  local p, below = rows.pitch(s, high, n, r), rows.pitch(s, high, n, r + 1)
  return p ~= nil and (below == nil or below // 12 ~= p // 12)
end

return rows
