// controls.js — DOM control visibility sync, step-dt selection, and event
// bindings for the Soap Films & Bubbles studio.

import { SCENE_INFO } from "./state.js";

export const BUBBLE_STEP_DT = 0.65;
export const FOAM_STEP_DT = 0.16;
export const MESH_STEP_DT = 0.08;

/** Returns the simulation timestep (s) for live playback of `scene`. */
export function stepDtForScene(scene) {
  if (scene === "bubble") return BUBBLE_STEP_DT;
  if (scene === "foam") return FOAM_STEP_DT;
  return MESH_STEP_DT;
}

/** Synchronises active scene buttons, control panel visibility, and slider outputs. */
export function syncSceneUi(doc, state, paused) {
  for (const btn of doc.querySelectorAll("[data-scene]")) {
    btn.setAttribute("aria-pressed", String(btn.dataset.scene === state.scene));
  }
  const caption = doc.getElementById("scene-caption");
  if (caption) caption.textContent = SCENE_INFO[state.scene].caption;

  const bubbleCtrl = doc.getElementById("bubble-controls");
  if (bubbleCtrl) bubbleCtrl.hidden = state.scene !== "bubble";
  const catCtrl = doc.getElementById("catenoid-controls");
  if (catCtrl) catCtrl.hidden = state.scene !== "catenoid";

  const ratioEl = doc.getElementById("ratio");
  const ratioOut = doc.getElementById("ratio-out");
  if (ratioEl) ratioEl.value = String(state.ratio);
  if (ratioOut) ratioOut.textContent = state.ratio.toFixed(2);

  const evapEl = doc.getElementById("evap");
  const evapOut = doc.getElementById("evap-out");
  if (evapEl) evapEl.value = String(state.evap);
  if (evapOut) evapOut.textContent = `${state.evap.toFixed(1)} nm/s`;

  const pauseBtn = doc.getElementById("toggle-pause");
  if (pauseBtn) {
    pauseBtn.setAttribute("aria-pressed", String(paused));
    pauseBtn.textContent = paused ? "Resume" : "Pause";
  }
}

/** Wires all DOM control buttons and sliders to controller callback handlers. */
export function bindFilmControls(doc, handlers) {
  for (const btn of doc.querySelectorAll("[data-scene]")) {
    btn.addEventListener("click", () => {
      const next = btn.dataset.scene;
      if (next) handlers.onSceneChange(next);
    });
  }

  const ratioEl = doc.getElementById("ratio");
  if (ratioEl) {
    ratioEl.addEventListener("input", () => {
      const r = Number(ratioEl.value);
      const out = doc.getElementById("ratio-out");
      if (out) out.textContent = r.toFixed(2);
      handlers.onRatioInput(r);
    });
  }

  const evapEl = doc.getElementById("evap");
  if (evapEl) {
    evapEl.addEventListener("input", () => {
      const v = Number(evapEl.value);
      const out = doc.getElementById("evap-out");
      if (out) out.textContent = `${v.toFixed(1)} nm/s`;
      handlers.onEvapInput(v);
    });
  }

  const blowBtn = doc.getElementById("blow-fresh");
  if (blowBtn) blowBtn.addEventListener("click", handlers.onBlowFresh);

  const popBtn = doc.getElementById("pop-bubble");
  if (popBtn) popBtn.addEventListener("click", handlers.onPopBubble);

  const pauseBtn = doc.getElementById("toggle-pause");
  if (pauseBtn) pauseBtn.addEventListener("click", handlers.onTogglePause);

  const resetBtn = doc.getElementById("reset-view");
  if (resetBtn) resetBtn.addEventListener("click", handlers.onResetView);
}
