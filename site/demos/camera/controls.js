// controls.js — the camera demo's control panel: exposure mode toggle,
// the three dial selects, aperture blade dial, focus distance, autofocus,
// 3D LUT grading preset, exposure/footage presets, day/night toggles, and
// the bloom checkbox.

import { formatMetered } from "./readouts.js";
import { APERTURES, BLADES, GRADINGS, ISOS, PRESETS, SHUTTERS, presetOf } from "./state.js";

export { formatMetered };

/** How each dial's values read in its select. */
export const DIAL_LABELS = Object.freeze({
  aperture: (v) => `f/${v}`,
  shutter: (v) => `1/${v} s`,
  iso: (v) => `ISO ${v}`,
  blades: (v) => (v === 0 ? "Off (0 blades)" : `${v} blades`),
});

const GRADING_LABELS = Object.freeze({
  neutral: "Neutral (identity LUT)",
  daylight: "Daylight film (32³ LUT)",
  overcast: "Overcast (32³ LUT)",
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
 * `data-preset`, `data-day` and `data-mode` values. Pure.
 * @returns {{ preset: Record<string, boolean>, day: Record<string, boolean>, mode: Record<string, boolean> }}
 */
export function pressedStates(state) {
  const current = presetOf(state);
  const preset = {};
  for (const name of Object.keys(PRESETS)) preset[name] = name === current;
  const isAp = state.mode === "aperture-priority";
  return {
    preset,
    day: { 0: !state.daylight, 1: state.daylight },
    mode: { manual: !isAp, "aperture-priority": isAp },
  };
}

/** Fills the three dial selects (plus blades and grading selects, if present) in `doc`. */
export function fillDials(doc) {
  const dials = {};
  for (const [key, values] of Object.entries(DIAL_VALUES)) {
    const sel = doc.getElementById(key);
    sel.replaceChildren(...dialOptions(values, DIAL_LABELS[key]).map((o) => new Option(o.text, o.value)));
    dials[key] = sel;
  }
  const blades = doc.getElementById("blades");
  if (blades) {
    blades.replaceChildren(...dialOptions(BLADES, DIAL_LABELS.blades).map((o) => new Option(o.text, o.value)));
  }
  const grade = doc.getElementById("grading");
  if (grade) {
    grade.replaceChildren(...GRADINGS.map((g) => new Option(GRADING_LABELS[g], g)));
  }
  return dials;
}

/** Makes every control in `doc` show `state` (and optional `metered` readout). */
export function syncControls(doc, dials, state, metered = null) {
  for (const [k, sel] of Object.entries(dials)) sel.value = String(state[k]);
  const isAp = state.mode === "aperture-priority";
  if (dials.shutter) dials.shutter.disabled = isAp;
  if (dials.iso) dials.iso.disabled = isAp;
  const pressed = pressedStates(state);
  for (const b of doc.querySelectorAll("[data-preset]")) b.setAttribute("aria-pressed", String(pressed.preset[b.dataset.preset] === true));
  for (const b of doc.querySelectorAll("[data-day]")) b.setAttribute("aria-pressed", String(pressed.day[b.dataset.day] === true));
  for (const b of (doc.querySelectorAll("[data-mode]") ?? [])) b.setAttribute("aria-pressed", String(pressed.mode[b.dataset.mode] === true));
  doc.getElementById("bloom").checked = state.bloom;
  const bladesEl = doc.getElementById("blades");
  if (bladesEl) bladesEl.value = String(state.blades ?? 9);
  const meteredEl = doc.getElementById("r-metered");
  if (meteredEl && metered) meteredEl.textContent = formatMetered(metered.shutterS, metered.iso);
  const focusEl = doc.getElementById("focus");
  if (focusEl) {
    focusEl.value = String(state.focus ?? 3.1);
    focusEl.disabled = Boolean(state.autofocus);
  }
  const focusOut = doc.getElementById("focus-out");
  if (focusOut) focusOut.textContent = `${Number(state.focus ?? 3.1).toFixed(2)} m`;
  const afEl = doc.getElementById("autofocus");
  if (afEl) afEl.checked = Boolean(state.autofocus);
  const gradeEl = doc.getElementById("grading");
  if (gradeEl) gradeEl.value = state.grading ?? "neutral";
}

/** Calls `go(change)` with the state change each control asks for. */
export function bindControls(doc, dials, go) {
  for (const [k, sel] of Object.entries(dials)) sel.addEventListener("change", () => go({ [k]: Number(sel.value) }));
  for (const b of doc.querySelectorAll("[data-preset]")) b.addEventListener("click", () => go({ ...PRESETS[b.dataset.preset] }));
  for (const b of doc.querySelectorAll("[data-day]")) b.addEventListener("click", () => go({ daylight: b.dataset.day === "1" }));
  for (const b of (doc.querySelectorAll("[data-mode]") ?? [])) b.addEventListener("click", () => go({ mode: b.dataset.mode }));
  doc.getElementById("bloom").addEventListener("change", (e) => go({ bloom: e.target.checked }));
  const bladesEl = doc.getElementById("blades");
  if (bladesEl) bladesEl.addEventListener("change", (e) => go({ blades: Number(e.target.value) }));
  const focusEl = doc.getElementById("focus");
  if (focusEl) focusEl.addEventListener("input", (e) => go({ focus: Number(e.target.value), autofocus: false }));
  const afEl = doc.getElementById("autofocus");
  if (afEl) afEl.addEventListener("change", (e) => go({ autofocus: e.target.checked }));
  const gradeEl = doc.getElementById("grading");
  if (gradeEl) gradeEl.addEventListener("change", (e) => go({ grading: e.target.value }));
}
