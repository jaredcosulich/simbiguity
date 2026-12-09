// controls.js — DOM event binding and control state sync for the winter garden demo.

import { SCENE_INFO } from "./state.js";

/** Clamps and rounds air temperature to the slider's `[-20, 12]` °C range. */
export function clampTemp(tempC) {
  return Math.max(-20, Math.min(12, Math.round(tempC)));
}

/** Formats a signed whole-degree Celsius label for the temperature slider. */
export function formatTemp(tempC) {
  return `${tempC >= 0 ? "+" : ""}${tempC} °C`;
}

/** Clamps and snaps precipitation rate to 0.5 mm/h steps in `[0, 8]`. */
export function clampPrecip(mmPerH) {
  return Math.max(0, Math.min(8, Math.round(mmPerH * 2) / 2));
}

/** Formats precipitation rate in mm/h for the slider label. */
export function formatPrecip(mmPerH) {
  return `${mmPerH.toFixed(1)} mm/h`;
}

export function syncControls(doc, state, paused) {
  const info = SCENE_INFO[state.scene];
  const title = doc.getElementById("scene-title");
  if (title) title.textContent = info.title;
  const blurb = doc.getElementById("scene-blurb");
  if (blurb) blurb.textContent = info.blurb;
  const caption = doc.getElementById("scene-caption");
  if (caption) caption.textContent = info.caption;

  for (const btn of doc.querySelectorAll("[data-scene]")) {
    btn.setAttribute("aria-selected", btn.dataset.scene === state.scene ? "true" : "false");
  }
  const speedEl = doc.getElementById("speed");
  if (speedEl) speedEl.value = String(state.speed);
  const pauseBtn = doc.getElementById("pause");
  if (pauseBtn) pauseBtn.textContent = paused ? "Play" : "Pause";
}

export function syncWeatherSliders(doc, tempC, precipMmH) {
  const tSlider = doc.getElementById("temp-slider");
  const tVal = doc.getElementById("temp-val");
  if (tSlider && tVal) {
    const clamped = clampTemp(tempC);
    tSlider.value = String(clamped);
    tVal.textContent = formatTemp(clamped);
  }
  const pSlider = doc.getElementById("precip-slider");
  const pVal = doc.getElementById("precip-val");
  if (pSlider && pVal) {
    const clamped = clampPrecip(precipMmH);
    pSlider.value = String(clamped);
    pVal.textContent = formatPrecip(clamped);
  }
}

export function bindControls(doc, handlers) {
  for (const btn of doc.querySelectorAll("[data-scene]")) {
    btn.addEventListener("click", () => handlers.onScene(btn.dataset.scene));
  }
  const speedEl = doc.getElementById("speed");
  if (speedEl) {
    speedEl.addEventListener("change", () => handlers.onSpeed(Number(speedEl.value)));
  }
  const stepDayBtn = doc.getElementById("step-day");
  if (stepDayBtn) {
    stepDayBtn.addEventListener("click", () => handlers.onStepHours(24));
  }
  const pauseBtn = doc.getElementById("pause");
  if (pauseBtn) {
    pauseBtn.addEventListener("click", () => handlers.onTogglePause());
  }
  const restartBtn = doc.getElementById("restart");
  if (restartBtn) {
    restartBtn.addEventListener("click", () => handlers.onRestart());
  }
  const tSlider = doc.getElementById("temp-slider");
  const tVal = doc.getElementById("temp-val");
  if (tSlider) {
    tSlider.addEventListener("input", () => {
      const v = Number(tSlider.value);
      if (tVal) tVal.textContent = formatTemp(v);
      handlers.onTemp(v);
    });
  }
  const pSlider = doc.getElementById("precip-slider");
  const pVal = doc.getElementById("precip-val");
  if (pSlider) {
    pSlider.addEventListener("input", () => {
      const v = Number(pSlider.value);
      if (pVal) pVal.textContent = formatPrecip(v);
      handlers.onPrecip(v);
    });
  }
}
