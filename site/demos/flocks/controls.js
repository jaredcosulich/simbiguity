// controls.js — scene tabs, predator mode buttons, pause/restart controls
// and noise/wind sliders for the Flocks and Schools demo.

import { SCENE_META, SCENE_SLUGS } from "./state.js";

/**
 * Computes pressed/selected states, visibility flags and formatted labels
 * for the controls panel. Pure.
 * @param {{ scene: string, noise: number, wind: number }} state
 * @param {{ paused: boolean, predatorActive: boolean, steerMode: boolean }} ui
 */
export function controlStates(state, ui) {
  const scene = Object.hasOwn(SCENE_META, state.scene) ? state.scene : "murmuration";
  const meta = SCENE_META[scene];
  const hasPredator = scene === "murmuration" || scene === "sardines";
  const scenes = {};
  for (const s of SCENE_SLUGS) scenes[s] = s === scene;

  return {
    scenes,
    title: meta.title,
    blurb: meta.blurb,
    hint: meta.hint,
    predLabel: meta.predLabel,
    plotTitle: meta.plotTitle,
    plotCaption: meta.plotCaption,
    firstLegend: meta.firstLegend,
    secondLegend: meta.secondLegend,
    showPredator: hasPredator,
    predPursuePressed: ui.predatorActive && !ui.steerMode,
    predSteerPressed: ui.predatorActive && ui.steerMode,
    predOffPressed: !ui.predatorActive,
    showNoise: scene !== "single",
    noiseMax: scene === "vicsek" ? "6.283" : "1.5",
    noiseValue: String(state.noise),
    noiseText: scene === "vicsek" ? `${state.noise.toFixed(2)} rad` : `${state.noise.toFixed(2)}`,
    showWind: scene === "murmuration",
    windValue: String(state.wind),
    windText: `${state.wind.toFixed(2)}×`,
    pauseLabel: ui.paused ? "Resume" : "Pause",
  };
}

/** Synchronizes tabs, predator controls, sliders, titles and pause label in `doc`. */
export function syncControls(doc, state, ui) {
  const view = controlStates(state, ui);
  doc.getElementById("scene-title").textContent = view.title;
  doc.getElementById("scene-blurb").textContent = view.blurb;
  doc.getElementById("scene-hint").textContent = view.hint;
  doc.getElementById("pred-pursue").textContent = view.predLabel;
  const plotTitle = doc.getElementById("plot-title");
  if (plotTitle) plotTitle.textContent = view.plotTitle;
  const plotCaption = doc.getElementById("plot-caption");
  if (plotCaption) plotCaption.textContent = view.plotCaption;
  const legendFirst = doc.getElementById("legend-first");
  if (legendFirst) {
    legendFirst.innerHTML =
      `<i class="swatch" style="background:#298fe0"></i>${view.firstLegend}`;
  }
  doc.getElementById("legend-second").innerHTML =
    `<i class="swatch" style="background:#d97329"></i>${view.secondLegend}`;

  for (const tab of doc.querySelectorAll(".tabs button[data-scene]")) {
    tab.setAttribute("aria-selected", String(view.scenes[tab.dataset.scene] === true));
  }

  doc.getElementById("predator-controls").hidden = !view.showPredator;
  doc.getElementById("pred-pursue").setAttribute("aria-pressed", String(view.predPursuePressed));
  doc.getElementById("pred-steer").setAttribute("aria-pressed", String(view.predSteerPressed));
  doc.getElementById("pred-off").setAttribute("aria-pressed", String(view.predOffPressed));

  doc.getElementById("noise-wrap").hidden = !view.showNoise;
  const noiseSlider = doc.getElementById("noise-slider");
  noiseSlider.max = view.noiseMax;
  noiseSlider.value = view.noiseValue;
  doc.getElementById("noise-val").textContent = view.noiseText;

  doc.getElementById("wind-wrap").hidden = !view.showWind;
  doc.getElementById("wind-slider").value = view.windValue;
  doc.getElementById("wind-val").textContent = view.windText;

  doc.getElementById("pause").textContent = view.pauseLabel;
}

/** Attaches click and slider listeners for all controls in `doc`. */
export function bindControls(doc, handlers) {
  for (const tab of doc.querySelectorAll(".tabs button[data-scene]")) {
    tab.addEventListener("click", () => handlers.onScene(tab.dataset.scene));
  }
  doc.getElementById("pred-pursue").addEventListener("click", () => handlers.onPredPursue());
  doc.getElementById("pred-steer").addEventListener("click", () => handlers.onPredSteer());
  doc.getElementById("pred-off").addEventListener("click", () => handlers.onPredOff());
  doc.getElementById("pause").addEventListener("click", () => handlers.onTogglePause());
  doc.getElementById("restart").addEventListener("click", () => handlers.onRestart());

  const noiseSlider = doc.getElementById("noise-slider");
  noiseSlider.addEventListener("input", () => handlers.onNoise(Number(noiseSlider.value)));

  const windSlider = doc.getElementById("wind-slider");
  windSlider.addEventListener("input", () => handlers.onWind(Number(windSlider.value)));
}
