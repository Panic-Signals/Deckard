# Tablet view: open the laptop app, play from the tablet

Short design. Conversation picked approach A (QR + short code, per session) on a
LAN-only scope; B (remembered devices) and C (surface today's flags) lost for the
reasons in the thread. Nothing here is approved for building until the owner says so.

## Intent and the why

The tablet becomes a wireless playing surface for the virtual Jam and MK3. The person
sitting down with it configures nothing: no ports, no flags, no tokens to copy, no
settings file. Today's flow asks exactly that (two flags, two ports, a `?t=` token,
`settings.txt`), and that is the whole gap — the pages themselves are already
LAN-ready.

## Goals

- One tap in the laptop app starts a tablet view; one scan (camera tablets) or six
  typed digits (no camera) joins it; stopping the view ends it completely.
- Same flow for the Jam page and the MK3 page.
- No IP addresses typed, ever: an mDNS name on the LAN.
- A tablet with no camera is a first-class join, not a fallback apology: large-type
  address plus code on the laptop, a join screen on the page.

## Non-goals

- No WAN, relay, account, or cloud hop of any kind (LAN-only scope decision).
- No remembered devices / approve-once pairing (approach B, deliberately not this).
- No changes to audio, MIDI, panel rendering, or the layout wire format beyond what
  the join screen needs.
- No QR-only flow: a camera is never assumed.

## Anti-goals (failure even if it works)

- Asking the user to understand ports, tokens, or bind addresses.
- A long-lived credential sitting on the LAN.
- Serving running without visible state in the app (a silent open server).

## Constraints (from the code as it is)

- `jam_server` / `mk3_server` already own the whole mechanism: `start_on(addr, port,
  token)`, loopback-without-token vs LAN-with-token enforced structurally (a
  tokenless non-loopback bind is refused, not warned about), per-connection token
  check on upgrade. The design adds onboarding, not a server.
- Both pages already read `?t=` and degrade to a pairing hint after repeated closes;
  the join screen replaces that dead end when no token is present.
- New dependencies come in pairs to vet: a QR renderer for the egui panel and an
  mDNS advertiser (e.g. `mdns-sd`). No new async runtime, no network framework.
- Six digits are enough only because the code is single-session (burned on stop),
  wrong guesses are slowed down, and the blast radius is a home LAN — the same
  posture as today's token, made typable.

## Approaches considered

- **A. QR + short code, per session (picked).** Fresh token per view, QR encoding
  the full URL, large-type `deckard.local:PORT` plus 6-digit code beside it, join
  screen on the page, mDNS so no IPs. Nothing to bookmark, nothing to reconfigure,
  nothing long-lived.
- **B. Approve-on-first-connect.** Friendlier per-join, but buys device identity, an
  approval prompt, and a remembered-devices store with revocation — a trust store
  with its own UI and bugs, for a home-LAN flow. Lost on build-vs-benefit.
- **C. Surface today's flags.** Preferences pane with copyable URL and token.
  Cheapest, but still asks the user to be their own IT department. Lost: it polishes
  the unfriendly flow instead of replacing it.

## The design

1. A "Tablet view" control in the app (reachable without Preferences — exact home is
   the builder's call; the status bar area is the natural hint) starts serving for
   one panel: binds LAN with a fresh token plus a fresh 6-digit code, registers the
   mDNS name, and opens a small panel showing: the QR (full URL incl. token), the
   address in large type, the code in large type, and a live connected-tablet
   count. Stopping the view unregisters mDNS, closes the sockets, and burns both
   secrets.
2. The token check accepts the long token or the session's short code. Three wrong
   codes from one peer slow that peer down; the code dies with the view.
3. A page opened without a usable token shows a join screen (address field
   pre-filled where possible, code field, one button) instead of the fail-loop
   hint. On accept it reconnects carrying the code and keeps it for that browser
   session only.
4. Both panels get the same flow; each view is independent (Jam and MK3 can each be
   up for different tablets, or one, or neither).

## Left to the builder

- Exact home of the "Tablet view" control and the panel's layout (mock it first).
- mDNS service shape (one service with both ports, or one per panel) and QR crate
  choice, per the repo's dependency vetting.
- Rate-limit numbers (three strikes then backoff is the shape, tune the seconds).
- Whether the connected-tablet count names clients (IP only — no fingerprinting
  beyond what the socket already sees).

## Verification

- Unit: code acceptance, wrong-code slowdown, burn-on-stop (new token rejected after
  the view stops), join screen shown without a token.
- Existing `jam_server_tests` / `mk3_server_tests` unmodified and green.
- Manual: two tablets, one with a camera and one without, join and play the same
  session; stop the view and confirm both go dark and the URL is dead.
