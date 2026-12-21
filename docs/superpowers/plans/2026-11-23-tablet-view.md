# Tablet View Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** A tablet joins a running Jam or MK3 panel over the LAN with one scan or six typed digits, no configuration.

**Architecture:** The servers already own pairing (`start_on` + token check); this plan adds onboarding only. One new shared module owns session secrets for both servers, the app gains a per-panel Tablet view control with QR + code, mDNS advertises the panels, and both pages gain a join screen. Per-session secrets, burned on stop.

**Tech Stack:** Rust (viewer binary crate), egui, tungstenite servers, vanilla JS pages, two new crates to vet: a QR renderer and `mdns-sd`.

**Spec:** `docs/superpowers/specs/2026-11-23-tablet-view-design.md` — the plan argues from the spec; executors read both.

## Global Constraints

- LAN only: no WAN, relay, account, or cloud hop; no remembered devices.
- A camera is never assumed: the 6-digit code path is first-class, the QR is the fast path.
- Six digits suffice only as single-session secrets with slowed retries on a home LAN.
- No serving without visible state: starting a view shows the panel; stopping it kills everything.
- No new async runtime and no network framework.
- `cargo fmt --all --check` clean; full workspace suite green after every task.

## Review Focus

- A tablet typing wrong codes repeatedly gets slowed down, never locked out of trying the right one — pin per-peer backoff in Task 1.
- A page opened with no token shows the join screen, never the fail-loop hint — pin in Task 5.
- Stopping the view mid-session kills the sockets and the URL goes dead — pin burn-on-stop in Task 2.
- Two tablets joining the same view with the same code both play — pin in Task 2.
- An mDNS name already claimed on the LAN degrades to a shown IP, never to silence — pin in Task 4.

---

## File Structure

- Create `apps/viewer/src/serve_pairing.rs` — session secrets for both servers: token + 6-digit code generation, either-accepted check, per-peer wrong-guess slowdown, burn. No sockets, no UI.
- Create `apps/viewer/src/serve_pairing_tests.rs` — its tests (repo pattern: `mod x; mod x_tests;` declared in `main.rs`).
- Modify `apps/viewer/src/jam_server.rs` + `apps/viewer/src/mk3_server.rs` — replace each file's local `generate_token`/`token_ok`/`query_token` with the shared module; keep each `handshake` shape.
- Modify `apps/viewer/src/jam_server_tests.rs` + `apps/viewer/src/mk3_server_tests.rs` — short-code and burn coverage.
- Create the Tablet view UI (new module, e.g. `apps/viewer/src/tablet_view.rs`, wired into the `App` in `main.rs`) — per-panel start/stop, QR, large-type address + code, live connected count, mDNS register/unregister on start/stop.
- Modify `apps/viewer/assets/jam/jam.js` + `apps/viewer/assets/mk3/mk3.js` (+ small CSS) — join screen when no usable token; reconnect carrying the code; keep it for that browser session only.

---

### Task 1: Session secrets module

**Files:**
- Create: `apps/viewer/src/serve_pairing.rs`
- Create: `apps/viewer/src/serve_pairing_tests.rs`
- Modify: `apps/viewer/src/main.rs` (declare both modules)

**Interfaces:**
- Consumes: nothing new (moves the existing token algorithm out of `jam_server.rs:175-190` verbatim).
- Produces: `serve_pairing::Session::start() -> Session { token: String, code: [u8; 6] }`, `Session::accepts(&self, got: &str) -> bool` (long token or session code), `Session::note_wrong(&mut self, peer: &str)` + `Session::may_try(&self, peer: &str) -> bool` (backoff), `Session::burn(&mut self)` (both secrets dead afterwards). Exact names are the contract Tasks 2–3 build on.

