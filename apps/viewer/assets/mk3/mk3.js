"use strict";
(function () {
// The host page names this panel's prefix before loading the script
// (window.MK3_PREFIX = "mk3-"); unset, every lookup stays bare and the single
// page works untouched. Every DOM lookup goes through byId, so two panels on
// one page never share an id — and the wrapper keeps this script's own
// top-level bindings out of the shared global scope.
const PREFIX = window.MK3_PREFIX || "";
function byId(id) {
  return document.getElementById(PREFIX + id);
}

// The page carries no geometry and no style: every rectangle, id, kind and
// finish comes from /layout.json, and every colour comes from a light message. The
// only numbers this file owns are the wire protocol's (see mk3_server.rs): screens
// arrive as [u32 LE count][u8 kind][PNG], lights as [u32 LE count][u8 kind][JSON].
const KIND_SCREEN = 1;
const KIND_LIGHTS = 2;
const KIND_DISPLAY = 3;

const surface = byId("surface");
let layout = null;
// What each element last painted, by element: a repeated lights frame rewrites
// nothing, so button updates never storm the trail's animation frames. The key
// carries the fit generation, so a resize still repaints the same colours once
// (rounding and glow are scale-bound).
let lastPaint = new Map(); // el -> paint key
let fitGen = 0; // bumped by every fitSurface.
let built = []; // { el, rect, id } in table order, rects straight from the table
let screens = []; // { canvas, ctx }, one canvas per screen control
const stripSegs = []; // { el, id } for the strip's 25 LEDs: "strip:01".."strip:25"
let lastScreenCount = null;
// A frame that arrives before the table exists is retained, never dropped.
// The socket opens after the build below, so these only fill if that order
// ever changes; either way the newest message per kind wins by arrival, and
// the count decides whether it still needs paint.
let pendingScreen = null;
let pendingLights = null;
const fingers = new Map(); // pointerId -> finger, one finger per pointer
const touchEls = new Map(); // pointerId -> element: the press look follows fingers, not frames
let nextFinger = 0;
let socket = null;
let fails = 0; // consecutive closes without an open: the pairing hint's trigger.
const JOIN_KEY = "deckard-mk3-t"; // the tab's token: sessionStorage, never a cookie
let joining = false; // a join attempt is in flight: its close is an answer, not a drop
let rememberedDead = false; // the tab's token failed thrice: stop offering it
let pendingCode = null; // the field's code, consumed by one join attempt

function setStatus(text) {
  byId("status").textContent = text;
}
function send(msg) {
  if (socket !== null && socket.readyState === WebSocket.OPEN) {
    socket.send(JSON.stringify(msg));
  }
}

const access = new window.ControllerAccess(surface, "MK3", (type, finger, at) => {
  if (finger === null) finger = nextFinger++;
  send({ type, finger, ...at });
  return finger;
}, (id, steps) => send({ type: "turn", id, steps }));

// Size the surface and every control from the table: the scale derives from
// the viewport against the table's own width and height.
function fitSurface() {
  // The visual viewport, not the layout one: iOS keeps a pinch-zoom across reloads, and the
  // panel must fit what is actually visible rather than draw off the edge of it.
  const view = window.visualViewport;
  const viewWidth = view ? view.width : window.innerWidth;
  const viewHeight = view ? view.height : window.innerHeight;
  const scale = Math.min(viewWidth / layout.width, viewHeight / layout.height);
  fitGen++;
  surface.style.width = layout.width * scale + "px";
  surface.style.height = layout.height * scale + "px";
  for (const b of built) {
    b.el.style.left = b.rect.x * scale + "px";
    b.el.style.top = b.rect.y * scale + "px";
    b.el.style.width = b.rect.w * scale + "px";
    b.el.style.height = b.rect.h * scale + "px";
    // The trail paints from these, never the layout: reading clientWidth inside
    // the animation frame forced a synchronous reflow on every frame.
    b.w = b.rect.w * scale;
    b.h = b.rect.h * scale;
  }
  fitLabels();
}

// Every label the build leaves behind: shrink-to-fit after layout (and on every
// resize, via fitSurface), mirroring fitted() — the table's base size until the word
// is wider than the cap, then smaller to a 5px floor. Second functions ride under
// the main label at 62%.
const labels = []; // { span, el, baseU, roomU|null, floorPx|null, of|null, place|null, sizePx }
function fitLabels() {
  if (layout === null) return;
  const u = surface.clientWidth / layout.width;
  if (!(u > 0)) return;
  for (const entry of labels) {
    if (entry.of !== null) continue;
    const basePx = entry.baseU * u;
    let size = basePx;
    if (entry.roomU !== null) {
      size = basePx * Math.min(1, (entry.roomU * u) / entry.span.scrollWidth);
    }
    size = entry.floorPx === null ? Math.max(size, basePx * 0.55) : Math.max(entry.floorPx, size);
    entry.span.style.fontSize = size + "px";
    entry.sizePx = size;
  }
  for (const entry of labels) {
    if (entry.of === null) continue;
    const size = entry.of.sizePx * 0.62;
    entry.span.style.fontSize = size + "px";
    entry.sizePx = size;
    if (entry.place !== null) entry.place(size, u);
  }
}


function buildSurface(table) {
  layout = table;
  // The painter's style travels with the table: finishes resolve here with the
  // matte rgb cap as fallback, so an unknown kind never regains a glossy gradient.
  const style = table.style;
  const segments = style.strip.segments;
  for (const c of table.controls) {
    const el = document.createElement("div");
    // The material comes from the table's finish for this cap: silicon buttons and
    // dark rgb caps (pads, display and group buttons) paint like the fork's
    // `.jam-btn` / `.btn-rgb`, and `.lit` mixes in the LED colour (see mk3.css).
    // A bare control (the wheel's press and directions) paints no cap at all.
    const finish = c.cap === "bare" ? "bare" : (style.finishes[c.cap] ? c.cap : "rgb");
    el.className = "control kind-" + c.kind + " cap-" + finish;
    if (c.kind === "knob" || c.kind === "jog") {
      paintKnobFace(el, style.knob);
      // Endless encoders turn by dragging: the server's Panel accumulates the drag
      // into steps, so the page only reports the contact like every other press.
      trackPress(el);
    }
    if (c.kind === "screen") {
      const canvas = document.createElement("canvas");
      el.appendChild(canvas);
      screens.push({ canvas: canvas, ctx: canvas.getContext("2d") });
    } else if (c.kind === "strip") {
      // A machined slot, as the hardware has one: the bar, a recess set into it,
      // and the two end caps that close it (see the Strip arm). The 25 LED dots
      // live in the row above it, centred per pitch like the painter's — not inside
      // the bar, and never the fork's 21-dot decoration.
      const recess = document.createElement("div");
      recess.className = "mk3-recess";
      el.appendChild(recess);
      for (const side of ["left", "right"]) {
        const cap = document.createElement("div");
        cap.className = "mk3-endcap " + side;
        el.appendChild(cap);
      }
      // The strip is a touch control on the hardware: a finger on the bar reports
      // like a press, and the server's Panel turns the slide into Touch events.
      trackPress(el);

      // A pitch-wide dot: the painter's radius is a fifth of the pitch, so the
      // diameter is two fifths of one segment's share of the strip.
      const dotW = c.rect.w / segments * 0.4;
      for (let i = 0; i < segments; i++) {
        const seg = document.createElement("span");
        seg.className = "mk3-seg";
        const cx = c.rect.x + c.rect.w * (i + 0.5) / segments;
        seg.style.left = ((cx - dotW / 2) / table.width * 100) + "%";
        seg.style.width = (dotW / table.width * 100) + "%";
        seg.style.top = ((style.strip.dots_y - dotW / 2) / table.height * 100) + "%";
        seg.style.height = (dotW / table.height * 100) + "%";
        surface.appendChild(seg);
        stripSegs.push({ el: seg, id: "strip:" + String(i + 1).padStart(2, "0") });
      }
    } else if (c.kind === "button" || c.kind === "pad") {
      // Pads print number and function in the top-left corner, as NI sets them;
      // buttons set the label top-left with the second function under it.
      if (c.kind === "pad") {
        if (c.label !== "") {
          const corner = document.createElement("span");
          corner.className = "corner";
          corner.textContent = c.label;
          el.appendChild(corner);
          labels.push({ span: corner, el: el, baseU: c.rect.h * 0.095, roomU: c.rect.w * 0.92, floorPx: 5, of: null, place: null });
        }
      } else {
        let main = null;
        if (c.label !== "") {
          const label = document.createElement("span");
          label.className = "label";
          label.textContent = c.label.toUpperCase();
          el.appendChild(label);
          // The small mark NI prints left of the transport's word (the panel draws it from the
          // same table entry). A pseudo-element, so it scales with the label's fitted size and
          // counts toward the width that shrink-to-fit measures.
          if (c.glyph) {
            label.dataset.glyph = c.glyph;
            el.classList.add("has-glyph");
          }
          main = { span: label, el: el, baseU: table.style.labelSize, roomU: c.rect.w * 0.92, floorPx: 5, of: null, place: null };
          labels.push(main);
        }
        if (main !== null && c.sub !== undefined && c.sub !== "") {
          const sub = document.createElement("span");
          sub.className = "sub";
          sub.textContent = c.sub.toUpperCase();
          el.appendChild(sub);
          labels.push({ span: sub, el: el, baseU: null, roomU: null, floorPx: null, of: main, place: () => {
            sub.style.top = (0.10 * el.clientHeight + main.sizePx * 0.92) + "px";
          } });
        }
      }
      trackPress(el);
    }
    el.dataset.id = c.id;
    access.add(el, c);
    surface.appendChild(el);
    built.push({ el: el, rect: c.rect, id: c.id });
  }
  paintWheelDots(table);
  fitSurface();
  window.addEventListener("resize", fitSurface);
}

// One finger per element: down reports the control, moves track it, up releases it.
// Knobs, the jog and the strip share it with pads and buttons — the server tells
// a drag from a tap by the control's kind, so the page needs no per-kind math.
function trackPress(el) {
  el.addEventListener("pointerdown", onDown);
  el.addEventListener("pointermove", onMove);
  el.addEventListener("pointerup", onUp);
  el.addEventListener("pointercancel", onUp);
}

// Pointer coordinates are converted into the surface's own space — the same
// space as layout.json — so the server needs no pixel math.
function sendContact(type, finger, e) {
  const r = surface.getBoundingClientRect();
  const msg = {
    type: type,
    finger: finger,
    x: (e.clientX - r.left) * (layout.width / r.width),
    y: (e.clientY - r.top) * (layout.height / r.height),
  };
  if (e.pressure > 0) {
    msg.p = e.pressure;
  }
  send(msg);
  access.pointer(touchEls.get(e.pointerId), msg);
}

function onDown(e) {
  e.preventDefault();
  // A finger that slides off its control still reports to it, and a second
  // finger is a second control: one finger per pointer id.
  e.currentTarget.setPointerCapture(e.pointerId);
  const finger = nextFinger++;
  fingers.set(e.pointerId, finger);
  // A bare cap answers the tap the same way a lit one does: the press look is local,
  // instant, and gone on lift — the scripts' LEDs still own the light.
  touchEls.set(e.pointerId, e.currentTarget);
  e.currentTarget.classList.add("touched");
  sendContact("down", finger, e);
}

function onMove(e) {
  if (!fingers.has(e.pointerId)) {
    return;
  }
  e.preventDefault();
  sendContact("move", fingers.get(e.pointerId), e);
}

function onUp(e) {
  if (!fingers.has(e.pointerId)) {
    return;
  }
  send({ type: "up", finger: fingers.get(e.pointerId) });
  fingers.delete(e.pointerId);
  const el = touchEls.get(e.pointerId);
  touchEls.delete(e.pointerId);
  // Another finger may still hold the same control: only the last lift clears it.
  if (el !== undefined && ![...touchEls.values()].includes(el)) {
    el.classList.remove("touched");
    access.pointer(el);
  }
}

// A touch that never lifts must not hold a modifier forever: a held SELECT
// silences every pad session-wide (the scripts' doing, by design), so a page
// the OS kills mid-touch — shade pull-down, backgrounded tab, reload — releases
// everything it still tracks on the way out. A reconnect is a new client with
// a fresh panel anyway, so nothing real is lost.
function releaseAllFingers() {
  access.release();
  for (const finger of fingers.values()) {
    send({ type: "up", finger: finger });
  }
  fingers.clear();
  for (const el of new Set(touchEls.values())) {
    el.classList.remove("touched");
    access.pointer(el);
  }
  touchEls.clear();
}
window.addEventListener("pagehide", releaseAllFingers);
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "hidden") releaseAllFingers();
});

