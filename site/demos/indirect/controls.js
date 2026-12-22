// controls.js — the indirect light demo's control panel: the chandelier
// switch, the camera shots and the effect toggles. The markup is in
// index.html; this module syncs and binds it.

import { EFFECTS } from "./state.js";

/**
 * Which buttons read as pressed for `state`, keyed by each button's
 * `data-light` / `data-shot` / `data-effect` value. Pure.
 * @param {{ shot: string, light: boolean, effects: Record<string, boolean> }} state
 * @param {readonly string[]} shots
 */
export function pressedStates(state, shots) {
  const shot = {};
  for (const s of shots) shot[s] = s === state.shot;
  const effect = {};
  for (const e of EFFECTS) effect[e] = state.effects[e] === true;
  return { light: { on: state.light, off: !state.light }, shot, effect };
}

/** Makes every button in `doc` show `pressed` (from `pressedStates`). */
export function syncControls(doc, pressed) {
  for (const b of doc.querySelectorAll("[data-light]")) b.setAttribute("aria-pressed", String(pressed.light[b.dataset.light] === true));
  for (const b of doc.querySelectorAll("[data-shot]")) b.setAttribute("aria-pressed", String(pressed.shot[b.dataset.shot] === true));
  for (const b of doc.querySelectorAll("[data-effect]")) b.setAttribute("aria-pressed", String(pressed.effect[b.dataset.effect] === true));
}

/**
 * Calls `go(change)` with the state change each button asks for. An
 * effect button flips its effect, given the current state from `now()`.
 */
export function bindControls(doc, go, now) {
  for (const b of doc.querySelectorAll("[data-light]")) b.addEventListener("click", () => go({ light: b.dataset.light === "on" }));
  for (const b of doc.querySelectorAll("[data-shot]")) b.addEventListener("click", () => go({ shot: b.dataset.shot }));
  for (const b of doc.querySelectorAll("[data-effect]")) {
    b.addEventListener("click", () => {
      const e = b.dataset.effect;
      go({ effects: { ...now().effects, [e]: !now().effects[e] } });
    });
  }
}

/**
 * Toggles the chandelier light and invalidates GI temporal reservoirs gracefully
 * (shorter SVGF/reservoir history + in-place `WGRF` light refit) instead of calling
 * a full history reset that causes a dark flash.
 */
export function applyChandelierToggle(view, exec, on, syncTrace = null, historyFrames = 3) {
  view.setLight(Boolean(on));
  exec?.invalidateGiLighting?.(historyFrames);
  if (typeof syncTrace === "function") {
    void syncTrace("refit");
  }
  return { on: Boolean(on), refitted: typeof syncTrace === "function", historyReset: false };
}
