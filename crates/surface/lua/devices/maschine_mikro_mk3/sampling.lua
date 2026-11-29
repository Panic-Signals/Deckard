-- Maschine Mikro MK3 full Sampling controller module (RECORD, EDIT, SLICE, ZONE, LAYERS).
-- Works seamlessly with both Classic Sampler and New Sampler (Original / Advanced / Layers),
-- plus 25-LED Smart Strip visual play-range / slice-boundary / parameter scrubbing.
-- Clean-room Deckard Lua script.

local S = {}

local WHITE = 16
local CYAN = 8

S.TABS = {
  [1] = "RECORD",
  [2] = "EDIT",
  [3] = "SLICE",
  [4] = "ZONE",
  [5] = "LAYERS",
}

local EDIT_FUNCS = {
  { "TRUNCATE", 1 },
  { "NORMALIZE", 2 },
  { "REVERSE", 3 },
  { "FADE IN", 4 },
  { "FADE OUT", 5 },
  { "FIX DC", 6 },
  { "SILENCE", 7 },
  { "CUT", 8 },
  { "COPY", 9 },
  { "PASTE", 10 },
  { "DUPLICATE", 11 },
  { "AUTOLOOP", "auto_loop" },
  { "STEMS", "stems" },
}

local function sm_of(s)
  return (s and s.sampling) or {}
end

local function is_layers(sm)
  return sm.sampler == "layers"
end

function S.tab_sequence(sm)
  local samp = sm.sample
  if samp and samp.take then
    return is_layers(sm) and { 1, 2, 5 } or { 1, 2 }
  end
  if is_layers(sm) then
    return { 1, 2, 5, 4 }
  end
  return { 1, 2, 3, 4 }
end

local function has_tempo_page(sm)
  for _, p in ipairs((sm.pages and sm.pages[2]) or {}) do
    if p.name == "TEMPO / PITCH" then return true end
  end
  return false
end

local function current_slice(st, sm)
  local slices = sm.sample and sm.sample.slices
  local n = slices and #slices or 0
  if n == 0 then return nil, 0 end
  local idx = st.sampling_slice or (sm.sample and sm.sample.focus_slice) or 1
  idx = st.clamp(idx, 1, n)
  st.sampling_slice = idx
  return idx, n
end

local function slice_bank(idx)
  return math.floor((math.max(1, idx or 1) - 1) / 16) * 16
end

