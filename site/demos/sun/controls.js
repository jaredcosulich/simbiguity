// controls.js — the sun demo's control panel: the place, date, haze and
// window-facing buttons and the time-of-day slider. The panel's markup is
// in index.html; this module syncs and binds it.

import { clock } from "./state.js";

/**
 * Which buttons read as pressed for `state`, keyed by state field and then
 * by the button's `data-<field>` value. Pure.
 * @param {Record<string, unknown>} state
 * @param {Record<string, readonly string[]>} choices e.g. `CHOICES` from state.js
 * @returns {Record<string, Record<string, boolean>>}
 */
export function pressedStates(state, choices) {
  const out = {};
  for (const [key, list] of Object.entries(choices)) {
    out[key] = {};
    for (const v of list) out[key][v] = state[key] === v;
  }
  return out;
}

/** Makes every choice button in `doc` show `pressed` (from `pressedStates`). */
export function syncControls(doc, pressed) {
  for (const [key, values] of Object.entries(pressed)) {
    for (const b of doc.querySelectorAll(`[data-${key}]`)) {
      b.setAttribute("aria-pressed", String(values[b.dataset[key]] === true));
    }
  }
}

/** Calls `go(change)` with the state change each choice button asks for. */
export function bindControls(doc, keys, go) {
  for (const key of keys) {
    for (const b of doc.querySelectorAll(`[data-${key}]`)) {
      b.addEventListener("click", () => go({ [key]: b.dataset[key] }));
    }
  }
}

/** Puts `hour` on the slider and its clock time in the `time` output. */
export function syncHour(slider, time, hour) {
  slider.value = String(hour);
  time.textContent = clock(hour);
}

/** Calls `go({ hour })` as the slider moves. */
export function bindHour(slider, go) {
  slider.addEventListener("input", () => go({ hour: Number(slider.value) }));
}
