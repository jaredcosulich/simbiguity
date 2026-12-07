// controls.js — the "camera obscura" demo's control panel: the hole and
// screen sliders, the best-hole button, the sky and the eyes buttons. The markup is
// in index.html; this module syncs and binds it.

import { holeFromSlider, screenFromSlider, sliderFromHole } from "./state.js";

/** Which sky buttons read as pressed for `state`. Pure. */
export function pressedSkies(state, skies) {
  const out = {};
  for (const s of skies) out[s] = s === state.sky;
  return out;
}

/** Makes every control in `doc` match `state` (`pressed` from `pressedSkies`). */
export function syncControls(doc, state, pressed) {
  for (const b of doc.querySelectorAll("[data-sky]")) {
    b.setAttribute("aria-pressed", String(pressed[b.dataset.sky] === true));
  }
  for (const b of doc.querySelectorAll("[data-eyes]")) {
    b.setAttribute("aria-pressed", String((b.dataset.eyes === "adjusted") === state.adjusted));
  }
  const hole = doc.getElementById("hole");
  if (hole) hole.value = String(sliderFromHole(state.holeMm));
  const screen = doc.getElementById("screen");
  if (screen) screen.value = String(state.screenM);
}

/**
 * Calls `go(change)` with the state change each control asks for;
 * `best()` gives the sharpest hole (mm) for the current screen.
 */
export function bindControls(doc, go, best) {
  for (const b of doc.querySelectorAll("[data-sky]")) b.addEventListener("click", () => go({ sky: b.dataset.sky }));
  for (const b of doc.querySelectorAll("[data-eyes]")) b.addEventListener("click", () => go({ adjusted: b.dataset.eyes === "adjusted" }));
  const hole = doc.getElementById("hole");
  hole?.addEventListener("input", () => go({ holeMm: holeFromSlider(hole.value) }));
  const screen = doc.getElementById("screen");
  screen?.addEventListener("input", () => go({ screenM: screenFromSlider(screen.value) }));
  doc.getElementById("best")?.addEventListener("click", () => go({ holeMm: Number(best().toPrecision(3)) }));
}
