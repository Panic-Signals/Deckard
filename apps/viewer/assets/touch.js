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

// A control the browser itself acts on — a field, a button, a link — must keep its click: refusing
// the default suppresses the compatibility mouse events, `click` among them, so a quick second tap
// on Join would do nothing. The panel's own surfaces read pointer events and lose nothing.
const INTERACTIVE = "input,button,a,select,textarea,label";

addEventListener(
  "touchstart",
  function (event) {
    const now = Date.now();
    const onControl = event.target instanceof Element && event.target.closest(INTERACTIVE) !== null;
    if (now - lastTap < DOUBLE_TAP_MS && !onControl) event.preventDefault();
    lastTap = now;
  },
  { passive: false }
);

function ask() {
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
})();
