// The page's touch policy: the two things a controller page must take off the browser.
//
// 1. The double tap. iOS zooms the viewport on it and ignores `user-scalable=no`. `touch-action`
//    on the page covers this in a modern engine but not reliably inside a cross-origin frame, which
//    is how the /both page carries the panels — so the second tap's default is refused here, in
//    each document. The controls read pointer events, and a cancelled touch does not disturb a
//    pointer, so a quick second press still lands: only the zoom is taken away.
//
// 2. The toolbars. A browser will not enter fullscreen without a gesture, so the first touch asks
//    for it. The request goes out on pointerup, after the press it belongs to has been dispatched,
//    so the resize cannot land under the finger and steal the tap.
//
// iOS Safari has no element fullscreen at all. There the metas in the page's head are the route:
// Add to Home Screen, and it launches without chrome.
(function () {
"use strict";
const DOUBLE_TAP_MS = 350;
let lastTap = 0;

// Refused on touchend, not touchstart: that is the event Safari honours for the double-tap zoom,
// and by then the press has already reached the page as a pointer event, so no control loses a tap.
// Only this listener may touch `lastTap` — two would keep refreshing it and refuse every tap.
//
// Controls keep their clicks. Refusing the default suppresses the compatibility mouse events, and
// the join screen submits on a click: "tap the field, tap Join" quickly would lose the submit. The
// trade is deliberate — a double tap on a field or a button can still zoom, but those live only on
// the join screen, not on a panel anyone drums on. The panels' own controls are not elements the
// browser acts on, so their fast taps are refused.
const INTERACTIVE = "input,button,a,select,textarea,label";

addEventListener(
  "touchend",
  function (event) {
    const now = Date.now();
    const onControl = event.target instanceof Element && event.target.closest(INTERACTIVE) !== null;
    if (now - lastTap < DOUBLE_TAP_MS && !onControl) event.preventDefault();
    lastTap = now;
  },
  { passive: false }
);

// Pinch, and the last lever there is for it. Safari ignores `user-scalable=no` and only half honours
// `touch-action`, but it does fire its own gesture events — refusing those is what stops a zoom the
// page never asked for. The touchmove guard covers the same gesture where the events do not fire.
for (const gesture of ["gesturestart", "gesturechange", "gestureend"]) {
  addEventListener(gesture, function (event) { event.preventDefault(); }, { passive: false });
}
addEventListener(
  "touchmove",
  function (event) {
    // Two fingers are a gesture, never a play: pointer events still reach the controls, so this
    // takes the zoom and nothing else.
    if (event.touches.length > 1) event.preventDefault();
  },
  { passive: false }
);

// A zoom that gets in all the same (an accessibility setting, a pinch before the page was ready)
// can't be pinched back out, as the gestures are refused above, and a reload keeps it. So it is
// made harmless: while zoomed, the page is laid out in what is visible, where it is visible, and
// the panel fills the screen at any zoom. The transform carries the fixed join card and status
// line along. Unzoomed (an on-screen keyboard changes the visible area too), nothing is moved.
let visibleFrame = 0;
let lastWidth = 0;
let lastHeight = 0;

function followVisibleArea() {
  const view = window.visualViewport;
  const style = document.body.style;
  if (view.scale > 1.01) {
    style.position = "fixed";
    style.left = style.top = "0";
    style.width = view.width + "px";
    style.height = view.height + "px";
    style.transform = "translate(" + view.offsetLeft + "px," + view.offsetTop + "px)";
  } else {
    for (const name of ["position", "left", "top", "width", "height", "transform"]) style[name] = "";
  }
  // The panels fit themselves to the visible area's size: a zoom changes it without a `resize`.
  if (view.width !== lastWidth || view.height !== lastHeight) {
    lastWidth = view.width;
    lastHeight = view.height;
    window.dispatchEvent(new Event("resize"));
  }
}

function scheduleVisibleArea() {
  if (visibleFrame) return;
  visibleFrame = requestAnimationFrame(function () {
    visibleFrame = 0;
    followVisibleArea();
  });
}

if (window.visualViewport) {
  lastWidth = window.visualViewport.width;
  lastHeight = window.visualViewport.height;
  window.visualViewport.addEventListener("resize", scheduleVisibleArea);
  window.visualViewport.addEventListener("scroll", scheduleVisibleArea);
  followVisibleArea();
}

// iOS/iPadOS is excluded on purpose. In Safari's fullscreen, "drag down to exit" is a system
// gesture, and a downward drag is how a hand turns the Jam's encoder — so fullscreen would be left
// by playing a knob. The chrome-free route there is Add to Home Screen, which has no such gesture;
// Android and the desktop keep the request.
function appleTouch() {
  const ua = navigator.userAgent;
  if (/iPad|iPhone|iPod/.test(ua)) return true;
  // iPadOS reports itself as a Mac; touch points are what give it away.
  return navigator.platform === "MacIntel" && navigator.maxTouchPoints > 1;
}

function ask() {
  if (appleTouch()) return;
  const el = document.documentElement;
  const enter = el.requestFullscreen || el.webkitRequestFullscreen;
  if (!enter) return;
  try {
    const pending = enter.call(el);
    if (pending && pending.catch) pending.catch(function () {
      // guard: a refused fullscreen request is not an error worth reporting
    });
  } catch {
    // guard: fullscreen is a convenience; a browser that refuses keeps its toolbars
  }
}
addEventListener("pointerup", ask, { once: true, capture: true });

// 3. The way out of the toolbars on iOS, said once. Nothing a page does there removes them, and
// nobody guesses Add to Home Screen — so a browser tab on an iPad or iPhone gets one line naming
// it. Not in a launch from the home screen (there is nothing left to remove), not in a frame (the
// /both page's top document says it for its panels), and not again once it has been closed.
const HINT_KEY = "deckard-home-hint";

function homeScreenHint() {
  if (!appleTouch()) return;
  if (window.top !== window.self) return;
  if (navigator.standalone || (window.matchMedia && matchMedia("(display-mode: standalone)").matches)) return;
  try {
    if (localStorage.getItem(HINT_KEY)) return;
  } catch {
    // guard: blocked storage only means the line shows on each visit
  }
  const hint = document.createElement("button");
  hint.type = "button";
  hint.textContent = "For full screen: Share \u2192 Add to Home Screen  \u2715";
  hint.setAttribute("aria-label", "For full screen: Share, then Add to Home Screen. Tap to close.");
  hint.style.cssText =
    "position:fixed;left:50%;transform:translateX(-50%);bottom:calc(env(safe-area-inset-bottom, 0px) + 10px);" +
    "z-index:20;max-width:92vw;padding:8px 14px;border:1px solid #3a3a3a;border-radius:999px;" +
    "background:rgba(16,16,16,0.92);color:#d8d8d8;font:13px/1.2 -apple-system,system-ui,sans-serif;" +
    "white-space:nowrap;overflow:hidden;text-overflow:ellipsis;touch-action:manipulation;";
  hint.addEventListener("click", function () {
    hint.remove();
    try {
      localStorage.setItem(HINT_KEY, "1");
    } catch {
      // guard: see above
    }
  });
  document.body.appendChild(hint);
}
homeScreenHint();
})();
