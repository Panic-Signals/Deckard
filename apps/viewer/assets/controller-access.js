"use strict";

window.ControllerAccess = class {
  constructor(surface, kind, contact, turn) {
    this.surface = surface;
    this.jam = kind === "Jam";
    this.contact = contact;
    this.turn = turn;
    this.controls = new Map();
    this.connected = false;
    surface.setAttribute("role", "region");
    surface.setAttribute("aria-label", "Maschine " + kind);
  }

  name(control) {
    const { id, kind, label } = control;
    if (kind === "pad") return "Pad " + (this.jam ? id.slice(7) : id.slice(3));
    if (kind === "knob") return this.jam ? "Encoder" : "Encoder " + id.slice(4);
    if (kind === "jog") return "Jog wheel";
    if (kind === "strip") return this.jam ? "Touch strip " + id.slice(-1).toUpperCase() : "Touch strip";
    if (id.startsWith("BUTTON_SCREEN_")) return "Display button " + id.slice(14);
    if (id.startsWith("BUTTON_SCENE_")) return "Scene " + id.slice(13);
    if (id.startsWith("BUTTON_GROUP_")) return "Group " + label;
    if (id.startsWith("BUTTON_DPAD_")) return "D-pad " + id.slice(12).toLowerCase();
    if (id.startsWith("BUTTON_WHEEL_")) return "Jog " + id.slice(13).toLowerCase();
    const names = { BUTTON_BROWSE: "BROWSE", BUTTON_LEFT: "Page left", BUTTON_RIGHT: "Page right",
      BUTTON_ARROW_LEFT: "Page left", BUTTON_ARROW_RIGHT: "Page right" };
    return names[id] || label.trim().toUpperCase() || id.replace(/^BUTTON_/, "").replaceAll("_", " ");
  }

  add(el, control) {
    const entry = { el, control, title: this.name(control), disabled: false, position: 0.5, actions: [] };
    this.controls.set(control.id, entry);
    const kind = control.kind;
    if (kind === "screen") {
      el.setAttribute("role", "region");
      el.setAttribute("aria-label", entry.title);
      el.querySelector("canvas").setAttribute("aria-hidden", "true");
      entry.transcript = document.createElement("div");
      entry.transcript.className = "controller-transcript";
      el.appendChild(entry.transcript);
      return;
    }
    const turnable = kind === "knob" || kind === "jog";
    if (turnable) {
      // A relative encoder has no absolute range. Give both directions their own actions.
      el.setAttribute("role", "group");
      el.setAttribute("aria-label", entry.title);
      if (this.jam || kind === "jog") this.encoderAction(entry, "Press " + entry.title, () => this.tap(entry));
      for (const [direction, steps] of [["clockwise", 1], ["counterclockwise", -1]]) {
        this.encoderAction(entry, "Turn " + entry.title + " " + direction, () => this.turn(control.id, steps));
      }
    } else {
      el.tabIndex = 0;
      el.setAttribute("aria-label", entry.title);
      if (kind === "strip") {
        el.setAttribute("role", "slider");
        el.setAttribute("aria-valuemin", "0");
        el.setAttribute("aria-valuemax", "100");
        el.setAttribute("aria-orientation", this.jam ? "vertical" : "horizontal");
        this.position(entry, 0.5);
        entry.cancel = () => this.endStrip(entry);
        el.addEventListener("keydown", (event) => this.stripKey(entry, event));
        el.addEventListener("blur", entry.cancel);
      } else {
        el.setAttribute("role", "button");
        this.button(entry);
      }
    }
    el.setAttribute("aria-disabled", "true");
  }

  encoderAction(entry, name, activate) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "controller-encoder-action";
    button.textContent = name;
    // The encoder's ordinary gestures still belong to the cap, not to the named action.
    button.addEventListener("pointerdown", (event) => event.stopPropagation());
    button.addEventListener("click", () => { if (this.connected) activate(); });
    entry.el.appendChild(button);
    button.disabled = !this.connected;
    entry.actions.push(button);
  }

  button(entry) {
    const { el } = entry;
    let held = null;
    const release = () => {
      if (held !== null) this.contact("up", held);
      held = null;
      this.describe(entry);
    };
    el.addEventListener("keydown", (event) => {
      if (event.key !== "Enter" && event.key !== " ") return;
      event.preventDefault();
      if (!event.repeat && held === null && this.connected && !entry.disabled) {
        held = this.contact("down", null, this.centre(entry));
        entry.keyboardHeld = true;
        this.describe(entry);
      }
    });
    el.addEventListener("keyup", (event) => {
      if (event.key !== "Enter" && event.key !== " ") return;
      event.preventDefault();
      entry.keyboardHeld = false;
      release();
    });
    const cancel = () => { entry.keyboardHeld = false; release(); };
    el.addEventListener("blur", cancel);
    entry.cancel = cancel;
    el.addEventListener("click", (event) => {
      if (event.detail === 0 && this.connected && !entry.disabled) this.tap(entry);
    });
  }

  tap(entry) {
    const finger = this.contact("down", null, this.centre(entry));
    this.contact("up", finger);
  }

  centre(entry) {
    const { x, y, w, h } = entry.control.rect;
    return { x: x + w / 2, y: y + h / 2 };
  }

  position(entry, value) {
    entry.position = Math.min(1, Math.max(0, value));
    const percent = Math.round(entry.position * 100);
    entry.el.setAttribute("aria-valuenow", String(percent));
    entry.el.setAttribute("aria-valuetext", percent + "% touch position");
  }

  stripKey(entry, event) {
    const steps = { ArrowRight: 0.05, ArrowUp: 0.05, ArrowLeft: -0.05, ArrowDown: -0.05, PageUp: 0.25, PageDown: -0.25 };
    const previous = entry.position;
    const target = event.key === "Home" ? 0 : event.key === "End" ? 1 : previous + steps[event.key];
    if (Number.isNaN(target)) return;
    event.preventDefault();
    if (!this.connected || entry.el.classList.contains("touched")) return;
    const point = (value) => {
      const centre = this.centre(entry);
      const { x, y, w, h } = entry.control.rect;
      return this.jam ? { x: centre.x, y: y + h * (1 - value) } : { x: x + w * value, y: centre.y };
    };
    this.position(entry, target);
    if (entry.position === previous) return;
    // A series of key presses is one drag. Jam treats two separate touches
    // within 300 ms as a fader reset, as it does on the hardware.
    if (entry.stripFinger === undefined) entry.stripFinger = this.contact("down", null, point(previous));
    this.contact("move", entry.stripFinger, point(entry.position));
    clearTimeout(entry.stripTimer);
    entry.stripTimer = setTimeout(entry.cancel, 350);
  }

  endStrip(entry) {
    clearTimeout(entry.stripTimer);
    if (entry.stripFinger === undefined) return;
    this.contact("up", entry.stripFinger);
    delete entry.stripFinger;
  }

  pointer(el, point) {
    const entry = el && this.controls.get(el.dataset.id);
    if (!entry) return;
    if (point && entry.control.kind === "strip") {
      const { x, y, w, h } = entry.control.rect;
      this.position(entry, this.jam ? 1 - (point.y - y) / h : (point.x - x) / w);
    }
    this.describe(entry);
  }

  release() {
    for (const entry of this.controls.values()) {
      if (entry.cancel) entry.cancel();
    }
  }

  connection(connected) {
    this.connected = connected;
    if (!connected) this.display(null);
    for (const entry of this.controls.values()) {
      if (!connected) entry.indicator = "";
      for (const button of entry.actions) button.disabled = !connected;
      this.describe(entry);
    }
  }

  lights(lights) {
    for (const [id, entry] of this.controls) {
      if (entry.control.kind === "screen") continue;
      const light = lights[id];
      if (this.jam && entry.control.kind === "strip") {
        const segments = Array.isArray(light) ? light.filter(Boolean).length : 0;
        entry.indicator = "Indicator: " + segments + " of " + (light?.length || 0) + " segments lit";
      } else if (entry.control.kind === "button" || entry.control.kind === "pad") {
        const intensity = Array.isArray(light)
          ? Math.round((this.jam ? light[3] : Math.max(...light) / 255) * 100)
          : 0;
        entry.indicator = intensity ? "Indicator on, " + intensity + "%" : "Indicator off";
      }
      this.describe(entry);
    }
  }

  describe(entry) {
    const { el, control } = entry;
    if (control.kind === "screen") return;
    const disabled = !this.connected || entry.disabled;
    if (el.getAttribute("aria-disabled") !== String(disabled)) el.setAttribute("aria-disabled", String(disabled));
    const description = [
      !this.connected ? "Disconnected" : entry.disabled ? "Unavailable" : "",
      el.classList.contains("touched") || entry.keyboardHeld ? "Held" : "",
      entry.indicator,
      entry.context,
      control.sub ? "With Shift: " + control.sub : "",
    ].filter(Boolean).join(". ");
    if (el.getAttribute("aria-description") !== description) el.setAttribute("aria-description", description);
    for (const action of entry.actions) {
      if (action.getAttribute("aria-description") !== description) action.setAttribute("aria-description", description);
    }
  }

  display(info) {
    if (this.jam) return;
    const buttons = info?.buttons || [];
    const key = (name) => name.trim().toLowerCase();
    const names = new Set([...this.controls.values()]
      .filter(({ control }) => !control.id.startsWith("BUTTON_SCREEN_"))
      .map(({ title }) => key(title)));
    for (let i = 0; i < 8; i++) {
      const entry = this.controls.get("BUTTON_SCREEN_" + (i + 1));
      if (!entry) continue;
      const label = buttons[i]?.title.trim();
      const collides = label && (names.has(key(label)) || buttons.filter((b) => b && key(b.title) === key(label)).length > 1);
      const title = label ? (collides ? entry.title + " (" + label + ")" : label) : entry.title;
      if (entry.el.getAttribute("aria-label") !== title) entry.el.setAttribute("aria-label", title);
      entry.disabled = buttons[i]?.disabled === true;
      if (typeof buttons[i]?.selected === "boolean") {
        entry.el.setAttribute("aria-pressed", String(buttons[i].selected));
      } else {
        entry.el.removeAttribute("aria-pressed");
      }
      this.describe(entry);
      const encoder = this.controls.get("knob" + (i + 1));
      encoder.context = (info?.encoders[i] || []).join(", ");
      if (i === 7 && info?.result) encoder.context = "Selected preset: " + info.result + ". " + encoder.context;
      this.describe(encoder);
    }
    for (const [i, id] of ["screen_left", "screen_right"].entries()) {
      const transcript = this.controls.get(id)?.transcript;
      if (!transcript) continue;
      const lines = [...(info?.text[i] || [])];
      if (i === 1 && info?.result) lines.unshift("Selected preset: " + info.result);
      const text = lines.join("\n");
      if (transcript.textContent !== text) transcript.textContent = text;
    }
  }
};
