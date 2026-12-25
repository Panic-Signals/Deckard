-- The soloed sound and group, and the pulse their lights keep. Solo has no state of its
-- own: soloing mutes the others. So one is soloed when it's the only one that plays and
-- another is muted.

local solo = {}

-- A pulse a second: bright for its first half.
local PERIOD = 1

-- The only one of `list` (1..`count`) that plays while another is muted, or nil;
-- `counts(x)` says which of them to look at.
local function only(list, count, counts)
  local playing, muted = nil, false
  for i = 1, count do
    local x = list[i]
    if x and counts(x) then
      if x.muted then
        muted = true
      elseif playing then
        return nil
      else
        playing = i
      end
    end
  end
  return muted and playing or nil
end

-- The soloed sound of the focused group (1–16), or nil.
function solo.sound(s)
  local group = s.groups[s.group]
  return group and only(group.sounds, 16, function(snd) return snd.used end)
end

-- The soloed group, or nil.
function solo.group(s)
  return only(s.groups, #s.groups, function() return true end)
end

-- Whether a soloed one's light is bright now.
function solo.bright()
  return deckard.now() % PERIOD < PERIOD / 2
end

return solo