- [ ] **Step 1: Write the failing tests** in `serve_pairing_tests.rs`:
```rust
#[test]
fn a_fresh_session_accepts_its_token_and_its_code() {
    let s = crate::serve_pairing::Session::start();
    assert!(s.accepts(&s.token));
    assert!(s.accepts(&s.code_string()));
}
#[test]
fn wrong_guesses_slow_a_peer_without_locking_the_code() {
    let mut s = crate::serve_pairing::Session::start();
    for _ in 0..3 { s.note_wrong("peer"); }
    assert!(!s.may_try("peer"), "three strikes slows this peer");
    assert!(s.may_try("other"), "other peers are unaffected");
    assert!(s.accepts(&s.code_string()), "the right code still verifies");
}
#[test]
fn a_burned_session_accepts_nothing() {
    let mut s = crate::serve_pairing::Session::start();
    let (t, c) = (s.token.clone(), s.code_string());
    s.burn();
    assert!(!s.accepts(&t) && !s.accepts(&c), "stop means dead");
}
```
- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p deckard --bin deckard serve_pairing`
Expected: FAIL with "unresolved import / no function or associated item named `Session`"
- [ ] **Step 3: Implement `Session` in `serve_pairing.rs`** — move the `DefaultHasher` token algorithm from `jam_server.rs` unchanged; code = 6 digits from the same hash stream, formatted as two groups of three for display (`code_string()` renders `"482 916"`, `accepts` ignores the space).
- [ ] **Step 4: Run the tests to verify they pass**

Run: `cargo test -p deckard --bin deckard serve_pairing`
Expected: PASS (3 passed)
- [ ] **Step 5: Commit**

```bash
git add apps/viewer/src/serve_pairing.rs apps/viewer/src/serve_pairing_tests.rs apps/viewer/src/main.rs
git commit -m "panels: session secrets both servers share"
```

### Task 2: Both servers check the shared session

**Files:**
- Modify: `apps/viewer/src/jam_server.rs` (drop local `generate_token`/`token_ok`/`query_token`, keep `handshake` shape, store a `Session`)
- Modify: `apps/viewer/src/mk3_server.rs` (same)
- Modify: `apps/viewer/src/jam_server_tests.rs`, `apps/viewer/src/mk3_server_tests.rs`

**Interfaces:**
- Consumes: Task 1's `Session::start/accepts/burn`.
- Produces: unchanged server shapes; `Server::token()` keeps working; burn-on-stop path the App calls (name it `Server::burn()` if no hook exists — check before inventing).

- [ ] **Step 1: Write the failing tests** (one per server test file):
```rust
#[test]
fn the_short_code_upgrades_like_the_token() {
    // start server, open ws with ?t=<6-digit code>, expect open + a press round-trips
}
#[test]
fn a_burned_view_refuses_its_old_token() {
    // burn, then the same ?t= gets a 403 and a close
}
```
- [ ] **Step 2: Run them to verify they fail**

Run: `cargo test -p deckard --bin deckard short_code_upgrades`
Expected: FAIL (no code path accepts the short string)
- [ ] **Step 3: Implement** — servers hold a `Session`, `handshake` calls `session.accepts(got)`, stop calls `session.burn()`. Delete the local token fns only after both call sites move.
- [ ] **Step 4: Run the full server suites plus the pre-existing table tests**

Run: `cargo test -p deckard --bin deckard jam_server mk3_server`
Expected: PASS, including the unmodified `the_page_serves_the_same_table_the_painter_reads` and `a_page_press_is_the_press_the_hardware_sends`
- [ ] **Step 5: Commit**

```bash
git add apps/viewer/src/jam_server.rs apps/viewer/src/mk3_server.rs apps/viewer/src/jam_server_tests.rs apps/viewer/src/mk3_server_tests.rs
git commit -m "panels: both servers check the shared session"
```

### Task 3: Tablet view control, panel, and QR

**Files:**
- Create: `apps/viewer/src/tablet_view.rs` (session state machine + panel contents, no sockets)
- Modify: `apps/viewer/src/main.rs` (wire the control into the `App`; status-bar area is the hint, mock the placement first)
- New dependency: one QR crate (vet per the repo's dependency rules before adding; egui has none built in)

**Interfaces:**
- Consumes: Task 1 `Session`, Task 2 server start/stop.
- Produces: per-panel view state the App holds; panel shows QR (full URL incl. token), large-type `deckard.local:PORT`, large-type code, live connected-tablet count; stop burns and unregisters.

- [ ] **Step 1: Mock the panel placement** — one screenshot or ASCII mock of where the control and panel live; confirm with the owner before code.
- [ ] **Step 2: Write the failing test** (state machine, no window):
```rust
#[test]
fn stopping_the_view_burns_its_secrets() {
    // start view -> session live; stop view -> old token AND old code refused
}
```
- [ ] **Step 3: Run it to verify it fails**

Run: `cargo test -p deckard --bin deckard stopping_the_view`
Expected: FAIL (no view state machine exists)
- [ ] **Step 4: Implement** — start binds LAN via `Server::start_on` with the session token, shows the panel; stop burns, closes, unregisters. QR encodes `http://deckard.local:PORT/?t=<token>`.
- [ ] **Step 5: Run the test plus the server suites**

