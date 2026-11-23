"use strict";

// The page carries no geometry and no style: every rectangle, id, kind and
// finish comes from /layout.json, and every colour comes from a light message. The
// only numbers this file owns are the wire protocol's (see mk3_server.rs): screens
// arrive as [u32 LE count][u8 kind][PNG], lights as [u32 LE count][u8 kind][JSON].
const KIND_SCREEN = 1;
const KIND_LIGHTS = 2;

const surface = document.getElementById("surface");
let layout = null;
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
let nextFinger = 0;
let socket = null;
let fails = 0; // consecutive closes without an open: the pairing hint's trigger.
const JOIN_KEY = "deckard-mk3-t"; // the tab's token: sessionStorage, never a cookie
let joining = false; // a join attempt is in flight: its close is an answer, not a drop
let rememberedDead = false; // the tab's token failed thrice: stop offering it
let pendingCode = null; // the field's code, consumed by one join attempt

function setStatus(text) {
  document.getElementById("status").textContent = text;
}
function send(msg) {
  if (socket !== null && socket.readyState === WebSocket.OPEN) {
    socket.send(JSON.stringify(msg));
  }
}

// Size the surface and every control from the table: the scale derives from
// the viewport against the table's own width and height.
function fitSurface() {
  const scale = Math.min(window.innerWidth / layout.width, window.innerHeight / layout.height);
  surface.style.width = layout.width * scale + "px";
  surface.style.height = layout.height * scale + "px";
  for (const b of built) {
    b.el.style.left = b.rect.x * scale + "px";
    b.el.style.top = b.rect.y * scale + "px";
    b.el.style.width = b.rect.w * scale + "px";
    b.el.style.height = b.rect.h * scale + "px";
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
    }
    if (c.kind === "screen") {
      const canvas = document.createElement("canvas");
      el.appendChild(canvas);
      screens.push({ canvas: canvas, ctx: canvas.getContext("2d") });
    } else if (c.kind === "strip") {
      // The strip is 25 LEDs of its own, not one control: the server sends them as
      // "strip:01".."strip:25" and each gets a span inside the bar.
      for (let i = 0; i < segments; i++) {
        const seg = document.createElement("span");
        seg.className = "mk3-seg";
        seg.style.left = i * (100 / segments) + (100 / segments) * 0.12 + "%";
        el.appendChild(seg);
        stripSegs.push({ el: seg, id: "strip:" + String(i + 1).padStart(2, "0") });
      }
    } else {
      // Pads, knobs, the jog and the display buttons carry no text in the
      // fork: only a non-empty silkscreen label becomes a text node.
      if (c.label) {
        el.textContent = c.label.toUpperCase();
      }
      el.addEventListener("pointerdown", onDown);
      el.addEventListener("pointermove", onMove);
      el.addEventListener("pointerup", onUp);
      el.addEventListener("pointercancel", onUp);
    }
    surface.appendChild(el);
    built.push({ el: el, rect: c.rect, id: c.id });
  }
  paintWheelDots(table);
  fitSurface();
  window.addEventListener("resize", fitSurface);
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
}

function onDown(e) {
  e.preventDefault();
  // A finger that slides off its control still reports to it, and a second
  // finger is a second control: one finger per pointer id.
  e.currentTarget.setPointerCapture(e.pointerId);
  const finger = nextFinger++;
  fingers.set(e.pointerId, finger);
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
}

// The PNG holds both screens side by side; each canvas takes the half that
// matches its table order. The count gate keeps repeats off the canvas.
function paintScreen(payload) {
  const url = URL.createObjectURL(new Blob([payload], { type: "image/png" }));
  const img = new Image();
  img.onload = () => {
    const half = img.naturalWidth / 2;
    screens.forEach((s, i) => {
      s.canvas.width = half;
      s.canvas.height = img.naturalHeight;
      s.ctx.drawImage(img, i * half, 0, half, img.naturalHeight, 0, 0, half, img.naturalHeight);
    });
    URL.revokeObjectURL(url);
  };
  img.src = url;
}

// Colours arrive per control id and land in `--led-color`, which the `.lit`
// rules mix into the cap like the fork does; an unlit control drops the class
// and keeps its dark sheet style so it stays tappable. The flash is resolved
// server-side: no animation here.
function paintLights(colours) {
  for (const b of built) {
    paintLight(b.el, colours[b.id]);
  }
  for (const s of stripSegs) {
    paintLight(s.el, colours[s.id]);
  }
}

function paintLight(el, rgb) {
  if (Array.isArray(rgb)) {
    el.style.setProperty("--led-color", "rgb(" + rgb[0] + "," + rgb[1] + "," + rgb[2] + ")");
    el.style.setProperty("--led-brightness", "1");
    el.classList.add("lit");
  } else {
    el.classList.remove("lit");
  }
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
// moulding, never as holes.
function paintWheelDots(table) {
  const jog = table.controls.find((c) => c.id === "jog");
  if (!jog) return;
  const wheel = table.style.wheel;
  const off = "rgb(" + table.style.strip.dot_off.join(",") + ")";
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
    dot.style.background = off;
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
  const w = b.el.clientWidth;
  const h = b.el.clientHeight;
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
  } else if (kind === KIND_LIGHTS) {
    const text = new TextDecoder().decode(payload);
    if (layout === null) {
      pendingLights = text;
      return;
    }
    try {
      const msg = JSON.parse(text);
      // Turns ride the lights frame: the rims paint from the same gesture.
      if (msg.turns !== undefined) paintTurns(msg.turns);
      paintLights(msg);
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
        setStatus("Can't reach the MK3: check the pairing token in the URL (?t=...).");
      } else {
        forgetToken();
        showJoin("That session ended \u2014 enter the laptop's current code.");
      }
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
  const field = document.getElementById("join-code");
  if (field === null) return null;
  const typed = field.value.replace(/\s+/g, "");
  return typed === "" ? null : typed;
}
function showJoin(message) {
  document.getElementById("join-host").textContent = location.host;
  document.getElementById("join-error").textContent = message;
  document.getElementById("join").hidden = false;
}
function hideJoin() {
  document.getElementById("join").hidden = true;
}
document.getElementById("join-form").addEventListener("submit", (e) => {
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

// Fetch the table, build the surface, open the socket, then paint: a frame
// that beats the table waits in pendingScreen/pendingLights above.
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
