// controls.js — DOM event binding and control state sync for the 3D wind field demo.

import { SCENE_INFO } from "./state.js";

/** Roughness presets matching `SurfaceCover` in `simbiguity-wind`. */
export const ROUGHNESS_STOPS = Object.freeze([
  { label: "Water", z0: 0.0002 },
  { label: "Snow", z0: 0.001 },
  { label: "Short grass", z0: 0.03 },
  { label: "Tall meadow", z0: 0.10 },
  { label: "Shrubs", z0: 0.30 },
  { label: "Forest", z0: 1.0 },
  { label: "Urban", z0: 1.5 },
]);

/** Clamps wind speed to the slider's `[0, 25]` m/s range at 0.5 m/s steps. */
export function clampWindSpeed(speedMs) {
  return Math.max(0, Math.min(25, Math.round(speedMs * 2) / 2));
}

/** Formats wind speed in m/s for the slider label. */
export function formatWindSpeed(speedMs) {
  return `${speedMs.toFixed(1)} m/s`;
}

/** Wraps and rounds meteorological wind direction to `[0, 355]` degrees in 5° steps. */
export function clampWindDir(deg) {
  const wrapped = ((deg % 360) + 360) % 360;
  return (Math.round(wrapped / 5) * 5) % 360;
}

/** Formats meteorological wind-from direction with compass abbreviation. */
export function formatWindDir(deg) {
  const d = clampWindDir(deg);
  const dirs = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
  const idx = Math.round(d / 45) % 8;
  return `${d}° (${dirs[idx]})`;
}

/** Clamps aerodynamic roughness length `z₀` to `[0.0002, 2.0]` m. */
export function clampRoughness(z0) {
  return Math.max(0.0002, Math.min(2.0, Number(z0) || 0.03));
}

/** Formats aerodynamic roughness length `z₀` with matching land-cover hint. */
export function formatRoughness(z0) {
  const val = clampRoughness(z0);
  let best = ROUGHNESS_STOPS[0];
  let bestErr = Infinity;
  for (const s of ROUGHNESS_STOPS) {
    const err = Math.abs(Math.log(val) - Math.log(s.z0));
    if (err < bestErr) {
      bestErr = err;
      best = s;
    }
  }
  const num = val < 0.01 ? val.toFixed(4) : val < 0.1 ? val.toFixed(2) : val.toFixed(2);
  return `${num} m (${best.label})`;
}

/** Maps a logarithmic roughness slider value in `[-3.7, 0.3]` (`log10(z0)`) to `z0` (m). */
export function roughnessFromLogSlider(log10Val) {
  return clampRoughness(10 ** Number(log10Val));
}

/** Maps `z0` (m) to the logarithmic slider position `log10(z0)`. */
export function logSliderFromRoughness(z0) {
  return Math.log10(clampRoughness(z0));
}

export function syncControls(doc, state, paused) {
  const info = SCENE_INFO[state.scene] ?? SCENE_INFO.ridge;
  const title = doc.getElementById("scene-title");
  if (title) title.textContent = info.title;
  const blurb = doc.getElementById("scene-blurb");
  if (blurb) blurb.textContent = info.blurb;
  const caption = doc.getElementById("scene-caption");
  if (caption) caption.textContent = info.caption;

  for (const btn of doc.querySelectorAll("[data-scene]")) {
    btn.setAttribute("aria-selected", btn.dataset.scene === state.scene ? "true" : "false");
  }
  const pauseBtn = doc.getElementById("pause");
  if (pauseBtn) pauseBtn.textContent = paused ? "Play" : "Pause";
}

export function syncWindSliders(doc, speedMs, fromDeg, z0m) {
  const sSlider = doc.getElementById("speed-slider");
  const sVal = doc.getElementById("speed-val");
  if (sSlider && sVal) {
    const clamped = clampWindSpeed(speedMs);
    sSlider.value = String(clamped);
    sVal.textContent = formatWindSpeed(clamped);
  }
  const dSlider = doc.getElementById("dir-slider");
  const dVal = doc.getElementById("dir-val");
  if (dSlider && dVal) {
    const clamped = clampWindDir(fromDeg);
    dSlider.value = String(clamped);
    dVal.textContent = formatWindDir(clamped);
  }
  const rSlider = doc.getElementById("roughness-slider");
  const rVal = doc.getElementById("roughness-val");
  if (rSlider && rVal) {
    const clamped = clampRoughness(z0m);
    rSlider.value = logSliderFromRoughness(clamped).toFixed(2);
    rVal.textContent = formatRoughness(clamped);
  }
}

export function bindControls(doc, handlers) {
  for (const btn of doc.querySelectorAll("[data-scene]")) {
    btn.addEventListener("click", () => handlers.onScene(btn.dataset.scene));
  }
  const stepBtn = doc.getElementById("step-gust");
  if (stepBtn) {
    stepBtn.addEventListener("click", () => handlers.onStepSeconds(2.0));
  }
  const pauseBtn = doc.getElementById("pause");
  if (pauseBtn) {
    pauseBtn.addEventListener("click", () => handlers.onTogglePause());
  }
  const restartBtn = doc.getElementById("restart");
  if (restartBtn) {
    restartBtn.addEventListener("click", () => handlers.onRestart());
  }
  const sSlider = doc.getElementById("speed-slider");
  const sVal = doc.getElementById("speed-val");
  if (sSlider) {
    sSlider.addEventListener("input", () => {
      const v = clampWindSpeed(Number(sSlider.value));
      if (sVal) sVal.textContent = formatWindSpeed(v);
      handlers.onSpeed(v);
    });
  }
  const dSlider = doc.getElementById("dir-slider");
  const dVal = doc.getElementById("dir-val");
  if (dSlider) {
    dSlider.addEventListener("input", () => {
      const v = clampWindDir(Number(dSlider.value));
      if (dVal) dVal.textContent = formatWindDir(v);
      handlers.onDir(v);
    });
  }
  const rSlider = doc.getElementById("roughness-slider");
  const rVal = doc.getElementById("roughness-val");
  if (rSlider) {
    rSlider.addEventListener("input", () => {
      const z0 = roughnessFromLogSlider(Number(rSlider.value));
      if (rVal) rVal.textContent = formatRoughness(z0);
      handlers.onRoughness(z0);
    });
  }
}
