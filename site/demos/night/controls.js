// controls.js — the "night vision" demo's control panel: the mode buttons,
// the dimmer, the lamp and the eye/camera switch. The markup is in
// index.html; this module syncs and binds it.

import { luxFromSlider, sliderFromLux } from "./state.js";

/**
 * Which buttons read as pressed for `state`, and which control groups
 * show, keyed by the button's `data-*` value. Pure.
 * @param {{ mode: string, lamp: boolean, vision: boolean }} state
 * @param {readonly string[]} modes
 */
export function pressedStates(state, modes) {
  const mode = {};
  for (const m of modes) mode[m] = m === state.mode;
  return {
    mode,
    lamp: { on: state.lamp, off: !state.lamp },
    vision: { on: state.vision, off: !state.vision },
    show: { dimmer: state.mode === "chart", lamp: state.mode === "lamp", walk: state.mode === "hall" },
  };
}

/** Makes every control in `doc` match `pressed` (from `pressedStates`) and the slider match `lux`. */
export function syncControls(doc, pressed, lux) {
  for (const key of ["mode", "lamp", "vision"]) {
    for (const b of doc.querySelectorAll(`[data-${key}]`)) {
      b.setAttribute("aria-pressed", String(pressed[key][b.dataset[key]] === true));
    }
  }
  for (const g of doc.querySelectorAll("[data-show]")) g.hidden = pressed.show[g.dataset.show] !== true;
  const slider = doc.getElementById("lux");
  if (slider) slider.value = String(sliderFromLux(lux));
}

/** Calls `go(change)` with the state change each control asks for. */
export function bindControls(doc, go) {
  for (const b of doc.querySelectorAll("[data-mode]")) b.addEventListener("click", () => go({ mode: b.dataset.mode, t: null }));
  for (const b of doc.querySelectorAll("[data-lamp]")) b.addEventListener("click", () => go({ lamp: b.dataset.lamp === "on" }));
  for (const b of doc.querySelectorAll("[data-vision]")) b.addEventListener("click", () => go({ vision: b.dataset.vision === "on" }));
  for (const b of doc.querySelectorAll("[data-walk]")) b.addEventListener("click", () => go({ t: null, restart: Date.now() }));
  const slider = doc.getElementById("lux");
  slider?.addEventListener("input", () => go({ lux: luxFromSlider(slider.value) }));
}