// The PNG holds both screens side by side; each canvas takes the half that
// matches its table order. The count gate keeps repeats off the canvas.
let screenDecoding = false; // an Image is working: arrivals wait as the pending one
let screenPending = null; // the newest payload still owed a decode
let screenReady = null; // decoded { img, half, h } awaiting its animation frame
let screenQueued = false; // a paint rAF is already asked for
// Screens arrive faster than they decode while the panel scrolls: the server
// sends every new counter and the loop broadcasts each, so a scroll burst is a
// stack of PNGs every one of which used to decode and paint in turn — and the
// jog's animation frames starved behind them. One decode in flight, always of
// the newest frame; the paint lands at most once per animation frame, and the
// backing store only reallocates when its size moved.
function paintScreen(payload) {
  if (screenDecoding) {
    screenPending = payload;
    return;
  }
  screenDecoding = true;
  decodeScreen(payload);
}
function decodeScreen(payload) {
  const url = URL.createObjectURL(new Blob([payload], { type: "image/png" }));
  const img = new Image();
  img.onload = () => {
    URL.revokeObjectURL(url);
    if (screenPending !== null) {
      // Superseded mid-decode: never painted, straight on to the newest.
      const next = screenPending;
      screenPending = null;
      decodeScreen(next);
      return;
    }
    screenDecoding = false;
    screenReady = { img: img, half: img.naturalWidth / 2, h: img.naturalHeight };
    if (!screenQueued) {
      screenQueued = true;
      requestAnimationFrame(paintReadyScreen);
    }
  };
  img.onerror = () => {
    // A corrupt frame frees the decoder instead of freezing the screen: the
    // newest good frame still paints, stale or owed.
    URL.revokeObjectURL(url);
    if (screenPending !== null) {
      const next = screenPending;
      screenPending = null;
      decodeScreen(next);
      return;
    }
    screenDecoding = false;
  };
  img.src = url;
}
function paintReadyScreen() {
  screenQueued = false;
  const ready = screenReady;
  screenReady = null;
  if (ready === null) return;
  screens.forEach((s, i) => {
    if (s.canvas.width !== ready.half) s.canvas.width = ready.half;
    if (s.canvas.height !== ready.h) s.canvas.height = ready.h;
    s.ctx.drawImage(ready.img, i * ready.half, 0, ready.half, ready.h, 0, 0, ready.half, ready.h);
  });
}

