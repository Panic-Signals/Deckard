(function () {
"use strict";
// One page, both panels: each frame runs its panel's own single page in its own
// document, so the panel scripts never meet. This page only aims the frames and,
// without a token, takes the linked code once for both.
// Both panels render at the same size: the tables share a width but the MK3 is
// taller, so the Jam frame carries a vertical match factor (the user approved a
// Both panels render at the same size: the tables share a width but the MK3 is
// taller (1382 vs jam 613.4x2.2 = 1349.48), so the Jam frame carries a vertical
// match factor (the user approved a small stretch over mismatched panels).
const VSCALE = 1382 / 1349.48;
function frameSrc(port, token, extra) {
  return location.protocol + "//" + location.hostname + ":" + port + "/?t=" + encodeURIComponent(token) + extra;
}
function showPanels(token, sib) {
  // Fixed order, Jam then MK3: BOTH_OWN (the panel that served this page) tells
  // which port is which.
  const jamPort = window.BOTH_OWN === "mk3" ? sib : location.port;
  const mk3Port = window.BOTH_OWN === "mk3" ? location.port : sib;
  document.getElementById("frame-jam").src = frameSrc(jamPort, token, "&vscale=" + VSCALE);
  document.getElementById("frame-mk3").src = frameSrc(mk3Port, token, "");
  document.getElementById("both").hidden = false;
}
function prettyCode(token) {
  const digits = token.replace(/\s+/g, "");
  return /^[0-9]{6}$/.test(digits) ? digits.slice(0, 3) + " " + digits.slice(3) : token;
}
const params = new URLSearchParams(location.search);
const token = params.get("t");
const sib = params.get("sib");
if (token !== null && token !== "" && sib !== null && sib !== "") {
  showPanels(token, sib);
} else {
  if (sib !== null && sib !== "") document.getElementById("join-sib").hidden = true;
  if (token !== null && token !== "") document.getElementById("join-code").value = prettyCode(token);
  document.getElementById("join").hidden = false;
  document.getElementById("join-form").addEventListener("submit", (e) => {
    e.preventDefault();
    const code = document.getElementById("join-code").value.replace(/\s+/g, "");
    if (code === "") return;
    let search = "?t=" + encodeURIComponent(code);
    const sibField = document.getElementById("join-sib");
    const sibTyped = sib !== null && sib !== "" ? sib : sibField.value.replace(/\s+/g, "");
    if (sibTyped === "") {
      document.getElementById("join-error").textContent = "The sibling port is on the laptop's Tablet View window.";
      return;
    }
    location.search = search + "&sib=" + encodeURIComponent(sibTyped);
  });
}
})();
