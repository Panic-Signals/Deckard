"use strict";
(function () {
// The host page names this panel's prefix before loading the script
// (window.JAM_PREFIX = "jam-"); unset, every lookup stays bare and the single
// page works untouched. Every DOM lookup goes through byId, so two panels on
// one page never share an id — and the wrapper keeps this script's own
// top-level bindings out of the shared global scope.
const PREFIX = window.JAM_PREFIX || "";
function byId(id) {
  return document.getElementById(PREFIX + id);
}

// The page carries no geometry: every rectangle, id and kind comes from
// /layout.json, and every colour comes from a light message already resolved
// server-side (see jam_server.rs). The dressing sizes come from the table's
// own `dressing` block too — the same numbers the on-screen painter uses —
// so the only numbers this file owns are the wire protocol's.
const KIND_LIGHTS = 2;

// The panel's dressing, in table units: meter bars and strip rows are built from the
// table's own rectangles plus its `dressing` sizes — identical to the on-screen
// painter's, because they are the same numbers, read from the same table.
// Caps whose face is a cut-out, and the four-way pad's recessed ones. A finish is
// not a rectangle and never becomes one.
const INVERTED = new Set([
  "BUTTON_STEP", "BUTTON_PAD_MODE", "BUTTON_MACRO", "BUTTON_LEVEL", "BUTTON_AUX", "BUTTON_CONTROL",
  "BUTTON_AUTO", "BUTTON_PERFORM", "BUTTON_NOTES", "BUTTON_LOCK", "BUTTON_TUNE", "BUTTON_SWING",
  "BUTTON_SHIFT",
]);
const RECESSED = /^BUTTON_DPAD_/;

const surface = byId("surface");
let layout = null;
let built = []; // { el, id, rect, kind } in table order, rects straight from the table
let bars = []; // { el, rect, segments: [el], light: id } — meter bars and strip rows
let pendingLights = null; // a frame that beats the table is retained, never dropped
const fingers = new Map(); // pointerId -> finger
let nextFinger = 0;
let socket = null;
let fails = 0; // consecutive closes without an open: the pairing hint's trigger
const JOIN_KEY = "deckard-jam-t"; // the tab's token: sessionStorage, never a cookie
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

function place(el, r, scale) {
  el.style.left = r.x * scale + "px";
  el.style.top = r.y * scale + "px";
  el.style.width = r.w * scale + "px";
  el.style.height = r.h * scale + "px";
}

function fitSurface() {
  // Same-size panels: the Jam frame carries a vertical match factor (the user
  // approved a small stretch over mismatched panels), and the stretch is always
  // on — never toggled by orientation. Rotation fires several resizes with
  // intermediate sizes, and a width-bound switch flips mid-flight and lands as
  // a discrete jump after the frame settles; a constant stretch keeps every
  // fit a pure scale on both panels. The fit accounts for it, so the stretched
  // surface still fills the frame exactly and never overflows it.
  const match = parseFloat(new URLSearchParams(location.search).get("vscale") || "1") || 1;
  const scale = match !== 1
    ? Math.min(window.innerWidth / layout.width, window.innerHeight / (layout.height * match))
    : Math.min(window.innerWidth / layout.width, window.innerHeight / layout.height);
  surface.style.width = layout.width * scale + "px";
  surface.style.height = layout.height * scale + "px";
  for (const b of built) {
    place(b.el, b.rect, scale);
  }
  for (const bar of bars) {
    place(bar.el, bar.rect, scale);
    bar.el.style.gap = layout.dressing.segGap * scale + "px";
  }
  fitLabels();
  // No vscale, no transform: an unstretched single page never moves.
  // Pointer mapping needs no change: tablePoint reads the transformed box.
  if (match !== 1) {
    surface.style.transform = "scaleY(" + match + ")";
    surface.style.transformOrigin = "center top";
  } else {
    surface.style.transform = "";
    surface.style.transformOrigin = "";
  }
}

// Every label the build leaves behind: shrink-to-fit after layout (and on every
// resize, via fitSurface), mirroring onscreen_jam_paint::label_font — the table's
// base size until the silkscreen is wider than the cap, then smaller to 55%.
// Fixed-size print (corners, shift functions) rides roomU: null.
const labels = []; // { span, baseU, roomU|null, floorPx|null, place|null }
function fitLabels() {
  if (layout === null) return;
  const u = surface.clientWidth / layout.width;
  if (!(u > 0)) return;
  for (const entry of labels) {
    const basePx = entry.baseU * u;
    let size = basePx;
    if (entry.roomU !== null) {
      size = basePx * Math.min(1, (entry.roomU * u) / entry.span.scrollWidth);
    }
    size = entry.floorPx === null ? Math.max(size, basePx * 0.55) : Math.max(entry.floorPx, size);
    entry.span.style.fontSize = size + "px";
    entry.sizePx = size;
    if (entry.place !== null) entry.place(size, u);
  }
}


function controlById(id) {
  return layout.controls.find((c) => c.id === id);
}

// One bar of `count` equal segments at `rect`, in table units.
function barAt(rect, count, light) {
  const el = document.createElement("div");
  el.className = "bar";
  const segments = [];
  for (let i = 0; i < count; i++) {
    const seg = document.createElement("div");
    seg.className = "seg";
    el.appendChild(seg);
    segments.push(seg);
  }
  el.style.width = rect.w + "px";
  surface.appendChild(el);
  bars.push({ el: el, rect: rect, segments: segments, light: light });
}

// The dressing the table's own rectangles place: the two level meters over the Mst/Grp
// pair, and each strip's row of segments to its right — sized by the table's `dressing`
// block, the same numbers the on-screen painter uses. The Jam reports no level for the
// meters (no LED name carries one), so they stay dark; a strip's row is lit from its own message.
function buildDressing() {
  const D = layout.dressing;
  const mst = controlById("BUTTON_MST");
  const grp = controlById("BUTTON_GRP");
  if (mst && grp) {
    const centre = (mst.rect.x + grp.rect.x + grp.rect.w) / 2;
    const half = (D.segW * 2 + D.meterGap) / 2;
    const top = mst.rect.y - D.meterFoot - D.meterH;
    for (const x of [centre - half, centre - half + D.segW + D.meterGap]) {
      barAt({ x: x, y: top, w: D.segW, h: D.meterH }, D.meterSegments, null);
    }
  }
  for (const c of layout.controls) {
    if (c.kind !== "strip") {
      continue;
    }
    barAt(
      { x: c.rect.x + c.rect.w + D.stripBarGap, y: c.rect.y, w: D.segW, h: c.rect.h },
      D.stripSegments,
      c.id,
    );
  }
}

function buildSurface(table) {
  layout = table;
  // The four-way pad's centre: the union of its keys, in table units — every nose
  // points here (see onscreen_jam_paint::dpad_frame).
  const dpadRects = table.controls.filter((c) => DPAD_AWAY[c.id] !== undefined).map((c) => c.rect);
  const pad = {
    x: (Math.min(...dpadRects.map((r) => r.x)) + Math.max(...dpadRects.map((r) => r.x + r.w))) / 2,
    y: (Math.min(...dpadRects.map((r) => r.y)) + Math.max(...dpadRects.map((r) => r.y + r.h))) / 2,
  };
  // One table unit, as a fraction of the surface's own width: the sheet's
  // borders, radii and type scale with the panel and never hard-code its size.
  surface.style.setProperty("--u", "calc(100cqw / " + table.width + ")");
  surface.style.setProperty("--rule-pitch", table.dressing.rulePitch);
  surface.style.setProperty("--rule-height", table.dressing.ruleHeight);
  for (const c of table.controls) {
    const el = document.createElement("div");
    el.className = "control kind-" + c.kind + " cap-" + c.cap;
    if (INVERTED.has(c.id)) {
      el.classList.add("face-inverted");
    } else if (RECESSED.test(c.id)) {
      el.classList.add("face-recessed");
    }
    el.dataset.id = c.id;
    // The encoder and the strips carry no silkscreen; every other label is the
    // table's.
    if (c.kind === "knob") {
      paintKnobFace(el, table.dressing.knob);
    } else if (DPAD_AWAY[c.id] !== undefined) {
      el.appendChild(dpadFace(c.rect, DPAD_AWAY[c.id], pad));
      const pill = dpadPill(c.rect, DPAD_AWAY[c.id]);
      el.appendChild(pill);
      dpadPills.set(c.id, pill);
    } else if (c.kind === "button" || c.kind === "pad") {
      // Step cells print their number in the corner, as the step block does; every
      // other label centres. Shift functions ride above the cap.
      if (c.kind === "pad" && c.label !== "") {
        const corner = document.createElement("span");
        corner.className = "corner";
        corner.textContent = c.label.toUpperCase();
        el.appendChild(corner);
        labels.push({ span: corner, baseU: c.rect.h * 0.34, roomU: null, floorPx: null, place: null });
      } else if (c.label !== "") {
        const label = document.createElement("span");
        label.className = "label";
        label.textContent = c.label.toUpperCase();
        el.appendChild(label);
        labels.push({ span: label, baseU: table.dressing.labelSize, roomU: c.rect.w - 2, floorPx: null, place: null });
      }
      if (c.sub !== undefined && c.sub !== "") {
        el.classList.add("has-sub");

        const sub = document.createElement("span");
        sub.className = "sub";
        sub.textContent = c.sub;
        el.appendChild(sub);
        labels.push({ span: sub, baseU: table.dressing.subSize, roomU: null, floorPx: null, place: null });
      }
    }
    surface.appendChild(el);
    built.push({ el: el, id: c.id, rect: c.rect, kind: c.kind });
  }
  buildDressing();
  fitSurface();
  window.addEventListener("resize", fitSurface);
}

// Pointer coordinates come back as table units — the space layout.json is in —
// so the server needs no pixel maths, and its own hit test decides the control.
function tablePoint(e) {
  const r = surface.getBoundingClientRect();
  return {
    x: (e.clientX - r.left) * (layout.width / r.width),
    y: (e.clientY - r.top) * (layout.height / r.height),
  };
}

function onDown(e) {
  e.preventDefault();
  // A finger that slides off its control still reports to it, and a second
  // finger is a second control: one finger per pointer id, captured by the panel.
  surface.setPointerCapture(e.pointerId);
  const finger = nextFinger++;
  fingers.set(e.pointerId, finger);
  const at = tablePoint(e);
  send({ type: "down", finger: finger, x: at.x, y: at.y });
}

function onMove(e) {
  if (!fingers.has(e.pointerId)) {
    return;
  }
  e.preventDefault();
  const at = tablePoint(e);
  send({ type: "move", finger: fingers.get(e.pointerId), x: at.x, y: at.y });
}

function onUp(e) {
  if (!fingers.has(e.pointerId)) {
    return;
  }
  send({ type: "up", finger: fingers.get(e.pointerId) });
  fingers.delete(e.pointerId);
}

// A touch that never lifts must not hold a modifier forever: a held SELECT
// silences every pad session-wide (the scripts' doing, by design), so a page
// the OS kills mid-touch — shade pull-down, backgrounded tab, reload — releases
// everything it still tracks on the way out. A reconnect is a new client with
// a fresh panel anyway, so nothing real is lost.
function releaseAllFingers() {
  for (const finger of fingers.values()) {
    send({ type: "up", finger: finger });
  }
  fingers.clear();
}
window.addEventListener("pagehide", releaseAllFingers);
document.addEventListener("visibilitychange", () => {
  if (document.visibilityState === "hidden") releaseAllFingers();
});

surface.addEventListener("pointerdown", onDown);
surface.addEventListener("pointermove", onMove);
surface.addEventListener("pointerup", onUp);
surface.addEventListener("pointercancel", onUp);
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

// Lights arrive resolved: a cap's [r, g, b, drive] sets the colour and the glow's
// strength, and a dark cap is simply absent. A strip's entry is eleven of those
// (or null), one per segment of its row. Nothing here decodes a byte.
function paintLights(lights) {
  for (const b of built) {
    const light = lights[b.id];
    const pill = dpadPills.get(b.id);
    if (pill !== undefined) {
      if (Array.isArray(light)) {
        pill.style.setProperty("--led-color", "rgb(" + light[0] + "," + light[1] + "," + light[2] + ")");
        pill.style.setProperty("--led-drive", String(light[3]));
        pill.classList.add("lit");
      } else {
        pill.classList.remove("lit");
      }
      b.el.classList.remove("lit");
      continue;
    }
    if (b.kind === "knob") {
      b.el.classList.remove("lit");
      continue;
    }
    if (b.kind === "strip" || !Array.isArray(light)) {
      b.el.style.background = "";
      b.el.classList.remove("lit");
      continue;
    }
    if (b.el.classList.contains("face-inverted") || b.el.classList.contains("face-recessed")) {
      b.el.style.setProperty("--led-color", "rgb(" + light[0] + "," + light[1] + "," + light[2] + ")");
      b.el.style.setProperty("--led-brightness", String(light[3]));
    } else {
      // lit_cap, exactly: the moulding mixed toward the LED's full hue by the
      // drive — never desaturated toward grey (see onscreen_jam_paint::lit_cap).
      const base = b.el.classList.contains("cap-rgb") ? [56, 55, 54] : [124, 119, 114];
      const hue = hueAtFull(light);
      const mixed = mix3(base, hue, light[3]);
      b.el.style.background = "rgb(" + mixed[0] + "," + mixed[1] + "," + mixed[2] + ")";
      b.el.style.setProperty("--led-color", "rgb(" + hue[0] + "," + hue[1] + "," + hue[2] + ")");
      b.el.style.setProperty("--led-brightness", String(light[3]));
    }
    b.el.classList.add("lit");
  }
  for (const bar of bars) {
    if (bar.light === null) {
      continue; // the meters have no light to show
    }
    const row = lights[bar.light];
    bar.segments.forEach((seg, i) => {
      const light = Array.isArray(row) ? row[i] : null;
      if (Array.isArray(light)) {
        seg.style.setProperty("--led-color", "rgb(" + light[0] + "," + light[1] + "," + light[2] + ")");
        seg.classList.add("lit");
      } else {
        seg.classList.remove("lit");
      }
    });
  }
}

function onWire(ev) {
  const view = new DataView(ev.data);
  const kind = view.getUint8(4);
  if (kind !== KIND_LIGHTS) {
    return;
  }
  const text = new TextDecoder().decode(ev.data.slice(5));
  if (layout === null) {
    pendingLights = text;
    return;
  }
  try {
    paintLights(JSON.parse(text));
  } catch {
    // guard: a frame the page cannot parse is dropped, never fatal — the socket must
    // survive one bad payload because the next frame repairs the picture.
  }
}

function openSocket() {
  const proto = location.protocol === "https:" ? "wss://" : "ws://";
  // Pairing rides the socket's own URL: the `t` the address bar carried, the tab's
  // memory, or the join screen's field. `null` means the join screen is showing.
  const url = urlToken();
  const token = joinToken();
  if (token === null) {
    showJoin("");
    return;
  }
  const wsPath = "/ws?t=" + encodeURIComponent(token);
  socket = new WebSocket(proto + location.host + wsPath);
  socket.binaryType = "arraybuffer";
  socket.onmessage = onWire;
  socket.onopen = () => {
    fails = 0;
    pendingCode = null;

    joining = false;
    setStatus("");
    hideJoin();
    keepToken(token);
  };
  socket.onclose = () => {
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
      if (url !== null) {
        setStatus("Can't reach the Jam: check the pairing token in the URL (?t=...).");
      } else {
        forgetToken();
        showJoin("That session ended \u2014 enter the laptop's current code.");
      }
    }
    window.setTimeout(openSocket, 1000);
  };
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

// The secret this attempt carries: the address bar first, then the tab's memory.
// `null` means the join screen is showing and no socket should open.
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
  byId("join-error").textContent = message;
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
// Fetch the table, build the panel and its dressing, open the socket, then paint:
// a frame that beats the table waits in pendingLights above.
fetch("/layout.json")
  .then((r) => r.json())
  .then((table) => {
    buildSurface(table);
    // No usable token anywhere: the join screen, not a socket that only fails.
    if (joinToken() === null) {
      showJoin("");
    } else {
      openSocket();
    }
    if (pendingLights !== null) {
      try {
        paintLights(JSON.parse(pendingLights));
      } catch {
        // guard: the same dropped frame as onWire: a retained payload is no more trusted
        // than a live one.
      }
      pendingLights = null;
    }
  });

// Which way each four-way key points, away from the pad's centre (see
// onscreen_jam_paint::dpad): the nose of every key aims here.
const DPAD_AWAY = { BUTTON_DPAD_UP: [0, -1], BUTTON_DPAD_DOWN: [0, 1], BUTTON_DPAD_LEFT: [-1, 0], BUTTON_DPAD_RIGHT: [1, 0] };
// The lit part of each four-way key: the only part that takes the LED.
const dpadPills = new Map();
// A four-way key's nose and neck as one SVG, in key-local percentages so it scales
// with the key; the nose tip (the pad's centre) may fall outside the key, hence the
// visible overflow. Fractions mirror onscreen_jam_paint::paint_dpad_key.
function dpadFace(rect, away, pad) {
  const NS = "http://www.w3.org/2000/svg";
  const [ax, ay] = away;
  const vertical = ay !== 0;
  const depth = vertical ? rect.h : rect.w;
  const across = vertical ? rect.w : rect.h;
  const cx = rect.w / 2;
  const cy = rect.h / 2;
  const ix = cx - (ax * depth) / 2;
  const iy = cy - (ay * depth) / 2;
  const sx = (-ay * across) / 2;
  const sy = (ax * across) / 2;
  const nx = ix + ax * 0.2532 * depth;
  const ny = iy + ay * 0.2532 * depth;
  const qx = pad.x - rect.x;
  const qy = pad.y - rect.y;
  const pct = (x, y) => (x / rect.w) * 100 + "," + (y / rect.h) * 100;
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("class", "dpad-face");
  svg.setAttribute("viewBox", "0 0 100 100");
  svg.setAttribute("preserveAspectRatio", "none");
  const shade = ax < 0 || ay < 0 ? "#131313" : "#393939"; // DPAD_NEAR / DPAD_FAR
  const poly = (points) => {
    const p = document.createElementNS(NS, "polygon");
    p.setAttribute("points", points);
    p.setAttribute("fill", shade);
    svg.appendChild(p);
  };
  poly(`${pct(ix - sx, iy - sy)} ${pct(ix + sx, iy + sy)} ${pct(nx + sx, ny + sy)} ${pct(nx - sx, ny - sy)}`);
  poly(`${pct(qx, qy)} ${pct(ix - sx, iy - sy)} ${pct(ix + sx, iy + sy)}`);
  return svg;
}
// The pill: a quarter of the key long, just past its middle (see paint_dpad_key).
function dpadPill(rect, away) {
  const [ax, ay] = away;
  const vertical = ay !== 0;
  const depth = vertical ? rect.h : rect.w;
  const atx = rect.w / 2 + ax * depth * -0.05;
  const aty = rect.h / 2 + ay * depth * -0.05;
  const len = 0.2912 * depth;
  const th = 0.0874 * depth;
  const pill = document.createElement("span");
  pill.className = "dpad-pill";
  pill.style.left = (atx / rect.w) * 100 + "%";
  pill.style.top = (aty / rect.h) * 100 + "%";
  pill.style.width = ((vertical ? th : len) / rect.w) * 100 + "%";
  pill.style.height = ((vertical ? len : th) / rect.h) * 100 + "%";
  return pill;
}
// The wheel's machined face: concentric black discs, the same part as the MK3 knob
// (see mk3.js paintKnobFace) — the shares ride the table's dressing.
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

// The LED's colour with its brightest channel full (see
// onscreen_jam_paint::hue_at_full): the byte names a hue, the drive carries the
// brightness, so scaling keeps brightness ordered by drive.
function hueAtFull(light) {
  const top = Math.max(light[0], light[1], light[2]);
  if (top === 0) return [0, 0, 0];
  const k = 255 / top;
  return [light[0], light[1], light[2]].map((c) => Math.min(255, Math.round(c * k)));
}
// Channel-wise linear mix, like the painter's mix.
function mix3(a, b, t) {
  return [0, 1, 2].map((i) => Math.round(a[i] + (b[i] - a[i]) * t));
}
})();