// Colours arrive per control id and land in `--led-color`, which the `.lit`
// rules mix into the cap like the fork does; an unlit control drops the class
// and keeps its dark sheet style so it stays tappable. The flash is resolved
// server-side: no animation here.
function paintLights(colours) {
  access.lights(colours);
  // One layout read per frame, never per control: the scale used to come out of
  // paintLight, which measured the surface for every element it touched.
  const scale = surface.clientWidth / layout.width;
  for (const b of built) {
    paintLight(b.el, colours[b.id], scale, fitGen);
  }
  for (const s of stripSegs) {
    paintLight(s.el, colours[s.id], scale, fitGen);
  }
  // The wheel's four directions are the ring's own detent dots, lit by the wheel's
  // LEDs like the strip's row (see paintWheelDots).
  for (const d of wheelDots) {
    paintLight(d.el, colours[d.id], scale, fitGen);
  }
}

// One LED as paint, mirroring paint_cap: two materials, two ways of taking the
// light. Unlit the base is the cap's dark end; lit the LED owns it — a pad or
// group cap IS the colour, a silicon cap mixes it at a fifth of the level — with
// the glow and the inset top lip, and the legend inked by the same state.
function luminance(rgb) {
  return (0.299 * rgb[0] + 0.587 * rgb[1] + 0.114 * rgb[2]) / 255;
}
function mix3(a, b, t) {
  return [Math.round(a[0] + (b[0] - a[0]) * t), Math.round(a[1] + (b[1] - a[1]) * t), Math.round(a[2] + (b[2] - a[2]) * t)];
}
function css(rgb, alpha) {
  return alpha === undefined
    ? "rgb(" + rgb[0] + "," + rgb[1] + "," + rgb[2] + ")"
    : "rgba(" + rgb[0] + "," + rgb[1] + "," + rgb[2] + "," + alpha.toFixed(3) + ")";
}
function paintLight(el, rgb, scale, gen) {
  const style = layout.style;
  // No cap to paint: the wheel's press and directions are touch targets (their
  // LEDs live on the detent dots), and screens paint through their canvases.
  // No cap to paint: the wheel's press and directions are touch targets (their
  // LEDs live on the detent dots), screens paint through their canvases, and
  // knobs, the jog and the slot own their own paint (faces, trail, recess).
  if (el.classList.contains("cap-bare") || el.classList.contains("kind-screen")
      || el.classList.contains("kind-knob") || el.classList.contains("kind-jog")
      || el.classList.contains("kind-strip")) {
    if (lastPaint.get(el) === gen) return;
    lastPaint.set(el, gen);
    el.classList.remove("lit");
    return;
  }
  // A repeated frame rewrites nothing: the generation rides in the key so a
  // resize still repaints the same colours once (rounding and glow scale).
  const key = (Array.isArray(rgb) ? rgb.join(",") : "off") + "@" + gen;
  if (lastPaint.get(el) === key) return;
  lastPaint.set(el, key);
  if (el.classList.contains("mk3-jdot") || el.classList.contains("mk3-seg")) {
    paintDot(el, rgb, style, scale);
    return;
  }
  const silicon = !el.classList.contains("cap-rgb");
  const finish = silicon ? style.finishes.silicon : style.finishes.rgb;
  const rounding = (finish.rounding * scale).toFixed(1) + "px";
  if (!Array.isArray(rgb)) {
    el.style.background = css(finish.base);
    el.style.color = silicon ? css(style.ink.silk_dim) : (luminance(finish.base) > 0.55 ? css(style.ink.print) : css(style.ink.bright));
    el.style.boxShadow = "inset 0 1px 0 rgba(255,255,255," + (finish.hi.unlit / 255).toFixed(3) + "), 0 2px 0 rgba(0,0,0,0.43)";
    el.style.borderRadius = rounding;
    el.classList.remove("lit");
    return;
  }
  const level = luminance(rgb);
  let base, ink;
  if (silicon) {
    // A backlit legend: dim grey with nothing behind it, brighter as the LED
    // rises. The level is the colour here — a silicon LED is the single white
    // channel, so luminance is its level, read from the colour, not the byte.
    base = mix3(finish.base, rgb, 0.20 * level);
    ink = mix3(style.ink.silk_dim, style.ink.white, Math.sqrt(Math.min(1, level)));
  } else {
    base = rgb;
    ink = luminance(base) > 0.55 ? style.ink.print : style.ink.bright;
  }
  el.style.background = css(base);
  el.style.color = css(ink);
  el.style.boxShadow =
    "inset 0 1px 0 rgba(255,255,255," + (finish.hi.lit / 255).toFixed(3) + "), " +
    "0 2px 0 rgba(0,0,0,0.43), " +
    "0 0 " + Math.max(3, finish.glow.expand * scale * 2).toFixed(1) + "px " + css(rgb, finish.glow.alpha);
  el.style.borderRadius = rounding;
  el.classList.add("lit");
}
// One LED in a row, mirroring led_dot: a lit dot carries its glow, unlit it sits
// in the moulding rather than as a hole. The jog's detent dots keep a moulding
// grey of their own, bright enough to read at a glance — the strip's near-black
// would swallow them on the wheel.
function paintDot(el, rgb, style, scale) {
  if (!Array.isArray(rgb)) {
    const off = el.classList.contains("mk3-jdot") ? style.wheel.dot_off : style.strip.dot_off;
    el.style.background = css(off);
    el.style.boxShadow = "none";
    el.classList.remove("lit");
    return;
  }
  el.style.background = css(rgb);
  const glow = style.strip.glow;
  el.style.boxShadow = "0 0 " + Math.max(2, glow.expand * scale * 2).toFixed(1) + "px " + css(rgb, glow.alpha);
  el.classList.add("lit");
}


