"use strict";

// The page carries no geometry: every rectangle, id and kind comes from
// /layout.json, and every colour comes from a light message already resolved
// server-side (see jam_server.rs). The only numbers this file owns are the wire
// protocol's and the panel's own dressing measurements.
//
// Wire, app -> page: [u32 LE seq][u8 kind][JSON lights]. The Jam has one frame
// kind (lights); a cap is [r, g, b, drive] and a strip is eleven of those or
// null. Wire, page -> app: JSON down/move/up/wheel in table coordinates.
const KIND_LIGHTS = 2;

// The panel's dressing, in table units — the same measurements the on-screen
// painter uses, and no control rects: the meter bars and the strip rows are
// built from the table's own rectangles below.
const METER_SEGMENTS = 11;
const STRIP_SEGMENTS = 11;
const SEG_W = 2.2;
const METER_HEIGHT = 73;
const METER_GAP = 19;
const METER_FOOT = 9;
const STRIP_BAR_GAP = 2;
// Caps whose face is a cut-out, and the four-way pad's recessed ones. A finish is
// not a rectangle and never becomes one.
const INVERTED = new Set([
  "BUTTON_STEP", "BUTTON_PAD_MODE", "BUTTON_MACRO", "BUTTON_LEVEL", "BUTTON_AUX", "BUTTON_CONTROL",
  "BUTTON_AUTO", "BUTTON_PERFORM", "BUTTON_NOTES", "BUTTON_LOCK", "BUTTON_TUNE", "BUTTON_SWING",
  "BUTTON_SHIFT",
]);
const RECESSED = /^BUTTON_DPAD_/;

const surface = document.getElementById("surface");
let layout = null;
let built = []; // { el, id, rect, kind } in table order, rects straight from the table
let bars = []; // { el, rect, segments: [el], light: id } — meter bars and strip rows
let pendingLights = null; // a frame that beats the table is retained, never dropped
const fingers = new Map(); // pointerId -> finger
let nextFinger = 0;
let socket = null;
let fails = 0; // consecutive closes without an open: the pairing hint's trigger

function setStatus(text) {
  document.getElementById("status").textContent = text;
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

// Size the panel from the table: the scale derives from the viewport against the
// table's own width and height, so the page never assumes the panel's size.
function fitSurface() {
  const scale = Math.min(window.innerWidth / layout.width, window.innerHeight / layout.height);
  surface.style.width = layout.width * scale + "px";
  surface.style.height = layout.height * scale + "px";
  for (const b of built) {
    place(b.el, b.rect, scale);
  }
  for (const bar of bars) {
    place(bar.el, bar.rect, scale);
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

// The dressing the table does not name, derived from its own rectangles: the two
// level meters over the Mst/Grp pair, and each strip's row of segments to its
// right. The Jam reports no level for the meters (no LED name carries one), so
// they stay dark; a strip's row is lit from its own light message.
function buildDressing() {
  const mst = controlById("BUTTON_MST");
  const grp = controlById("BUTTON_GRP");
  if (mst && grp) {
    const centre = (mst.rect.x + grp.rect.x + grp.rect.w) / 2;
    const half = (SEG_W * 2 + METER_GAP) / 2;
    const top = mst.rect.y - METER_FOOT - METER_HEIGHT;
    for (const x of [centre - half, centre - half + SEG_W + METER_GAP]) {
      barAt({ x: x, y: top, w: SEG_W, h: METER_HEIGHT }, METER_SEGMENTS, null);
    }
  }
  for (const c of layout.controls) {
    if (c.kind !== "strip") {
      continue;
    }
    barAt(
      { x: c.rect.x + c.rect.w + STRIP_BAR_GAP, y: c.rect.y, w: SEG_W, h: c.rect.h },
      STRIP_SEGMENTS,
      c.id,
    );
  }
}

function buildSurface(table) {
  layout = table;
  // One table unit, as a fraction of the surface's own width: the sheet's
  // borders, radii and type scale with the panel and never hard-code its size.
  surface.style.setProperty("--u", "calc(100cqw / " + table.width + ")");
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
    if (c.label) {
      el.textContent = c.label.toUpperCase();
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
    if (b.kind === "strip" || !Array.isArray(light)) {
      b.el.classList.remove("lit");
      continue;
    }
    b.el.style.setProperty("--led-color", "rgb(" + light[0] + "," + light[1] + "," + light[2] + ")");
    b.el.style.setProperty("--led-brightness", String(light[3]));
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
  // Pairing rides the socket's own URL: the `t` the status bar's URL carried.
  // Nothing else sends it back — the table fetch below stays bare.
  const token = new URLSearchParams(location.search).get("t");
  const wsPath = token === null ? "/ws" : "/ws?t=" + encodeURIComponent(token);
  socket = new WebSocket(proto + location.host + wsPath);
  socket.binaryType = "arraybuffer";
  socket.onmessage = onWire;
  socket.onopen = () => {
    fails = 0;
    setStatus("");
  };
  socket.onclose = () => {
    fails += 1;
    // A refused token and a restart look the same here (both just close the
    // socket), so after repeated failures the hint names the pairing token.
    if (fails >= 3) {
      setStatus("Can't reach the Jam: check the pairing token in the URL (?t=...).");
    }
    window.setTimeout(openSocket, 1000);
  };
}

// Fetch the table, build the panel and its dressing, open the socket, then paint:
// a frame that beats the table waits in pendingLights above.
fetch("/layout.json")
  .then((r) => r.json())
  .then((table) => {
    buildSurface(table);
    openSocket();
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
