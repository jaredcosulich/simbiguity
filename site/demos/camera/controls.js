// controls.js — the camera demo's control panel: the three dial selects,
// the "expose for…" and day/night toggles, and the bloom checkbox. The
// panel's markup is in index.html; this module fills, syncs and binds it.

import { APERTURES, ISOS, PRESETS, SHUTTERS, presetOf } from "./state.js";

/** How each dial's values read in its select. */
export const DIAL_LABELS = Object.freeze({
  aperture: (v) => `f/${v}`,
  shutter: (v) => `1/${v} s`,
  iso: (v) => `ISO ${v}`,
});

const DIAL_VALUES = Object.freeze({ aperture: APERTURES, shutter: SHUTTERS, iso: ISOS });

/**
 * The options of one dial's select, as text and value. Pure.
 * @param {readonly number[]} values
 * @param {(v: number) => string} label
 * @returns {{ text: string, value: string }[]}
 */
export function dialOptions(values, label) {
  return values.map((v) => ({ text: label(v), value: String(v) }));
}

/**
 * Which toggle buttons read as pressed for `state`, keyed by the button's
 * `data-preset` / `data-day` value. Pure.
 * @returns {{ preset: Record<string, boolean>, day: Record<string, boolean> }}
 */
export function pressedStates(state) {
  const current = presetOf(state);
  const preset = {};
  for (const name of Object.keys(PRESETS)) preset[name] = name === current;
  return { preset, day: { 0: !state.daylight, 1: state.daylight } };
}

/** Fills the three dial selects in `doc`; returns them keyed by dial. */
export function fillDials(doc) {
  const dials = {};
  for (const [key, values] of Object.entries(DIAL_VALUES)) {
    const sel = doc.getElementById(key);
    sel.replaceChildren(...dialOptions(values, DIAL_LABELS[key]).map((o) => new Option(o.text, o.value)));
    dials[key] = sel;
  }
  return dials;
}

/** Makes every control in `doc` show `state`. */
export function syncControls(doc, dials, state) {
  for (const [k, sel] of Object.entries(dials)) sel.value = String(state[k]);
  const pressed = pressedStates(state);
  for (const b of doc.querySelectorAll("[data-preset]")) b.setAttribute("aria-pressed", String(pressed.preset[b.dataset.preset] === true));
  for (const b of doc.querySelectorAll("[data-day]")) b.setAttribute("aria-pressed", String(pressed.day[b.dataset.day] === true));
  doc.getElementById("bloom").checked = state.bloom;
}

/** Calls `go(change)` with the state change each control asks for. */
export function bindControls(doc, dials, go) {
  for (const [k, sel] of Object.entries(dials)) sel.addEventListener("change", () => go({ [k]: Number(sel.value) }));
  for (const b of doc.querySelectorAll("[data-preset]")) b.addEventListener("click", () => go({ ...PRESETS[b.dataset.preset] }));
  for (const b of doc.querySelectorAll("[data-day]")) b.addEventListener("click", () => go({ daylight: b.dataset.day === "1" }));
  doc.getElementById("bloom").addEventListener("change", (e) => go({ bloom: e.target.checked }));
}