// A knob's face, from the table's shares: concentric black discs, unmarked — an
// endless encoder has no twelve o'clock to show, so the fork's tick stays off.
// The gradient stops are shares of the radius, like paint_knob's circles.
function paintKnobFace(el, knob) {
  const rgb = (c) => "rgb(" + c[0] + "," + c[1] + "," + c[2] + ")";
  const edge = knob.face * 100;
  const metal = knob.face * knob.inner * 100;
  const light = knob.face * knob.centre * 100;
  el.style.background = "radial-gradient(circle, " +
    rgb(knob.disc.light) + " 0 " + light + "%, " +
    rgb(knob.disc.metal) + " " + light + "% " + metal + "%, " +
    rgb(knob.disc.edge) + " " + metal + "% " + edge + "%, " +
    rgb(knob.disc.wall) + " " + edge + "% 100%)";
}

// The wheel's four detent dots, positioned from the table: on the ring at its
// compass points, at the strip's own dot size — one family, like led_dot paints.
// They light with the wheel-button LEDs (see paintLight); unlit they sit in the
// moulding, never as holes. The app's order: top, left, right, bottom are UP,
// LEFT, RIGHT, DOWN (see the jog_dots zip), so the dots register under those ids.
const wheelDots = []; // { el, id } for the wheel's four direction LEDs
function paintWheelDots(table) {
  const jog = table.controls.find((c) => c.id === "jog");
  if (!jog) return;
  const wheel = table.style.wheel;
  const cx = (jog.rect.x + jog.rect.w / 2) / table.width * 100;
  const cy = (jog.rect.y + jog.rect.h / 2) / table.height * 100;
  const rx = jog.rect.w / 2 * wheel.ring / table.width * 100;
  const ry = jog.rect.h / 2 * wheel.ring / table.height * 100;
  const dots = document.querySelectorAll(".mk3-jdot");
  const at = [[0, -1], [-1, 0], [1, 0], [0, 1]];
  dots.forEach((dot, i) => {
    if (i >= at.length) return;
    dot.style.left = (cx + at[i][0] * rx) + "%";
    dot.style.top = (cy + at[i][1] * ry) + "%";
    dot.style.width = wheel.dot_w_pct + "%";
    dot.style.height = wheel.dot_h_pct + "%";
    paintLight(dot, undefined, surface.clientWidth / layout.width, fitGen);
    wheelDots.push({ el: dot, id: ["BUTTON_WHEEL_UP", "BUTTON_WHEEL_LEFT", "BUTTON_WHEEL_RIGHT", "BUTTON_WHEEL_DOWN"][i] });
  });
}

