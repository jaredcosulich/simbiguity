// controls.js — tab selection, liquid buttons, speed/pause/restart controls
// and room-air sliders for the moisture demo.

import { LIQUID_SLUGS, SCENE_INFO, SCENE_SLUGS } from "./state.js";

/**
 * Computes pressed/selected states and text labels for the controls panel. Pure.
 * @param {{ scene: string, liquid: string, speed: number }} state
 * @param {boolean} paused
 */
export function controlStates(state, paused) {
  const scenes = {};
  for (const s of SCENE_SLUGS) scenes[s] = s === state.scene;
  const liquids = {};
  for (const l of LIQUID_SLUGS) liquids[l] = l === state.liquid;
  const info = SCENE_INFO[state.scene] || SCENE_INFO.cloth;
  return {
    scenes,
    liquids,
    title: info.title,
    blurb: info.blurb,
    caption: info.caption,
    showPlasterLabels: state.scene === "plaster",
    speedValue: String(state.speed),
    pauseLabel: paused ? "Resume" : "Pause",
  };
}

/**
 * Formats rounded room-air slider values and display labels. Pure.
 * @param {number} tempC
 * @param {number} rhPct
 */
export function airLabels(tempC, rhPct) {
  const t = Math.round(tempC);
  const rh = Math.round(rhPct);
  return {
    tempValue: String(t),
    rhValue: String(rh),
    tempText: `${t} °C`,
    rhText: `${rh} %`,
  };
}

/** Synchronizes tabs, liquid buttons, headings, speed and pause label in `doc`. */
export function syncControls(doc, state, paused) {
  const ui = controlStates(state, paused);
  for (const btn of doc.querySelectorAll("[data-scene]")) {
    btn.setAttribute("aria-selected", String(ui.scenes[btn.dataset.scene] === true));
  }
  for (const btn of doc.querySelectorAll("[data-liquid]")) {
    btn.setAttribute("aria-pressed", String(ui.liquids[btn.dataset.liquid] === true));
  }
  doc.getElementById("scene-title").textContent = ui.title;
  doc.getElementById("scene-blurb").textContent = ui.blurb;
  doc.getElementById("scene-caption").textContent = ui.caption;
  doc.getElementById("plaster-labels").hidden = !ui.showPlasterLabels;
  doc.getElementById("speed").value = ui.speedValue;
  doc.getElementById("pause").textContent = ui.pauseLabel;
}

/** Updates room temperature and relative humidity sliders and labels in `doc`. */
export function syncAirSliders(doc, tempC, rhPct) {
  const labels = airLabels(tempC, rhPct);
  doc.getElementById("temp-slider").value = labels.tempValue;
  doc.getElementById("rh-slider").value = labels.rhValue;
  doc.getElementById("temp-val").textContent = labels.tempText;
  doc.getElementById("rh-val").textContent = labels.rhText;
}

/**
 * Attaches click/change/input listeners for all controls in `doc`.
 * @param {Document} doc
 * @param {{
 *   onScene: (scene: string) => void,
 *   onLiquid: (liquid: string) => void,
 *   onDripCentre: () => void,
 *   onSpeed: (speed: number) => void,
 *   onTogglePause: () => void,
 *   onRestart: () => void,
 *   onAir: (tempC: number, rhPct: number) => void,
 * }} handlers
 */
export function bindControls(doc, handlers) {
  for (const btn of doc.querySelectorAll("[data-scene]")) {
    btn.addEventListener("click", () => handlers.onScene(btn.dataset.scene));
  }
  for (const btn of doc.querySelectorAll("[data-liquid]")) {
    btn.addEventListener("click", () => handlers.onLiquid(btn.dataset.liquid));
  }
  doc.getElementById("drip-now").addEventListener("click", () => handlers.onDripCentre());
  const speedSelect = doc.getElementById("speed");
  speedSelect.addEventListener("change", () => handlers.onSpeed(Number(speedSelect.value) || 10));
  doc.getElementById("pause").addEventListener("click", () => handlers.onTogglePause());
  doc.getElementById("restart").addEventListener("click", () => handlers.onRestart());

  const tempSlider = doc.getElementById("temp-slider");
  const rhSlider = doc.getElementById("rh-slider");
  const applyAir = () => {
    const temp = Number(tempSlider.value);
    const rh = Number(rhSlider.value);
    syncAirSliders(doc, temp, rh);
    handlers.onAir(temp, rh);
  };
  tempSlider.addEventListener("input", applyAir);
  rhSlider.addEventListener("input", applyAir);
}
