-- Browse (BROWSE): the library. The products as tiles on the left screen, the chosen
-- product's name and the results on the right, what each knob chooses along the
-- bottom. See docs/controller-browse-page.md.
--
--   display 1 / 2     the previous / next content kind (Projects … One-shots)
--   display 3         LOCATE (Quick Browse): the search that found the focused sound's sample
--                     or preset, recalled, and that result focused
--   display 4         user content, or factory
--   display 5 / 6     the previous / next result, preheard (samples) or loaded
--   display 7         favourites only; SHIFT: the focused result a favourite (or not)
--   display 8         load the focused result; SHIFT: prehear on or off (samples)
--   SHIFT + 5 / 6     the previous / next plug-in slot (where an instrument loads)
--   knobs 1-8         vendor, product, bank, sub-bank, type, sub-type, third-level Type or Character,
--                     the focused result (SHIFT: twenty at a time); touching or
--                     turning Vendor or knobs 3–7 shows their available values over the
--                     right screen, the selected values filled
--   jog wheel         turns the bracketed knob's choice; pressed, loads the focused
--                     result (SHIFT: a favourite, or not)
--   jog wheel left / right
--                     bracket the previous / next knob that has something to choose
--   jog wheel up / down, LEFT / RIGHT
--                     the previous / next six products
--
-- The pads play as on every page. Vendor is available from Instruments through One-shots.

local widgets = require("lib.widgets")
local knobs = require("lib.knobs")
local wheel = require("lib.wheel")
local util = require("lib.util")

local browse = {}

local KINDS = { "PROJECTS", "GROUPS", "SOUNDS", "INSTRUMENTS", "EFFECTS", "LOOPS", "ONE-SHOTS" }
local PROJECTS, GROUPS, INSTRUMENTS, LOOPS, ONE_SHOTS = 1, 2, 4, 6, 7

-- The knob the jog wheel turns (bracketed): results to begin with, and kept between
-- visits.
local RESULTS = 8
local focus = RESULTS

-- Prehear: the focused result's sample or preview plays as it's scrolled onto.
local prehear = true

-- The products shown, six a page, while none is chosen: the first page's index (0..).
local PRODUCTS_SHOWN = 6
local product_page = 0

-- SHIFT + knob 8 / 4D wheel jumps one page of 7 results.
local JUMP = 7

-- The popup stays open while touched and lingers this long after release.
local POPUP_LINGER = 0.15
local popup

-- Show the knob's choice while the results for it are being fetched.
local preview

local function preview_for(b, n)
  if preview and (preview.revision ~= b.filter_revision or preview.kind ~= b.kind or preview.user ~= b.user) then
    preview = nil
  end
  if preview and (not n or n == preview.knob) then return preview end
end

local function choose_filter(b, n, choice, show_preview)
  preview = show_preview and { knob = n, choice = choice, revision = b.filter_revision, kind = b.kind, user = b.user } or nil
  local value = choice > 0 and choice or nil
  if n == 1 then deckard.browse_vendor(value)
  elseif n == 2 then deckard.browse_product(value)
  elseif n <= 4 then deckard.browse_bank(n - 2, value)
  else deckard.browse_attribute(n - 4, value) end
end

local function linger_popup(released)
  popup.released = released
  popup.expires_at = deckard.now() + POPUP_LINGER
  deckard.redraw_until(popup.expires_at + 0.03)
end

local function show_popup(b, n)
  local held = deckard.held("CAP_" .. n)
  -- The encoder can report the end of a turn after the cap release. Keep its deadline.
  if not held and popup and popup.knob == n and popup.kind == b.kind and popup.user == b.user
    and popup.released and deckard.now() < popup.expires_at then return end
  popup = { knob = n, kind = b.kind, user = b.user, rack_import_failure = b.rack_import_failure }
  -- A turn may arrive without a cap touch, for example on a virtual controller.
  if not held then linger_popup(false) end
end

local function lib(s)
  return s.browser_window
end

local function is_sample(b)
  return b.kind == LOOPS or b.kind == ONE_SHOTS
end

local function can_prehear(b)
  return prehear and b.kind ~= PROJECTS and b.result_count > 0