// The trail's length in degrees for a light moving at `speed` deg/s: the glow's
// persistence, mirroring turn_trail — a flick and a nudge tell themselves apart.
function turnTrail(speed, trail) {
  return Math.min(Math.max(Math.abs(speed) * trail.persistence, trail.min_deg), trail.max_deg);
}

// The turn lights still showing, painted onto the rims: id to {dir, phase, speed,
// age_ms}, fading by age like paint_turn. One rAF while anything shows; dots are
// pooled spans per control, positioned in pixels every frame so a resize never
// strands them.
let turnAnim = null; // { receivedAt } while the loop runs
let activeTurns = {}; // id -> { dir, phase, speed, age_ms, receivedAt }
function paintTurns(turns) {
  const now = performance.now();
  for (const id in turns) {
    activeTurns[id] = { dir: turns[id].dir, phase: turns[id].phase, speed: turns[id].speed, age_ms: turns[id].age_ms, receivedAt: now };
  }
  if (turnAnim === null) {
    turnAnim = { receivedAt: now };
    requestAnimationFrame(paintTrail);
  }
}
function paintTrail(now) {
  const trail = layout.style.trail;
  const ink = "rgb(" + layout.style.ink.turn.join(",") + ")";
  let showing = false;
  for (const b of built) {
    const t = activeTurns[b.id];
    if (!t) continue;
    const age = t.age_ms + (now - t.receivedAt);
    const fade = 1 - age / trail.show_ms;
    if (fade <= 0) {
      delete activeTurns[b.id];
      hideTurnDots(b);
      continue;
    }
    showing = true;
    paintTurnDots(b, t, fade, trail, ink);
  }
  turnAnim = showing ? { receivedAt: now } : null;
  if (showing) requestAnimationFrame(paintTrail);
}
function turnLayer(b) {
  if (!b.turnLayer) {
    const layer = document.createElement("div");
    layer.className = "turn-layer";
    b.el.appendChild(layer);
    b.turnLayer = layer;
    b.turnDots = [];
    for (let i = 0; i < 26; i++) {
      const dot = document.createElement("span");
      dot.className = "turn-dot";
      layer.appendChild(dot);
      b.turnDots.push(dot);
    }
  }
  return b.turnDots;
}
function hideTurnDots(b) {
  if (!b.turnDots) return;
  for (const dot of b.turnDots) dot.style.display = "none";
}
function paintTurnDots(b, t, fade, trail, ink) {
  const dots = turnLayer(b);
  // Cached by fitSurface: measuring here forced a synchronous reflow on every
  // animation frame, and every lights frame's style writes made each one dear.
  const w = b.w;
  const h = b.h;
  if (w === 0 || h === 0) return;
  // On the control's own rim, inside its silhouette — the rim the wheel's four
  // direction LEDs own stays clear on the jog, like paint_turn's rim.
  const rim = (b.id === "jog" ? layout.style.wheel.rim : layout.style.knob.rim) * Math.min(w, h) / 2;
  const cx = w / 2;
  const cy = h / 2;
  const dot = Math.max(rim * trail.dot_of_radius, 1);
  const at = (angle) => {
    const a = angle * Math.PI / 180;
    return [cx + Math.sin(a) * rim, cy - Math.cos(a) * rim];
  };
  const len = turnTrail(t.speed, trail);
  const count = Math.min(Math.max(Math.round(len * trail.dots_per_degree), trail.dots_min), trail.dots_max);
  // The head first, with its glow, then the trail behind it, each dot dimmer.
  const [hx, hy] = at(t.phase);
  showDot(dots[0], hx, hy, dot * trail.head_glow, ink, trail.head_alpha * fade);
  showDot(dots[1], hx, hy, dot, ink, fade);
  let n = 2;
  for (let k = 1; k <= count && n < dots.length; k++) {
    const behind = k / count;
    const lit = Math.pow(1 - behind, trail.decay) * fade;
    if (lit <= trail.cutoff) continue;
    const [x, y] = at(t.phase - t.dir * len * behind);
    showDot(dots[n++], x, y, dot * 0.85, ink, lit);
  }
  for (let i = n; i < dots.length; i++) dots[i].style.display = "none";
}
function showDot(dot, x, y, r, ink, alpha) {
  dot.style.display = "block";
  dot.style.left = (x - r) + "px";
  dot.style.top = (y - r) + "px";
  dot.style.width = r * 2 + "px";
  dot.style.height = r * 2 + "px";
  dot.style.background = ink;
  dot.style.opacity = alpha.toFixed(3);
}
function onWire(ev) {
  const view = new DataView(ev.data);
  const count = view.getUint32(0, true);
  const kind = view.getUint8(4);
  const payload = ev.data.slice(5);
  if (kind === KIND_SCREEN) {
    if (layout === null) {
      pendingScreen = { count: count, payload: payload };
      return;
    }
    if (count !== lastScreenCount) {
      lastScreenCount = count;
      paintScreen(payload);
    }
  } else if (kind === KIND_DISPLAY) {
    try {
      access.display(JSON.parse(new TextDecoder().decode(payload)));
    } catch {
      // A malformed frame leaves the last readable display in place.
    }
  } else if (kind === KIND_LIGHTS) {
    const text = new TextDecoder().decode(payload);
    if (layout === null) {
      pendingLights = text;
      return;
    }
    try {
      const msg = JSON.parse(text);
      // Turns ride the lights frame: the rims paint from the same gesture — but a
      // turn-only frame carries no lights, and painting it as one would unlight
      // every cap (a missing LED reads as a dark one).
      if (msg.turns !== undefined) paintTurns(msg.turns);
      if (msg.turns === undefined || Object.keys(msg).some((k) => k !== "turns")) paintLights(msg);
    } catch {
    }
  }
}