function S.items(st, s)
  local sm = sm_of(s)
  local tab = sm.tab or 1
  local list = {}

  if tab == 1 then
    local rec = sm.record or {}
    if rec.waiting or rec.recording then
      list[#list + 1] = { kind = "record", action = "stop", label = rec.waiting and "WAIT STOP" or "REC STOP" }
      list[#list + 1] = { kind = "record", action = "cancel", label = "CANCEL REC" }
      return list
    end
    list[#list + 1] = { kind = "record", action = "start", label = "START REC" }
    for p_idx, pg in ipairs((sm.pages and sm.pages[1]) or {}) do
      for k_idx, k in ipairs(pg.knobs or {}) do
        list[#list + 1] = { kind = "knob", tab = 1, page = p_idx, knob_idx = k_idx, page_name = pg.name, knob = k, label = k.name or k.key }
      end
    end
    if (sm.takes or 0) > 0 then
      list[#list + 1] = { kind = "take_ctl", action = "pick", label = "TAKE" }
      list[#list + 1] = { kind = "take_ctl", action = "delete", label = "DEL TAKE" }
    end
    if is_layers(sm) and sm.layer_pending then
      list[#list + 1] = { kind = "call", call = "apply_take_layer", label = "APPLY LAYER" }
    end
    return list
  end

  if tab == 2 or tab == 4 then
    for p_idx, pg in ipairs((sm.pages and sm.pages[tab]) or {}) do
      for k_idx, k in ipairs(pg.knobs or {}) do
        list[#list + 1] = { kind = "knob", tab = tab, page = p_idx, knob_idx = k_idx, page_name = pg.name, knob = k, label = (pg.name and (pg.name .. ":" .. (k.name or ""))) or k.name }
      end
    end
    if tab == 2 and sm.sample then
      local is_new = has_tempo_page(sm)
      if is_new then
        list[#list + 1] = { kind = "call", call = "reanalyze", label = "ANALYZE BPM" }
        list[#list + 1] = { kind = "call", call = "double_bpm", label = "BPM x2" }
        list[#list + 1] = { kind = "call", call = "halve_bpm", label = "BPM 1/2" }
        list[#list + 1] = { kind = "call", call = "to_project", label = "SYNC PROJ" }
        list[#list + 1] = { kind = "call", call = "match_key", label = "MATCH KEY" }
      end
      for _, f in ipairs(EDIT_FUNCS) do
        list[#list + 1] = { kind = "edit", fn = f[2], label = f[1] }
      end
      if not sm.sample.take then
        list[#list + 1] = { kind = "call", call = "convert", label = is_new and "TO SAMPLER" or "TO NEW SMPLR" }
      end
    elseif tab == 4 and sm.sample then
      list[#list + 1] = { kind = "zone_ctl", label = "ZONE" }
      if #(sm.sample.zones or {}) > 1 then
        list[#list + 1] = { kind = "call", call = "remove_zone", arg = sm.sample.focus_zone or 1, label = "DEL ZONE" }
      end
    end
    return list
  end

  if tab == 3 then
    local sk = sm.slice or {}
    local function push_slice_knob(key, name_override)
      local k = sk[key]
      if k then
        list[#list + 1] = { kind = "knob", tab = 3, page = 1, knob_idx = k.index, page_name = "SLICER", knob = k, label = name_override or k.name or key }
      end
    end
    push_slice_knob("Slice.Mode", "SLICE MODE")
    local mode = sk["Slice.Mode"] and sk["Slice.Mode"].text or ""
    if mode == "Split" then
      push_slice_knob("Slice.Split", "SLICES")
    elseif mode == "Grid" then
      push_slice_knob("Slice.Grid", "GRID")
    elseif mode == "Detect" then
      push_slice_knob("Slice.Density", "SENSITIVITY")
      push_slice_knob("Slice.ZeroX", "ZERO-X")
    elseif mode == "Find" then
      push_slice_knob("Slice.Find", "SAMPLES")
    elseif mode == "Random" then
      push_slice_knob("Slice.Random", "SAMPLES")
    end

    local cur, n = current_slice(st, sm)
    if n > 0 and cur then
      list[#list + 1] = { kind = "slice_focus", label = "SLICE" }
      list[#list + 1] = { kind = "slice_edge", which = "start", slice = cur, label = "SLICE START" }
      if sm.sample.slices[cur + 1] then
        list[#list + 1] = { kind = "slice_edge", which = "end", slice = cur + 1, label = "SLICE END" }
      end
    end

    push_slice_knob("Slice.To", "APPLY TO")
    push_slice_knob("Slice.Apply", "PATTERN")
    push_slice_knob("Slice.Order", "ORDER")

    if n > 0 and cur then
      list[#list + 1] = { kind = "call", call = "apply_slices", label = "APPLY CHOPS" }
      list[#list + 1] = { kind = "call", call = "key_shift", arg = cur, label = "KEY SHIFT" }
      list[#list + 1] = { kind = "call", call = "split_slice", arg = cur, label = "SPLIT SLICE" }
      list[#list + 1] = { kind = "call", call = "remove_slice", arg = cur, label = "DEL SLICE" }
      list[#list + 1] = { kind = "call", call = "clear_slices", label = "CLEAR SLICES" }
      if mode == "Find" or mode == "Random" then
        list[#list + 1] = { kind = "call", call = "keep_slice", arg = cur, label = "KEEP SLICE" }
      end
      if mode == "Random" then
        list[#list + 1] = { kind = "call", call = "reroll", label = "RE-ROLL" }
      end
    end
    return list
  end

  if tab == 5 then
    local layers = (sm.sample and sm.sample.layers) or {}
    if #layers > 0 then
      list[#list + 1] = { kind = "layer_focus", label = "LAYER" }
      list[#list + 1] = { kind = "layer_level", label = "LAYER LVL" }
    end
    for p_idx, pg in ipairs((sm.pages and sm.pages[5]) or {}) do
      for k_idx, k in ipairs(pg.knobs or {}) do
        list[#list + 1] = { kind = "knob", tab = 5, page = p_idx, knob_idx = k_idx, page_name = pg.name, knob = k, label = (pg.name and (pg.name .. ":" .. (k.name or ""))) or k.name }
      end
    end
    if #layers > 0 then
      list[#list + 1] = { kind = "call", call = "spread_layers", label = "SPREAD" }
      list[#list + 1] = { kind = "call", call = "remove_layer", arg = sm.sample.layer or 1, label = "REM LAYER" }
    end
    return list
  end

  return list
end

function S.current(st, s)
  local list = S.items(st, s)
  if #list == 0 then return nil, 1, 0 end
  local idx = st.clamp(st.sampling_item or 1, 1, #list)
  st.sampling_item = idx
  return list[idx], idx, #list
end

local function is_frame_knob(k)
  return k and (k.step or 1) >= 1 and ((k.max or 0) - (k.min or 0)) > 1000
end

local function view_span(sm)
  local smp = sm.sample
  if not smp or not smp.view then return math.max(100, (smp and smp.frames) or 44100) end
  return math.max(100, (smp.view[2] or 0) - (smp.view[1] or 0))
end

local function step_knob_value(st, sm, k, steps)
  local shift = st.shift()
  local cur = k.value or k.min or 0
  local min_v, max_v, step_v = k.min or 0, k.max or 1, k.step or 1
  if min_v >= max_v then return nil end

  local delta
  if is_frame_knob(k) then
    local span = view_span(sm)
    local per = shift and math.max(1, math.floor(span / 512 + 0.5)) or math.max(1, math.floor(span / 64 + 0.5))
    delta = steps * per
  elseif step_v < 1 then
    local span = max_v - min_v
    if span > 10 then
      -- Tune (-36..36 step 0.01): 0.50 st coarse, 0.01 st fine
      delta = steps * (shift and step_v or 0.5)
    else
      delta = steps * step_v * (shift and 1 or 5)
    end
  elseif (max_v - min_v) / step_v > 200 then
    -- Attack/Decay in frames (step=ms) or Speed (25..400): 5x coarse, 1x fine
    delta = steps * step_v * (shift and 1 or 5)
  else
    delta = steps * step_v
  end

  local raw = st.clamp(cur + delta, min_v, max_v)
  local snapped = math.floor((raw - min_v) / step_v + 0.5) * step_v + min_v
  snapped = st.clamp(math.floor(snapped * 1000 + 0.5) / 1000, min_v, max_v)
  if snapped == cur then return nil end
  return snapped
end

local function run_call(st, s, item)
  local sm = sm_of(s)
  if item.kind == "record" then
    deckard.record_sample(item.action == "cancel")
    st.popup("RECORD", item.label)
  elseif item.kind == "edit" then
    if type(item.fn) == "number" then
      deckard.sampling_call("edit", item.fn)
    elseif item.fn == "stems" and sm.stems and sm.stems.focused then
      deckard.sampling_call("cancel_stems")
    else
      deckard.sampling_call(item.fn)
    end
    st.popup("EDIT", item.label)
  elseif item.kind == "call" then
    deckard.sampling_call(item.call, item.arg)
    st.popup("SAMPLING", item.label)
  elseif item.kind == "take_ctl" and item.action == "delete" and sm.take then
    deckard.take(sm.take, true)
    st.popup("TAKE DELETED")
  end
end

function S.pad_silenced(st, s)
  if not st.sampling_is_open(s) or st.overlay ~= nil or st.dup_active then return false end
  local sm = sm_of(s)
  if sm.sampler_ask then return true end
  if sm.tab == 3 and not is_layers(sm) then return true end
  if sm.tab == 1 and st.sampling_takes_pads then return true end
  return false
end

function S.button(st, canon, down)
  local s = deckard.state()
  if not st.sampling_is_open(s) or st.overlay ~= nil or st.dup_active then
    return false
  end
  local sm = sm_of(s)

  if sm.sampler_ask then
    if canon == "LEFT" and down then
      deckard.sampling_call("sampler_answer", 0)
      return true
    elseif canon == "RIGHT" and down then
      deckard.sampling_call("sampler_answer", 1)
      return true
    end
  end

  if canon == "LEFT" or canon == "RIGHT" then
    if not down then return true end
    local dir = canon == "RIGHT" and 1 or -1
    if st.shift() then
      local seq = S.tab_sequence(sm)
      local pos = 1
      for i, t in ipairs(seq) do
        if t == sm.tab then pos = i; break end
      end
      local to = seq[st.clamp(pos + dir, 1, #seq)]
      if to and to ~= sm.tab then
        deckard.sampling_tab(to)
        st.sampling_item = 1
        st.popup("SAMPLING", S.TABS[to] or "TAB")
      end
    else
      local _, idx, count = S.current(st, s)
      if count > 0 then
        st.sampling_item = st.clamp(idx + dir, 1, count)
      end
    end
    return true
  end

  return false
end

function S.pad(st, pad)
  local s = deckard.state()
  if not st.sampling_is_open(s) or st.overlay ~= nil or st.dup_active then
    return false
  end
  local sm = sm_of(s)
  if sm.sampler_ask then return true end

  if sm.tab == 1 and st.sampling_takes_pads then
    local idx = math.max(0, math.floor(((sm.take or sm.takes or 1) - 1) / 16)) * 16 + pad
    if idx <= (sm.takes or 0) then
      deckard.take(idx)
    end
    return true
  end

  if sm.tab == 3 and not is_layers(sm) then
    local smp = sm.sample
    if not smp then return true end
    local cur = current_slice(st, sm)
    local idx = slice_bank(cur) + pad
    local slices = smp.slices or {}
    if slices[idx] then
      st.sampling_slice = idx
      local from = slices[idx]
      local to = slices[idx + 1] or (smp.play and smp.play[2]) or smp.frames or from
      deckard.sampling_call("prehear", from, to)
    else
      local mode = sm.slice and sm.slice["Slice.Mode"] and sm.slice["Slice.Mode"].text or ""
      if mode == "Manual" and smp.playhead then
        deckard.sampling_call("catch_slice", 0)
      end
    end
    return true
  end

  return false
end

function S.encoder(st, steps)
  local s = deckard.state()
  if not st.sampling_is_open(s) or st.overlay ~= nil or st.dup_active or steps == 0 then
    return false
  end
  local sm = sm_of(s)
  if sm.sampler_ask then return true end

  local item = S.current(st, s)
  if not item then
    local seq = S.tab_sequence(sm)
    local pos = 1
    for i, t in ipairs(seq) do if t == sm.tab then pos = i; break end end
    local to = seq[st.clamp(pos + (steps > 0 and 1 or -1), 1, #seq)]
    if to then deckard.sampling_tab(to) end
    return true
  end

  if item.kind == "knob" then
    local to = step_knob_value(st, sm, item.knob, steps)
    if to ~= nil then
      deckard.sampling_knob(item.page or 1, item.knob_idx or 1, to)
    end
  elseif item.kind == "slice_focus" then
    local cur, n = current_slice(st, sm)
    if n > 0 and cur then
      local to = st.clamp(cur + steps, 1, n)
      if to ~= cur then
        st.sampling_slice = to
        local slices = sm.sample.slices
        deckard.sampling_call("prehear", slices[to], slices[to + 1] or (sm.sample.play and sm.sample.play[2]) or sm.sample.frames)
      end
    end
  elseif item.kind == "slice_edge" then
    local slices = sm.sample and sm.sample.slices
    local idx = item.slice
    if slices and slices[idx] then
      local shift = st.shift()
      local span = view_span(sm)
      local per = shift and math.max(1, math.floor(span / 512 + 0.5)) or math.max(1, math.floor(span / 64 + 0.5))
      local max_f = math.max(1, (sm.sample.frames or 1) - 1)
      local to = st.clamp(slices[idx] + steps * per, 0, max_f)
      if to ~= slices[idx] then
        deckard.sampling_call("move_slice", idx, to)
      end
    end
  elseif item.kind == "zone_ctl" then
    local zones = sm.sample and sm.sample.zones and #sm.sample.zones or 0
    if zones > 0 then
      local to = st.clamp((sm.sample.focus_zone or 1) + steps, 1, zones)
      if to ~= sm.sample.focus_zone then deckard.sampling_call("focus_zone", to) end
    end
  elseif item.kind == "take_ctl" then
    local takes = sm.takes or 0
    if takes > 0 then
      local to = st.clamp((sm.take or takes) + steps, 1, takes)
      if to ~= sm.take then deckard.take(to) end
    end
  elseif item.kind == "layer_focus" then
    local layers = sm.sample and sm.sample.layers and #sm.sample.layers or 0
    if layers > 0 then
      local to = st.clamp((sm.sample.layer or 1) + steps, 1, layers)
      if to ~= sm.sample.layer then deckard.sampling_call("focus_layer", to) end
    end
  elseif item.kind == "layer_level" then
    local layers = sm.sample and sm.sample.layers
    local cur = sm.sample and sm.sample.layer or 1
    local l = layers and layers[cur]
    if l then
      local step = st.shift() and 0.01 or 0.05
      local to = st.clamp(math.floor(((l.gain or 0) + steps * step) * 100 + 0.5) / 100, 0.0, 1.0)
      deckard.sampling_call("layer_level", to)
    end
  elseif item.kind == "record" or item.kind == "edit" or item.kind == "call" then
    -- Turning past action items continues smoothly across items? Or executes only on press!
    local _, idx, count = S.current(st, s)
    st.sampling_item = st.clamp(idx + (steps > 0 and 1 or -1), 1, count)
  end
  return true
end

function S.encoder_press(st)
  local s = deckard.state()
  if not st.sampling_is_open(s) or st.overlay ~= nil or st.dup_active then
    return false
  end
  local sm = sm_of(s)
  if sm.sampler_ask then
    deckard.sampling_call("sampler_answer", st.shift() and 0 or 1)
    return true
  end

  local item = S.current(st, s)
  if not item then return true end

  if item.kind == "record" or item.kind == "edit" or item.kind == "call" or (item.kind == "take_ctl" and item.action == "delete") then
    run_call(st, s, item)
    return true
  end

  if sm.tab == 1 then
    if item.kind == "take_ctl" and item.action == "pick" then
      st.sampling_takes_pads = not st.sampling_takes_pads
      st.popup("TAKES ON PADS", st.sampling_takes_pads and "ON" or "OFF")
    elseif st.shift() then
      deckard.record_sample(true)
    else
      deckard.record_sample(false)
    end
    return true
  end

  if sm.tab == 3 then
    if st.shift() then
      deckard.sampling_call("apply_slices")
      st.popup("SLICE", "APPLIED")
    else
      local cur, n = current_slice(st, sm)
      if n > 0 and cur then
        local slices = sm.sample.slices
        deckard.sampling_call("prehear", slices[cur], slices[cur + 1] or (sm.sample.play and sm.sample.play[2]) or sm.sample.frames)
      end
    end
    return true
  end

  if item.kind == "knob" and item.knob then
    local k = item.knob
    -- Toggle binary choices (0..1 step 1) on push, otherwise audition active sample range!
    if (k.min or 0) == 0 and (k.max or 0) == 1 and (k.step or 1) == 1 then
      deckard.sampling_knob(item.page or 1, item.knob_idx or 1, (k.value or 0) >= 0.5 and 0 or 1)
      return true
    end
  end

  local smp = sm.sample
  if smp and smp.play then
    deckard.sampling_call("prehear", smp.play[1] or 0, smp.play[2] or smp.frames or 0)
  end
  return true
end

function S.strip(st, s, kind, pos)
  if not st.sampling_is_open(s) or st.overlay ~= nil or st.dup_active then
    return false
  end
  local sm = sm_of(s)
  local smp = sm.sample
  if not smp or (smp.frames or 0) <= 0 or sm.sampler_ask then
    return true
  end

  if kind == "up" then
    st.sampling_strip_slice = nil
    return true
  end

  local v0 = (smp.view and smp.view[1]) or 0
  local v1 = (smp.view and smp.view[2]) or smp.frames
  if v1 <= v0 then v0, v1 = 0, smp.frames end

  -- SHIFT + Strip scrolls the zoomed window smoothly (or pans playhead).
  if st.shift() and kind == "move" then
    local w = v1 - v0
    if w < smp.frames then
      local a = st.clamp(pos * (smp.frames - w), 0, smp.frames - w)
      deckard.sampling_call("view", a, a + w)
    end
    return true
  end

  local item = S.current(st, s)
  local frame = math.floor(v0 + pos * (v1 - v0) + 0.5)

  if item and item.kind == "slice_edge" then
    local slices = smp.slices
    local idx = item.slice
    if slices and slices[idx] then
      local lo = (slices[idx - 1] and (slices[idx - 1] + 1)) or 0
      local hi = (slices[idx + 1] and (slices[idx + 1] - 1)) or math.max(0, smp.frames - 1)
      local clamped = st.clamp(frame, lo, math.max(lo, hi))
      deckard.sampling_call("move_slice", idx, clamped)
    end
    return true
  end

  if item and item.kind == "slice_focus" then
    local slices = smp.slices or {}
    if #slices > 0 then
      local idx = st.clamp(math.floor(pos * #slices) + 1, 1, #slices)
      if kind == "down" or idx ~= st.sampling_strip_slice then
        st.sampling_strip_slice = idx
        st.sampling_slice = idx
        deckard.sampling_call("prehear", slices[idx], slices[idx + 1] or (smp.play and smp.play[2]) or smp.frames)
      end
    end
    return true
  end

  if item and item.kind == "knob" and item.knob then
    local k = item.knob
    if is_frame_knob(k) then
      local clamped = st.clamp(frame, k.min or 0, k.max or math.max(0, smp.frames - 1))
      deckard.sampling_knob(item.page or 1, item.knob_idx or 1, clamped)
      return true
    elseif (k.max or 0) > (k.min or 0) then
      local raw = (k.min or 0) + pos * ((k.max or 1) - (k.min or 0))
      local step = k.step or 1
      local snapped = math.floor((raw - (k.min or 0)) / step + 0.5) * step + (k.min or 0)
      snapped = st.clamp(math.floor(snapped * 1000 + 0.5) / 1000, k.min or 0, k.max or 1)
      deckard.sampling_knob(item.page or 1, item.knob_idx or 1, snapped)
      return true
    end
  end

  if item and item.kind == "layer_level" then
    local val = math.floor(pos * 100 + 0.5) / 100
    deckard.sampling_call("layer_level", st.clamp(val, 0.0, 1.0))
    return true
  end

  -- Default when on non-numeric items: trim PLAY END cleanly or focus slice on SLICE tab!
  if sm.tab == 3 and smp.slices and #smp.slices > 0 then
    local idx = st.clamp(math.floor(pos * #smp.slices) + 1, 1, #smp.slices)
    if kind == "down" or idx ~= st.sampling_strip_slice then
      st.sampling_strip_slice = idx
      st.sampling_slice = idx
      deckard.sampling_call("prehear", smp.slices[idx], smp.slices[idx + 1] or (smp.play and smp.play[2]) or smp.frames)
    end
  end
  return true
end

function S.leds(st, s)
  if not st.sampling_is_open(s) or st.overlay ~= nil or st.dup_active then
    return false
  end
  local sm = sm_of(s)
  local _, idx, count = S.current(st, s)
  if st.shift() then
    local seq = S.tab_sequence(sm)
    local pos = 1
    for i, t in ipairs(seq) do if t == sm.tab then pos = i; break end end
    deckard.led("LEFT", pos > 1 and (st.held("LEFT") and "on" or "dim") or "off")
    deckard.led("RIGHT", pos < #seq and (st.held("RIGHT") and "on" or "dim") or "off")
  else
    deckard.led("LEFT", idx > 1 and (st.held("LEFT") and "on" or "dim") or "off")
    deckard.led("RIGHT", idx < count and (st.held("RIGHT") and "on" or "dim") or "off")
  end

  -- Touch Strip LEDs: show Play Range / Slice Range window or active parameter bar
  for i = 1, 25 do deckard.strip_led(i, "off") end
  local smp = sm.sample
  if smp and (smp.frames or 0) > 0 then
    local v0 = (smp.view and smp.view[1]) or 0
    local v1 = (smp.view and smp.view[2]) or smp.frames
    local span = math.max(1, v1 - v0)
    local item = S.current(st, s)

    local function seg_of(frame)
      return st.clamp(math.floor((frame - v0) / span * 24 + 0.5) + 1, 1, 25)
    end

    if sm.tab == 3 and smp.slices and #smp.slices > 0 and not is_layers(sm) then
      local cur = current_slice(st, sm) or 1
      local a = seg_of(smp.slices[cur] or 0)
      local b = seg_of(smp.slices[cur + 1] or (smp.play and smp.play[2]) or smp.frames)
      if b < a then b = a end
      for i = a, b do deckard.strip_led(i, "dim") end
      if item and item.kind == "slice_edge" then
        local epos = smp.slices[item.slice]
        if epos then deckard.strip_led(seg_of(epos), "on") end
      else
        deckard.strip_led(a, "on")
      end
    elseif item and item.kind == "knob" and item.knob and not is_frame_knob(item.knob) and (item.knob.max or 0) > (item.knob.min or 0) then
      local norm = st.clamp(((item.knob.value or 0) - item.knob.min) / (item.knob.max - item.knob.min), 0, 1)
      local p = st.clamp(math.floor(norm * 24 + 0.5) + 1, 1, 25)
      for i = 1, p do deckard.strip_led(i, i == p and "on" or "dim") end
    elseif smp.play then
      local a = seg_of(smp.play[1] or 0)
      local b = seg_of(smp.play[2] or smp.frames)
      if b < a then b = a end
      for i = a, b do deckard.strip_led(i, "dim") end
      if item and item.kind == "knob" and item.knob and is_frame_knob(item.knob) then
        deckard.strip_led(seg_of(item.knob.value or 0), "on")
      end
    end
  end

  -- Pad LEDs when SLICE or RECORD Takes owns the pads
  if sm.tab == 3 and not is_layers(sm) and smp then
    local slices = smp.slices or {}
    local cur = current_slice(st, sm)
    local bank = slice_bank(cur)
    local pal = smp.palette or WHITE
    for i = 1, 16 do
      local at = bank + i
      if slices[at] then
        local kept = false
        for _, k in ipairs(smp.kept or {}) do if k == at then kept = true; break end end
        if at == cur then
          deckard.pad_led(i, WHITE, "on")
        elseif kept then
          deckard.pad_led(i, CYAN, "on")
        else
          deckard.pad_led(i, pal, "dim")
        end
      else
        deckard.pad_led(i, "off")
      end
    end
  elseif sm.tab == 1 and st.sampling_takes_pads then
    local bank = math.max(0, math.floor(((sm.take or sm.takes or 1) - 1) / 16)) * 16
    local takes = sm.takes or 0
    for i = 1, 16 do
      local at = bank + i
      if at <= takes then
        deckard.pad_led(i, WHITE, at == sm.take and "on" or "dim")
      else
        deckard.pad_led(i, "off")
      end
    end
  end

  return true
end

function S.value_text(st, s, item)
  local sm = sm_of(s)
  if not item then return "--" end
  if item.kind == "knob" and item.knob then
    return item.knob.text or tostring(item.knob.value or "--")
  elseif item.kind == "slice_focus" then
    local cur, n = current_slice(st, sm)
    return n > 0 and cur and string.format("%d/%d", cur, n) or "NONE"
  elseif item.kind == "slice_edge" then
    local smp = sm.sample
    local f = smp and smp.slices and smp.slices[item.slice]
    if f and smp and (smp.rate or 0) > 0 then
      return string.format("%d (%.2fs)", f, f / smp.rate)
    end
    return f and tostring(f) or "--"
  elseif item.kind == "zone_ctl" then
    local z = sm.sample and sm.sample.focus_zone or 1
    local n = sm.sample and sm.sample.zones and #sm.sample.zones or 0
    return string.format("%d/%d", z, math.max(1, n))
  elseif item.kind == "take_ctl" then
    return string.format("%s/%d", sm.take and tostring(sm.take) or "-", sm.takes or 0)
  elseif item.kind == "layer_focus" then
    local l = sm.sample and sm.sample.layer or 1
    local n = sm.sample and sm.sample.layers and #sm.sample.layers or 0
    return string.format("%d/%d", l, math.max(1, n))
  elseif item.kind == "layer_level" then
    local layers = sm.sample and sm.sample.layers
    local l = layers and layers[sm.sample.layer or 1]
    return (l and l.level) or "--"
  elseif item.kind == "record" or item.kind == "edit" or item.kind == "call" then
    return "PUSH:DO"
  end
  return "--"
end

return S
