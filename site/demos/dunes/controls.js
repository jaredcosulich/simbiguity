// controls.js — DOM event binding and control synchronization for the 3D dunes demo.

import { SCENE_INFO } from "./state.js";

/** Clamps friction velocity u* to `[0.00, 0.80]` m/s in 0.01 m/s steps. */
export function clampUStar(uStar) {
  return Math.max(0, Math.min(0.8, Math.round(Number(uStar) * 100) / 100));
}

/** Formats friction velocity u* in m/s for slider labels. */
export function formatUStar(uStar) {
  return `${clampUStar(uStar).toFixed(2)} m/s`;
}

/** Wraps and rounds meteorological wind-from direction to `[0, 355]` in 5° steps. */
export function clampWindDir(deg) {
  const wrapped = ((Number(deg) % 360) + 360) % 360;
  return (Math.round(wrapped / 5) * 5) % 360;
}

/** Formats meteorological wind-from direction with compass abbreviation. */
export function formatWindDir(deg) {
  const d = clampWindDir(deg);
  const dirs = ["N", "NE", "E", "SE", "S", "SW", "W", "NW"];
  const idx = Math.round(d / 45) % 8;
  return `${d}° (${dirs[idx]})`;
}

export function syncControls(doc, state, paused) {
  const info = SCENE_INFO[state.scene] ?? SCENE_INFO.barchans;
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

export function syncInputs(doc, uStar, fromDeg, material) {
  const uSlider = doc.getElementById("ustar-slider");
  const uVal = doc.getElementById("ustar-val");
  if (uSlider && uVal) {
    const clamped = clampUStar(uStar);
    uSlider.value = clamped.toFixed(2);
    uVal.textContent = formatUStar(clamped);
  }
  const dSlider = doc.getElementById("dir-slider");
  const dVal = doc.getElementById("dir-val");
  if (dSlider && dVal) {
    const clamped = clampWindDir(fromDeg);
    dSlider.value = String(clamped);
    dVal.textContent = formatWindDir(clamped);
  }
  const matSelect = doc.getElementById("material-select");
  if (matSelect) {
    matSelect.value = material;
  }
}

export function bindControls(doc, handlers) {
  for (const btn of doc.querySelectorAll("[data-scene]")) {
    btn.addEventListener("click", () => handlers.onScene(btn.dataset.scene));
  }
  const stepBtn = doc.getElementById("step-hours");
  if (stepBtn) {
    stepBtn.addEventListener("click", () => handlers.onStepHours(6.0));
  }
  const flipBtn = doc.getElementById("flip-wind");
  if (flipBtn) {
    flipBtn.addEventListener("click", () => handlers.onFlipWind());
  }
  const pauseBtn = doc.getElementById("pause");
  if (pauseBtn) {
    pauseBtn.addEventListener("click", () => handlers.onTogglePause());
  }
  const restartBtn = doc.getElementById("restart");
  if (restartBtn) {
    restartBtn.addEventListener("click", () => handlers.onRestart());
  }
  const uSlider = doc.getElementById("ustar-slider");
  const uVal = doc.getElementById("ustar-val");
  if (uSlider) {
    uSlider.addEventListener("input", () => {
      const v = clampUStar(uSlider.value);
      if (uVal) uVal.textContent = formatUStar(v);
      handlers.onUStar(v);
    });
  }
  const dSlider = doc.getElementById("dir-slider");
  const dVal = doc.getElementById("dir-val");
  if (dSlider) {
    dSlider.addEventListener("input", () => {
      const v = clampWindDir(dSlider.value);
      if (dVal) dVal.textContent = formatWindDir(v);
      handlers.onDir(v);
    });
  }
  const matSelect = doc.getElementById("material-select");
  if (matSelect) {
    matSelect.addEventListener("change", () => {
      handlers.onMaterial(matSelect.value);
    });
  }
}