function openSocket() {
  const proto = location.protocol === "https:" ? "wss://" : "ws://";
  // Pairing rides the socket's own URL: the `t` the address bar carried, the tab's
  // memory, or the join screen's field. `null` means the join screen is showing.
  const url = urlToken();
  const token = joinToken();
  if (token === null) {
    // Keep whatever the join screen already says: a retry must not wipe the reason it appeared.
    showJoin(null);
    return;
  }
  const wsPath = "/ws?t=" + encodeURIComponent(token);
  socket = new WebSocket(proto + location.host + wsPath);
  socket.binaryType = "arraybuffer";
  socket.onmessage = onWire;
  socket.onopen = () => {
    access.connection(true);
    fails = 0;
    pendingCode = null;
    joining = false;
    setStatus("");
    hideJoin();
    keepToken(token);
  };
  socket.onclose = () => {
    releaseAllFingers();
    access.connection(false);
    // A refused join is an answer: say so and wait for the next tap, never hammer.
    if (joining) {
      joining = false;
      pendingCode = null;
      showJoin("That code didn't work \u2014 check the laptop and try again.");
      return;
    }
    fails += 1;
    // A refused token and a restart look the same here (both just close the
    // socket). With a URL token the hint names it; without one the remembered
    // token died or the view stopped, so the join screen replaces the hint.
    if (fails >= 3) {
      // A token from the address bar that fails thrice is stale: a saved home-screen icon,
      // or a restart, always leaves one behind. Drop it and ask for the laptop's current
      // code — telling someone to edit a URL on a tablet is a dead end.
      if (url !== null) {
        const clean = new URL(location.href);
        clean.searchParams.delete("t");
        history.replaceState(null, "", clean);
      }
      forgetToken();
      showJoin("That session ended \u2014 enter the laptop's current code.");
      return;
    }
    window.setTimeout(openSocket, 1000);
  };
}

