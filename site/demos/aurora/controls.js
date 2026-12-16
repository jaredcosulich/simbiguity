// controls.js — binds preset tabs, Kp/E0 sliders, substorm trigger, and play/pause controls.

import { PRESET_INFO } from "./state.js";

/** Synchronizes tab aria-selected, copy, slider labels, and pause button text. */
export function syncControls(doc, state, paused) {
  const info = PRESET_INFO[state.preset] || PRESET_INFO.quiet;
  for (const btn of doc.querySelectorAll(".tabs button[data-preset]")) {
    btn.setAttribute("aria-selected", btn.dataset.preset === state.preset ? "true" : "false");
  }
  const titleEl = doc.getElementById("scene-title");
  if (titleEl) titleEl.textContent = info.title;
  const blurbEl = doc.getElementById("scene-blurb");
  if (blurbEl) blurbEl.textContent = info.blurb;
  const captionEl = doc.getElementById("scene-caption");
  if (captionEl) captionEl.textContent = info.caption;

  const kpVal = doc.getElementById("kp-val");
  if (kpVal) kpVal.textContent = `Kp ${state.kp.toFixed(1)}`;
  const e0Val = doc.getElementById("e0-val");
  if (e0Val) e0Val.textContent = `${state.e0.toFixed(2)} keV`;

  const pauseBtn = doc.getElementById("pause");
  if (pauseBtn) pauseBtn.textContent = paused ? "Resume" : "Pause";
}

/** Synchronizes range input values from state. */
export function syncInputs(doc, state) {
  const kpSlider = doc.getElementById("kp-slider");
  if (kpSlider) kpSlider.value = String(state.kp);
  const e0Slider = doc.getElementById("e0-slider");
  if (e0Slider) e0Slider.value = String(state.e0);
}

/** Attaches DOM event listeners once. */
export function bindControls(doc, handlers) {
  for (const btn of doc.querySelectorAll(".tabs button[data-preset]")) {
    btn.addEventListener("click", () => handlers.onPreset(btn.dataset.preset));
  }
  doc.getElementById("kp-slider")?.addEventListener("input", (e) => {
    handlers.onKp(Number(e.target.value));
  });
  doc.getElementById("e0-slider")?.addEventListener("input", (e) => {
    handlers.onE0(Number(e.target.value));
  });
  doc.getElementById("substorm-btn")?.addEventListener("click", () => handlers.onSubstorm());
  doc.getElementById("pause")?.addEventListener("click", () => handlers.onTogglePause());
  doc.getElementById("restart")?.addEventListener("click", () => handlers.onRestart());
}