Run: `cargo test -p deckard --bin deckard tablet_view jam_server mk3_server`
Expected: PASS
- [ ] **Step 6: Commit**

```bash
git add apps/viewer/src/tablet_view.rs apps/viewer/src/main.rs apps/viewer/Cargo.toml apps/viewer/Cargo.lock
git commit -m "panels: tablet view with QR and code"
```

### Task 4: mDNS advertisement

**Files:**
- Modify: `apps/viewer/src/tablet_view.rs` (register on start, unregister on stop)
- New dependency: `mdns-sd` (vet first; pure Rust, no runtime — say why it beats system Bonjour bindings in the commit message)

**Interfaces:**
- Consumes: Task 3 view lifecycle.
- Produces: `deckard.local` resolving on the LAN while any view is up; both panels' ports advertised.

- [ ] **Step 1: Write the failing test** — starting a view registers a name a local mDNS query answers; stopping it withdraws the answer. (Loopback mDNS in-test; no LAN needed.)
- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p deckard --bin deckard mdns_advertises`
Expected: FAIL (nothing advertises)
- [ ] **Step 3: Implement** — register on start (one service per panel or one service with both ports — builder's call, document it), unregister on stop. A claimed name degrades to showing the current LAN IP in the panel, never to silence.
- [ ] **Step 4: Run the test**

Run: `cargo test -p deckard --bin deckard mdns_advertises`
Expected: PASS
- [ ] **Step 5: Commit**

```bash
git add apps/viewer/src/tablet_view.rs apps/viewer/Cargo.toml apps/viewer/Cargo.lock
git commit -m "panels: tablet view advertises over mDNS"
```

### Task 5: Join screens on both pages

**Files:**
- Modify: `apps/viewer/assets/jam/jam.js`, `apps/viewer/assets/jam/index.html`, `apps/viewer/assets/jam/jam.css`
- Modify: `apps/viewer/assets/mk3/mk3.js`, `apps/viewer/assets/mk3/index.html`, `apps/viewer/assets/mk3/mk3.css`
- Modify: `apps/viewer/src/jam_server_tests.rs` (extend the owns-no-geometry test)

**Interfaces:**
- Consumes: Task 2 code acceptance; `layout.json` unchanged.
- Produces: page with no usable `?t=` shows address + code fields and one button instead of the fail-loop hint; accept reconnects carrying the code and keeps it for that browser session only (`sessionStorage`, never a cookie).

- [ ] **Step 1: Write the failing test** — extend `the_served_script_owns_no_geometry`-style coverage with a static assertion the join flow exists:
```rust
assert!(script.contains("join"), "the page offers a join screen before its first token");
assert!(!script.contains("localStorage"), "the code never persists past the tab");
```
- [ ] **Step 2: Run it to verify it fails**

Run: `cargo test -p deckard --bin deckard served_script`
Expected: FAIL on the join assertion
- [ ] **Step 3: Implement** — same flow in both pages (mirror the existing `openSocket` token branch; do not fork the socket logic per panel).
- [ ] **Step 4: Run the served-asset tests plus a live check** — serve both pages as in the dressing verification (ignored serve test + headless Chromium), screenshot the join screen with no token and the panel with a code, confirm the code joins.
- [ ] **Step 5: Commit**

```bash
git add apps/viewer/assets/jam/jam.js apps/viewer/assets/jam/index.html apps/viewer/assets/jam/jam.css apps/viewer/assets/mk3/mk3.js apps/viewer/assets/mk3/index.html apps/viewer/assets/mk3/mk3.css apps/viewer/src/jam_server_tests.rs
git commit -m "panels: join screens for codeless tablets"
```