// The secret this attempt carries: the address bar first, then the join field,
// then the tab's memory. `null` means the join screen is showing.
function urlToken() {
  const t = new URLSearchParams(location.search).get("t");
  return t === null || t === "" ? null : t;
}
function joinToken() {
  const url = urlToken();
  if (url !== null) return url;
  if (pendingCode !== null) return pendingCode;
  return recallToken();
}
// The tab's memory: sessionStorage keeps the code for the session, and a tab whose
// storage throws (blocked cookies) simply joins by URL or by typing, every time.
function recallToken() {
  if (rememberedDead) return null;
  try {
    const remembered = sessionStorage.getItem(JOIN_KEY);
    return remembered === null || remembered === "" ? null : remembered;
  } catch {
    return null;
  }
}
function keepToken(token) {
  try {
    sessionStorage.setItem(JOIN_KEY, token);
  } catch {
    // guard: a tab that forgets still plays — the URL carries the token instead.
  }
}
function forgetToken() {
  rememberedDead = true;
  try {
    sessionStorage.removeItem(JOIN_KEY);
  } catch {
    // guard: nothing to forget is already forgotten.
  }
}

// The join screen: the address the tablet reached, a field for the laptop's code,
// one button. Shown instead of the fail-loop hint whenever no usable token exists.
function typedCode() {
  const field = byId("join-code");
  if (field === null) return null;
  const typed = field.value.replace(/\s+/g, "");
  return typed === "" ? null : typed;
}
function showJoin(message) {
  byId("join-host").textContent = location.host;
  if (message !== null) byId("join-error").textContent = message;
  byId("join").hidden = false;
}
function hideJoin() {
  byId("join").hidden = true;
}
byId("join-form").addEventListener("submit", (e) => {
  e.preventDefault();
  const typed = typedCode();
  if (typed === null) return;
  pendingCode = typed;
  joining = true;
  showJoin("Joining\u2026");
  openSocket();
});

