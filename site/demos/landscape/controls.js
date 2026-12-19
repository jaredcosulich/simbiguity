// controls.js — Control panel state sync and event binding for the outdoor
// landscape demo.

import { formatHour } from "./readouts.js";
import { CHOICES, clampHour, clampRain, clampTurbidity } from "./state.js";

/**
 * Pressed states for the landscape demo's toggle buttons, pure.
 * @param {{ view: string, world: string, rings: boolean }} state
 */
export function pressedStates(state) {
  const view = {};
  for (const v of CHOICES.view) view[v] = v === state.view;
  const world = {};
  for (const w of CHOICES.world) world[w] = w === state.world;
  return {
    view,
    world,
    rings: Boolean(state.rings),
    crosshairHidden: state.view !== "walk" && state.view !== "path",
  };
}

/** Syncs all landscape control panel elements in `doc` to `state`. */
export function syncControls(doc, state) {
  const pressed = pressedStates(state);
  const hourSlider = doc.getElementById("hour");
  const hourOut = doc.getElementById("hour-out");
  const turbSlider = doc.getElementById("turbidity");
  const turbOut = doc.getElementById("turbidity-out");
  const rainSlider = doc.getElementById("rain");
  const rainOut = doc.getElementById("rain-out");
  const ringsBtn = doc.getElementById("rings-toggle");
  const crosshair = doc.getElementById("crosshair");

  if (hourSlider) hourSlider.value = String(state.hour);
  if (hourOut) hourOut.textContent = formatHour(state.hour);
  if (turbSlider) turbSlider.value = String(state.turbidity);
  if (turbOut) turbOut.textContent = state.turbidity.toFixed(1);
  if (rainSlider && state.rain !== undefined) rainSlider.value = String(state.rain);
  if (rainOut && state.rain !== undefined) rainOut.textContent = `${Math.round(state.rain * 100)}%`;
  if (ringsBtn) ringsBtn.setAttribute("aria-pressed", String(pressed.rings));
  if (crosshair) crosshair.hidden = pressed.crosshairHidden;

  for (const b of doc.querySelectorAll("[data-view]")) {
    b.setAttribute("aria-pressed", String(pressed.view[b.dataset.view] === true));
  }
  for (const b of doc.querySelectorAll("[data-world]")) {
    b.setAttribute("aria-pressed", String(pressed.world[b.dataset.world] === true));
  }
}

/**
 * Wires every landscape control in `doc`. Calls `onPatch(patch)` with partial
 * state changes, `onToggleRings()` on the debug rings button, and `onReset()`
 * on the reset button.
 */
export function bindControls(doc, onPatch, onToggleRings, onReset) {
  const hourSlider = doc.getElementById("hour");
  const turbSlider = doc.getElementById("turbidity");
  const rainSlider = doc.getElementById("rain");
  const ringsBtn = doc.getElementById("rings-toggle");
  const resetBtn = doc.getElementById("reset");

  if (hourSlider) {
    hourSlider.addEventListener("input", () => onPatch({ hour: clampHour(Number(hourSlider.value)) }));
  }
  if (turbSlider) {
    turbSlider.addEventListener("input", () => onPatch({ turbidity: clampTurbidity(Number(turbSlider.value)) }));
  }
  if (rainSlider) {
    rainSlider.addEventListener("input", () => onPatch({ rain: clampRain(Number(rainSlider.value)) }));
  }
  for (const b of doc.querySelectorAll("[data-preset-hour]")) {
    b.addEventListener("click", () => onPatch({ hour: clampHour(Number(b.dataset.presetHour)) }));
  }
  for (const b of doc.querySelectorAll("[data-view]")) {
    b.addEventListener("click", () => onPatch({ view: b.dataset.view }));
  }
  for (const b of doc.querySelectorAll("[data-world]")) {
    b.addEventListener("click", () => onPatch({ world: b.dataset.world }));
  }
  if (ringsBtn) ringsBtn.addEventListener("click", () => onToggleRings());
  if (resetBtn) resetBtn.addEventListener("click", () => onReset());
}