end

-- How many choices knob `n` has.
local function choices(b, n)
  if n == 1 and b.kind >= INSTRUMENTS then return b.vendors end
  if n >= 3 and n <= 4 then return b.banks[n - 2] end
  if n >= 5 and n <= 7 then return b.attributes[n - 4] end
end

local function shown_choice(b, n)
  local edit = preview_for(b, n)
  if edit then return edit.choice end
  if n == 2 then return b.product or 0 end
  return choices(b, n).chosen or 0
end

local function count(b, n)
  if n == 2 then return #b.products end
  if n == RESULTS then return b.result_count end
  local list = choices(b, n)
  return list and #list.values or 0
end

local function can_show_popup(b, n)
  return count(b, n) > 0 and not deckard.held("CAP_8")
end

local function popup_knob(n)
  return n == 1 or (n >= 3 and n <= 7)
end

local function can_open_popup(b, n)
  -- Keep the active gesture visible through its own filter query.
  return can_show_popup(b, n) and (not b.busy or preview_for(b) ~= nil)
end

local function focused(b)
  return count(b, focus) > 0 and focus or RESULTS
end

local function pages(b)
  return math.max(1, (#b.products + PRODUCTS_SHOWN - 1) // PRODUCTS_SHOWN)
end

-- The page of products that shows the chosen one (else the page scrolled to).
local function shown_page(b)
  local product = shown_choice(b, 2)
  if product > 0 then return (product - 1) // PRODUCTS_SHOWN end
  return math.min(product_page, pages(b) - 1)
end

-- The previous (-1) or next six products: the page scrolled while none is chosen,
-- else the chosen one moved by six (back past the first: all of them).
local function page_products(b, dir, show_preview)
  if b.busy then return end
  local product = show_preview and shown_choice(b, 2) or (b.product or 0)
  if product == 0 then
    product_page = util.clamp(shown_page(b) + dir, 0, pages(b) - 1)
    return
  end
  local p = util.clamp(product + dir * PRODUCTS_SHOWN, 0, #b.products)
  if p ~= product then choose_filter(b, 2, p, show_preview) end
end

-- Knob `n`'s choice `steps` on.
local function step(b, n, steps, show_preview)
  if b.busy and n ~= RESULTS then return end
  if n == 2 then
    if deckard.held("SHIFT") then
      page_products(b, steps, show_preview)
      return
    end
    local product = show_preview and shown_choice(b, n) or (b.product or 0)
    local p = product
    if p == 0 then
      -- (From all, turning on chooses the first product shown.)
      if #b.products == 0 then return end
      if steps < 0 then
        choose_filter(b, n, 0, show_preview)
        return
      end
      if steps == 0 then return end
      p = math.min(#b.products, shown_page(b) * PRODUCTS_SHOWN + 1)
    else
      p = util.clamp(p + steps, 0, #b.products)
    end
    if p ~= product then choose_filter(b, n, p, show_preview) end
  elseif popup_knob(n) then
    local a = choices(b, n)
    if not a or #a.values == 0 then return end
    local chosen = show_preview and shown_choice(b, n) or (a.chosen or 0)
    local c = util.clamp(chosen + steps, 0, #a.values)
    if c ~= chosen or (c == 0 and steps < 0) then
      choose_filter(b, n, c, show_preview)
    end
  elseif n == RESULTS then
    if b.result_count == 0 then return end
    local by = deckard.held("SHIFT") and JUMP or 1
    local to = util.clamp(b.focus + steps * by, 1, b.result_count)
    if to ~= b.focus then deckard.browse_focus(to - b.focus) end
    if (to ~= b.focus or b.result_count == 1) and can_prehear(b) then deckard.browse_prehear() end
  end
end

-- The next knob left (-1) or right (1) of the bracketed one that has choices; results
-- always have.
local function next_focus(b, dir)
  local current = focused(b)
  local n = current + dir
  while n >= 1 and n < RESULTS and count(b, n) == 0 do n = n + dir end
  if n < 1 then return current end
  return math.min(n, RESULTS)
end

-- The display buttons' state: what each would do now.
local function buttons(s, shift)
  local b = lib(s)
  local n = b.result_count
  if shift then
    local c = s.control
    local group = b.kind == GROUPS
    return {
      [3] = group and { text = "+ ROUTING", selected = b.routing } or nil,
      -- (When not browsing Groups, USER is shown, but does nothing: its light is off.)
      [4] = group and { text = "+ PATTERNS", selected = b.patterns } or { text = "USER", selected = b.user, inert = true },
      [5] = {
        arrows = true,
        action = "plug-in slot",
        text = c.slot and c.slot:upper() or "",
        left = c.slots > 0 and (c.slot_index or 1) > 1,
        right = c.slot_index ~= nil and c.slot_index < c.slots,
      },
      [7] = { text = "SET", star = true, inert = n == 0 },
      [8] = b.kind ~= PROJECTS and { text = "PREHEAR", selected = prehear } or nil,
    }
  end
  return {
    [1] = { arrows = true, action = "category", text = KINDS[b.kind], left = b.kind > 1, right = b.kind < #KINDS },
    [3] = { text = "LOCATE" },
    [4] = { text = "USER", selected = b.user },
    [5] = { text = "PREVIOUS", disabled = n == 0 or b.focus <= 1 },
    [6] = { text = "NEXT", disabled = n == 0 or b.focus >= n },
    [7] = { star = true, selected = b.favorites },
    [8] = { text = "LOAD", disabled = n == 0 },
  }
end

-- Focus the result `by` on, then prehear it (samples) or load it.
local function step_and_load(b, by)
  deckard.browse_focus(by)
  if is_sample(b) and can_prehear(b) then deckard.browse_prehear() else deckard.browse_load() end
end

function browse.button(name, down)
  local cap = tonumber(name:match("^CAP_(%d)$"))
  if not down then
    if popup and popup.knob == cap then linger_popup(true) end
    return
  end
  local s = deckard.state()
  local b = lib(s)
  if cap == RESULTS then
    popup = nil
  elseif cap and popup_knob(cap) then
    if can_open_popup(b, cap) then show_popup(b, cap) else popup = nil end
  end
  local shift = deckard.held("SHIFT")
  local n = tonumber(name:match("^SCREEN_(%d)$"))
  if n then
    local spec = buttons(s, shift)
    if not shift and n <= 2 then
      local to = b.kind + (n == 1 and -1 or 1)
      if to >= 1 and to <= #KINDS then
        popup = nil
        preview = nil
        -- (FILE ▸ PROJECTS turned USER on for your own; the other kinds start with all.)
        if b.kind == PROJECTS and b.user then deckard.browse_user(false) end
        deckard.browse_kind(to)
      end
    elseif not shift and n == 4 then
      popup = nil
      preview = nil
      deckard.browse_user(not b.user)
    elseif b.busy then
      return true
    elseif shift then
      if n == 3 and b.kind == GROUPS then
        deckard.browse_routing(not b.routing)
      elseif n == 4 and b.kind == GROUPS then
        deckard.browse_patterns(not b.patterns)
      elseif n == 5 or n == 6 then
        local arrows = spec[5]
        if (n == 5 and arrows.left) or (n == 6 and arrows.right) then deckard.slot(n == 5 and -1 or 1) end
      elseif n == 7 and b.result_count > 0 then
        deckard.browse_set_favorite()
      elseif n == 8 and spec[8] then
        prehear = not prehear
      end
    elseif n == 5 and not spec[5].disabled then
      step_and_load(b, -1)
    elseif n == 6 and not spec[6].disabled then
      step_and_load(b, 1)
    elseif n == 3 then
      preview = nil
      deckard.browse_locate()
    elseif n == 7 then
      preview = nil
      deckard.browse_favorites()
    elseif n == 8 and b.result_count > 0 then
      deckard.browse_load()
    end
    return true
  end
  if name == "WHEEL" then
    if b.result_count > 0 then
      if shift then deckard.browse_set_favorite() else deckard.browse_load() end
    end
  elseif name == "WHEEL_LEFT" then
    focus = next_focus(b, -1)
  elseif name == "WHEEL_RIGHT" then
    focus = next_focus(b, 1)
  elseif name == "WHEEL_UP" or name == "LEFT" then
    page_products(b, -1)
  elseif name == "WHEEL_DOWN" or name == "RIGHT" then
    page_products(b, 1)
  else
    return
  end
  return true
end

function browse.knob(n, amount)
  local b = lib(deckard.state())
  if amount ~= 0 and popup_knob(n) and can_open_popup(b, n) then show_popup(b, n) end
  if b.busy and n ~= RESULTS then return true end
  local steps = knobs.gather(n, amount)
  if steps ~= 0 then
    if n == RESULTS then focus, popup = RESULTS, nil end
    step(b, n, steps, true)
  end
  return true
end

function browse.leave()
  preview = nil
  popup = nil
end

function browse.wheel(steps)
  -- (TEMPO, SWING and VOLUME keep the wheel.)
  if wheel.mode then return end
  if steps ~= 0 then popup = nil end
  local b = lib(deckard.state())
  step(b, focused(b), steps)
  return true
end

-- A display button's light: off when it does nothing, lit when chosen or held.
local function button_led(i, spec)
  local name = "SCREEN_" .. i
  if not spec or spec.disabled or spec.inert then
    deckard.led(name, "off")
  elseif spec.selected or deckard.held(name) then
    deckard.led(name, "on")
  else
    deckard.led(name, "dim")
  end
end

function browse.leds()
  local s = deckard.state()
  local b = lib(s)
  local spec = buttons(s, deckard.held("SHIFT"))
  for i = 1, 8 do
    local own = spec[i]
    if spec[i - 1] and spec[i - 1].arrows then
      own = spec[i - 1].right and {} or nil
    elseif own and own.arrows then
      own = own.left and {} or nil
    end
    button_led(i, own)
  end
  deckard.led("BROWSE", "on")
  -- (ERASE would delete user content: not yet.)
  if b.user and not deckard.held("SHIFT") then deckard.led("ERASE", deckard.held("ERASE") and "on" or "dim") end
  local first, last = shown_page(b) == 0, shown_page(b) >= pages(b) - 1
  local product = shown_choice(b, 2)
  local up = product > 0 or not first
  local down = #b.products > 0 and product ~= #b.products and (product > 0 or not last)
  deckard.led("LEFT", up and "dim" or "off")
  deckard.led("RIGHT", down and "dim" or "off")
  if up then deckard.led("WHEEL_UP", 16) end
  if down then deckard.led("WHEEL_DOWN", 16) end
  if next_focus(b, -1) ~= focus then deckard.led("WHEEL_LEFT", 16) end
  if focus < RESULTS then deckard.led("WHEEL_RIGHT", 16) end
end

-- The theme's style `name`, in another colour or size.
local function style(theme, name, colour, size)
  local st = {}
  for k, v in pairs(theme.styles.default) do st[k] = v end
  for k, v in pairs(theme.styles[name] or {}) do st[k] = v end
  if colour then st.color = colour end
  if size then st.size = size end
  return st
end

-- The products, three to a row, two rows: the chosen one filled.
local TILE_X, TILE_Y, TILE_W, TILE_H, TILE_GAP, ROW_GAP = 20, 41, 135, 90, 17, 6
local function products(screen, theme, b)
  local first = shown_page(b) * PRODUCTS_SHOWN
  local product = shown_choice(b, 2)
  for i = 1, PRODUCTS_SHOWN do
    local p = first + i
    local name = b.products[p]
    if not name then break end
    local x = TILE_X + (i - 1) % 3 * (TILE_W + TILE_GAP)
    local y = TILE_Y + (i - 1) // 3 * (TILE_H + ROW_GAP)
    local chosen = p == product
    if chosen then
      screen:rect(x, y, TILE_W + 1, TILE_H, "text")
      screen:rect(x + 1, y + 1, TILE_W - 1, 66, "on_colour")
    else
      screen:frame(x, y, TILE_W + 1, TILE_H, "browse_tile")
    end
    screen:image(x + 1, y + 1, TILE_W - 1, 66, "artwork:" .. name:lower(), true)
    screen:label(x + 6, y + 67, TILE_W - 12, 22, name, style(theme, "default", chosen and "on_colour" or "text"), "left")
  end
  -- The scrollbar, with more than a page of products.
  if #b.products > PRODUCTS_SHOWN then
    local h = 191
    local n = pages(b)
    screen:rect(475, 36 + h * shown_page(b) // n, 5, math.max(4, h // n), "text")
  end
end

-- The chosen product's name, and the results: seven rows, the focused one filled.
local ROW_X, ROW_Y, ROW_W, ROW_H, ROW_STEP = 721, 44, 231, 21, 26
local function results(screen, theme, b)
  local product = b.product and b.products[b.product]
  if b.rack_import_failure then
    screen:label(488, 105, 224, 22, "Direct Rack import unavailable", style(theme, "default", nil, 12))
    screen:label(488, 129, 224, 22, "Reaktor: File > Open", style(theme, "default"))
  elseif product then
    if not screen:image(480, 36, 240, 196, "artwork:" .. product:lower(), false) then
      screen:label(500, 36, 200, 196, product, style(theme, "browse_logo"))
    end
  end
  local n = b.result_count
  local top = b.first_result
  for row, r in ipairs(b.results) do
    local i = top + row - 1
    local y = ROW_Y + (row - 1) * ROW_STEP
    local focused = i == b.focus
    if focused then screen:focused_result(r.name) end
    screen:rect(ROW_X, y, ROW_W - 5, ROW_H, focused and "text" or "browse_row", theme.corner)
    local text = focused and "on_colour" or "text"
    local w = ROW_W - 5 - 14 - (r.favorite and 18 or 0)
    screen:label(ROW_X + 9, y, w, ROW_H, r.name, style(theme, "default", text), "left")
    if r.favorite then widgets.star(screen, ROW_X + ROW_W - 5 - 13, y + ROW_H / 2, 6, text) end
  end
  if n > #b.results then
    local h = 177
    screen:rect(955, ROW_Y + h * (top - 1) // n, 5, math.max(4, h * #b.results // n), "text")
  end
end

-- What a knob reads with none of its values chosen.
local function all_caption(b, n)
  if n == 1 then return "All Vendors" end
  if n == 3 then return "All Banks" end
  if n == 4 then return "All Sub-banks" end
  if n == 5 then return "All Types" end
  if n == 6 then return "All Sub-Types" end
  if b.kind >= 4 then return "All Characters" end
  return "All Sub-Sub-Types"
end

-- Under each knob, what it has chosen: the bracketed one's framed.
local function params(screen, theme, b)
  local bracket = focused(b)
  for n = 1, 8 do
    local text, colour = "", (n % 4 == 0) and "browse_param_all" or "browse_param_none"
    if n == 2 and #b.products > 0 then
      local product = shown_choice(b, n)
      text = b.products[product] or "All Products"
      colour = product > 0 and "text" or "browse_param_all"
    elseif (n == 1 and b.kind >= INSTRUMENTS) or (n >= 3 and n <= 7 and count(b, n) > 0) then
      local chosen = shown_choice(b, n)
      text = choices(b, n).values[chosen] or all_caption(b, n)
      colour = chosen > 0 and "text" or "browse_param_all"
    elseif n == RESULTS then
      local r = b.result_count
      if r == 0 and b.busy then
        text = "Loading…"
      elseif b.favorites then
        text = r == 0 and "No ★" or r .. " ★"
      else
        text = r == 0 and "No Results" or (r == 1 and "1 Result" or r .. " Results")
      end
      colour = "text"
    end
    local x = (n - 1) * 120
    if n == bracket then
      colour = "text"
      -- Brackets: [ … ].
      screen:rect(x + 3, 240, 1, 26, "browse_bracket")
      screen:rect(x + 3, 240, 3, 1, "browse_bracket")
      screen:rect(x + 3, 265, 3, 1, "browse_bracket")
      screen:rect(x + 116, 240, 1, 26, "browse_bracket")
      screen:rect(x + 114, 240, 3, 1, "browse_bracket")
      screen:rect(x + 114, 265, 3, 1, "browse_bracket")
    end
    screen:label(x + 6, 234, 108, 38, text, style(theme, "default", colour))
  end
end

-- The knob whose values the overlay shows: Vendor and 3–7 while touched or just turned, with
-- values to choose, and knob 8 not touched (touching it closes the overlay); else none.
local function overlay_shown(b)
  if not popup then return end
  local n = popup.knob
  -- A new rejection takes priority over an older popup. A fresh touch can open it again.
  if popup.kind ~= b.kind or popup.user ~= b.user or not can_show_popup(b, n)
    or (b.rack_import_failure and popup.rack_import_failure ~= b.rack_import_failure) then
    popup = nil
    return
  end
  if deckard.held("CAP_" .. n) or (popup.expires_at and deckard.now() < popup.expires_at) then
    return n
  end
  popup = nil
end

-- The tag browser (docs/controller-browse-page.md section 9) over the right screen's
-- logo and results: the attribute's name, then its values as tags flowing in rows, the
-- selected values filled, scrolled to keep them in view where possible.
local OV_X, OV_Y, OV_W, OV_H, OV_PAD = 480, 36, 480, 196, 12
local TAG_H, TAG_STEP, TAG_PAD, TAG_GAP, TAG_ROWS, TAG_TOP = 20, 25, 8, 6, 6, 26
local function overlay(screen, theme, b, n)
  local a = choices(b, n)
  local values, chosen = a.values, shown_choice(b, n)
  local edit = preview_for(b, n)
  local selection = edit and { chosen } or a.selected
  screen:rect(OV_X, OV_Y, OV_W, OV_H, "background")
  screen:triangle(OV_X + OV_PAD, OV_Y + 9, 6, 8, "right", "weak")
  screen:label(OV_X + OV_PAD + 11, OV_Y + 4, 300, 18, all_caption(b, n):sub(5):upper(),
    style(theme, "param_name"), "left", "center")
  -- Lay the tags out in rows, each as wide as its text.
  local st = style(theme, "default", nil, 13)
  local right = OV_X + OV_W - OV_PAD - 8
  local tags, x, row = {}, OV_X + OV_PAD, 0
  for i, v in ipairs(values) do
    local w = math.min(screen:text_width(v, st) + 2 * TAG_PAD, right - OV_X - OV_PAD)
    if x > OV_X + OV_PAD and x + w > right then x, row = OV_X + OV_PAD, row + 1 end
    tags[i] = { x = x, w = w, row = row }
    x = x + w + TAG_GAP
  end
  local rows = row + 1
  local selected, first, last = {}, rows, -1
  for _, i in ipairs(selection) do
    local tag = tags[i]
    if tag then
      selected[i] = true
      first, last = math.min(first, tag.row), math.max(last, tag.row)
    end
  end
  local chosen_row = tags[chosen] and tags[chosen].row or 0
  local top = util.clamp(chosen_row - TAG_ROWS // 2, 0, math.max(0, rows - TAG_ROWS))
  if first <= last and last - first < TAG_ROWS then
    top = util.clamp(top, math.max(0, last - TAG_ROWS + 1), first)
  end
  for i, t in ipairs(tags) do
    if t.row >= top and t.row < top + TAG_ROWS then
      local y = OV_Y + TAG_TOP + (t.row - top) * TAG_STEP
      local on = selected[i]
      screen:rect(t.x, y, t.w, TAG_H, on and "text" or "browse_tile", theme.corner)
      st.color = on and "on_colour" or "text"
      screen:label(t.x + TAG_PAD, y, t.w - 2 * TAG_PAD, TAG_H, values[i], st, "left", "center")
    end
  end
  if rows > TAG_ROWS then
    local h = TAG_ROWS * TAG_STEP
    screen:rect(955, OV_Y + TAG_TOP + h * top // rows, 5, math.max(4, h * TAG_ROWS // rows), "text")
  end
end

function browse.draw(screen, theme)
  local s = deckard.state()
  local b = lib(s)
  local shift = deckard.held("SHIFT")
  widgets.buttons(screen, theme, buttons(s, shift))
  if b.busy and not shift then screen:display_button(8, "LOAD", true) end
  products(screen, theme, b)
  local n = overlay_shown(b)
  if n then overlay(screen, theme, b, n) else results(screen, theme, b) end
  params(screen, theme, b)
end

return browse