surface.addEventListener(
  "wheel",
  (e) => {
    e.preventDefault();
    const steps = Math.sign(e.deltaY);
    if (steps !== 0) {
      send({ type: "wheel", steps: steps });
    }
  },
  { passive: false },
);

// The panel's faces arrive from the binary: wait for them (or a short timeout,
// so a missing font never blocks the surface) before building, so first paint
// already sets the painter's type. The logo face then swaps the wordmark from
// the fallback cut-mark to the film's own letterforms — lowercase "deckard",
// exactly the string the painter draws in the logo family.
function fontsSettled() {
  let wait = null;
  try {
    wait = Promise.all([
      document.fonts.load('700 16px "deckard-mk3"'),
      document.fonts.load('20px "deckard-logo"'),
    ]);
  } catch {
    wait = Promise.resolve();
  }
  const timeout = new Promise((done) => setTimeout(done, 1500));
  return Promise.race([wait, timeout]);
}
function useLogoFont() {
  let ok = false;
  try {
    ok = document.fonts.check('20px "deckard-logo"');
  } catch {
    ok = false;
  }
  if (!ok) return;
  const logo = byId("deckard-logo");
  logo.textContent = "deckard";
  logo.classList.add("logo-font");
}
// Fetch the table, build the surface, open the socket, then paint: a frame
// that beats the table waits in pendingScreen/pendingLights above.
Promise.all([fetch("/layout.json").then((r) => r.json()), fontsSettled()]).then(([table]) => {
    useLogoFont();
    buildSurface(table);
    // No usable token anywhere: the join screen, not a socket that only fails.
    if (joinToken() === null) {
      showJoin("");
    } else {
      openSocket();
    }
    if (pendingScreen !== null) {
      lastScreenCount = pendingScreen.count;
      paintScreen(pendingScreen.payload);
      pendingScreen = null;
    }
    if (pendingLights !== null) {
      try {
        paintLights(JSON.parse(pendingLights));
      } catch {
      }
      pendingLights = null;
    }
  });
})();
