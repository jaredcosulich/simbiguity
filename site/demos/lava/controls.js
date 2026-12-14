// controls.js — DOM event binding and control synchronization for the 3D lava demo.

import { SCENE_INFO } from "./state.js";

/** Clamps effusion rate to `[0, 40]` m³/s integers. */
export function clampEffusion(rate) {
  return Math.max(0, Math.min(40, Math.round(Number(rate))));
}

/** Clamps eruption temperature to `[1220, 1470]` K in 5 K steps. */
export function clampTemp(tempK) {
  return Math.max(1220, Math.min(1470, Math.round(Number(tempK) / 5) * 5));
}

export function syncControls(doc, state, paused) {
  const info = SCENE_INFO[state.scene] ?? SCENE_INFO.channel;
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

  const ventBtn = doc.getElementById("toggle-vent");
  if (ventBtn) ventBtn.textContent = state.effusion > 0 ? "Shut off vent" : "Reopen vent";

  const lavaSelect = doc.getElementById("lava-select");
  if (lavaSelect) {
    lavaSelect.disabled = state.scene === "compare";
  }
}

export function syncInputs(doc, effusion, temp, lava) {
  const eSlider = doc.getElementById("effusion-slider");
  const eVal = doc.getElementById("effusion-val");
  if (eSlider && eVal) {
    const c = clampEffusion(effusion);
    eSlider.value = String(c);
    eVal.textContent = `${c} m³/s`;
  }
  const tSlider = doc.getElementById("temp-slider");
  const tVal = doc.getElementById("temp-val");
  if (tSlider && tVal) {
    const c = clampTemp(temp);
    tSlider.value = String(c);
    tVal.textContent = `${c} K`;
  }
  const lavaSelect = doc.getElementById("lava-select");
  if (lavaSelect) {
    lavaSelect.value = lava;
  }
}

export function bindControls(doc, handlers) {
  for (const btn of doc.querySelectorAll("[data-scene]")) {
    btn.addEventListener("click", () => handlers.onScene(btn.dataset.scene));
  }
  const stepBtn = doc.getElementById("step-time");
  if (stepBtn) {
    stepBtn.addEventListener("click", () => handlers.onStepTime(60.0));
  }
  const ventBtn = doc.getElementById("toggle-vent");
  if (ventBtn) {
    ventBtn.addEventListener("click", () => handlers.onToggleVent());
  }
  const pauseBtn = doc.getElementById("pause");
  if (pauseBtn) {
    pauseBtn.addEventListener("click", () => handlers.onTogglePause());
  }
  const restartBtn = doc.getElementById("restart");
  if (restartBtn) {
    restartBtn.addEventListener("click", () => handlers.onRestart());
  }
  const eSlider = doc.getElementById("effusion-slider");
  const eVal = doc.getElementById("effusion-val");
  if (eSlider) {
    eSlider.addEventListener("input", () => {
      const v = clampEffusion(eSlider.value);
      if (eVal) eVal.textContent = `${v} m³/s`;
      handlers.onEffusion(v);
    });
  }
  const tSlider = doc.getElementById("temp-slider");
  const tVal = doc.getElementById("temp-val");
  if (tSlider) {
    tSlider.addEventListener("input", () => {
      const v = clampTemp(tSlider.value);
      if (tVal) tVal.textContent = `${v} K`;
      handlers.onTemp(v);
    });
  }
  const lavaSelect = doc.getElementById("lava-select");
  if (lavaSelect) {
    lavaSelect.addEventListener("change", () => handlers.onLava(lavaSelect.value));
  }
}
