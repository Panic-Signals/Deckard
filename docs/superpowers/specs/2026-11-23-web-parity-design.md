# Web parity: the MK3 page paints what the panel paints

Short design. The tablet thread proved the wire and the join; this one is about the look.
The page builds the same controls from the same table, then styles them from its own
CSS — a second renderer that has drifted since birth. Nothing here is approved for
building until the owner says so.

## Intent and the why

A tablet player sees the MK3 page, never the on-screen panel. Every finish the panel
iterations earned — cap moulding, silicon vs plastic, the wheel with its ticks and
trail, the encoder rings, DECKARD's own logo — is missing or approximated on the
page. The page must paint what the panel paints, from the same decisions.

## Evidence

Lit-vs-lit, same frame (`LED_TS_11..15` five colours, wheel buttons white, PLAY `0x7f`,
pads red/cyan/green, screen buttons mixed):

- App: `DECKARD_SHOTS/panel.png` via `mk3_panel_shots` (`mk3_panel_whole`)
- Web: `/tmp/parity-mk3-web.png` via a paired server showing the same frame + headless Chromium

Read them side by side before anything else. The catalog below is what that pair shows.

## The gap catalog (app → web)

1. **Wheel.** App: small, tick ring around it, centre dot, speed trail on turn. Web: large,
   bare, no ticks, no dot, no trail. The single biggest tell.
2. **Logo.** App renders DECKARD's own mark. Web carries static MASCHINE HTML from the
   fork. The page says what the panel says, exactly: the fallback wordmark is letterspaced
   capitals (`DECKARD`, 2.5 units tracking at 18 units) split by a horizontal cut a third
   down the capitals — upper half dimmer, lower half brighter, the cut overhanging past
   both ends. No reinterpretation, no redrawn letterforms (see `deckard_logo_scaled`).
   Square one is closed: `/logo` serves the app's `logo_font` (settings override else built in) and `/panel-font` serves the painter's Roboto Bold; the page sets both faces, falling back to the cut-mark only when a face fails to load.
3. **Knobs.** App: small, dark, thin ring. Web: larger, lighter ring, heavier gradient.
4. **Cap finishes.** App caps are matte with visible moulding gaps and per-kind finishes
   (silicon/plastic/inverted/recessed); lit PLAY reads as one level down from full white.
   Web caps share one glossy gradient; PLAY blows out to full white.
5. **Pads.** Colours match (red/cyan/green arrive over the wire); the plate behind and the
   recess depth do not — app pads sit visibly *in* the panel, web pads sit *on* it.
6. **Wheel-button LEDs.** App shows the four white dots around the wheel. Web has the dots
   in static HTML but never lights them (no `paintLight` mapping for those ids).
7. **Touchstrip.** Both show dots plus segments; the app's dot row spans the strip width,
   the web's is narrower. Minor.

Not gaps: layout geometry (already shared via the table), light colours (arrive over the
wire and match), pad labels, transport layout.

## Goals

- Lit-vs-lit, the pair above is indistinguishable at tablet distance for gaps 1–6; gap 7
  within a few pixels.
- Every shared number lives in the table beside the dressing block; the page reads it,
  the painter keeps owning it. Nothing the page owns today that the panel decides
  survives (the hand-written `INVERTED`/`RECESSED` sets go first).
- The pair above becomes a permanent harness: fixed lit frame, both renders, compared
  by eye on every visual change (the shots tests already do the app half).

## Non-goals

- No layout changes, no geometry work: the table already settled that.
- No Jam page in this pass: same method follows, separate review.
- No server-side rendering (no PNG/SVG per control): the page stays DOM, scales free,
  sips bandwidth. The fork's static MASCHINE dressing stays gone either way.
- No new runtime dependency: CSS + the JS the page already ships.

## Constraints

- The app painter is the authority. Where the painter does arithmetic (gradient stops,
  tick angles, trail length), the page mirrors the arithmetic, not a screenshot of it.
- `cargo fmt --all --check` clean; full workspace suite green after every task.
- A camera is irrelevant here; the join flow is untouched.

## Approaches considered

A. **Port the painter to the page by hand** (rewrite `mk3.css`/paint code control by
   control until the pair matches). Fastest start, drifts again — the second renderer
   with a fresh coat. Lost.
B. **Single-source the styling, port the paint** (chosen): per-kind finish, ink, tick
   geometry and segment data move into the table as style data (the `dressing` pattern);
   gradients, wheel, rings and trail become JS paint code mirroring the Rust functions
   by name, so the two stay diffable. Costs the table extension; buys no-drift.
C. **Serve pre-rendered assets** (PNG/SVG per control state from the Rust painter).
   Perfect fidelity, dead end: resolution-locked, heavy on a tablet, and every lit
   combination needs an asset. Lost.

## Decided parts (builder latitude is minimal)

- Per-panel pages keep their own paint code (Jam later mirrors, never shares selectors).
- The harness frame is the `lit()` frame from `mk3_panel_shots` (fixed content, both halves).
- Whether a gap lands as table data or ported paint is the builder's call per gap, with
  one rule: a number both sides need lives in the table; a curve only the eye needs
  lives in matching code.
- Open: exact gradient stops (eyeball against the pair, note the values in the commit).
- Open: the wheel's size on the page (the app's is sized for a monitor; a tablet finger
  may want it larger — but then it must still *read* as the same wheel: ticks, dot, trail).
