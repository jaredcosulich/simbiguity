// spatial-controls.js — pure control state, DOM sync, and event bindings for
// the Spatial Landscape tab of the Living Things demo.

import { SPATIAL_PRESETS } from "./state.js";
import { spatialChartMeta } from "./spatial-map.js";

/**
 * Computes pressed states, formatted slider labels, and secondary chart
 * metadata for the spatial landscape controls. Pure.
 * @param {Record<string, any>} state
 */
export function spatialControlView(state) {
  const spatialPressed = {};
  for (const key of Object.keys(SPATIAL_PRESETS)) {
    spatialPressed[key] = state.spatialPreset === key;
  }

  const spatialTools = {
    rabbits: state.spatialTool === "rabbits",
    foxes: state.spatialTool === "foxes",
    refuge: state.spatialTool === "refuge",
    erase: state.spatialTool === "erase",
  };

  return {
    spatialPressed,
    spatialTools,
    diffusionValue: String(state.diffusion ?? 0.25),
    diffusionText: Number(state.diffusion ?? 0.25).toFixed(2),
    advectionValue: String(state.advection ?? 0.0),
    advectionText: Number(state.advection ?? 0.0).toFixed(2),
    stochasticPressed: Boolean(state.stochastic),
    chartMeta: state.scene === "spatial" ? spatialChartMeta(state.spatialPreset) : null,
  };
}

/** Synchronizes spatial preset buttons, brush tool toggles, and sliders in `doc`. */
export function syncSpatialControls(doc, view) {
  for (const btn of doc.querySelectorAll("[data-spatial-preset]")) {
    btn.setAttribute(
      "aria-pressed",
      String(view.spatialPressed[btn.dataset.spatialPreset] === true),
    );
  }
  for (const btn of doc.querySelectorAll("[data-spatial-tool]")) {
    btn.setAttribute(
      "aria-pressed",
      String(view.spatialTools[btn.dataset.spatialTool] === true),
    );
  }
  const sliderD = doc.getElementById("slider-diffusion");
  if (sliderD) sliderD.value = view.diffusionValue;
  const valD = doc.getElementById("val-diffusion");
  if (valD) valD.textContent = view.diffusionText;
  const sliderAdv = doc.getElementById("slider-advection");
  if (sliderAdv) sliderAdv.value = view.advectionValue;
  const valAdv = doc.getElementById("val-advection");
  if (valAdv) valAdv.textContent = view.advectionText;
  const stochBtn = doc.getElementById("spatial-stochastic");
  if (stochBtn) stochBtn.setAttribute("aria-pressed", String(view.stochasticPressed));
}

/** Attaches click and input listeners for all spatial landscape controls in `doc`. */
export function bindSpatialControls(doc, handlers) {
  for (const btn of doc.querySelectorAll("[data-spatial-preset]")) {
    btn.addEventListener("click", () => handlers.onSpatialPreset?.(btn.dataset.spatialPreset));
  }
  for (const btn of doc.querySelectorAll("[data-spatial-tool]")) {
    btn.addEventListener("click", () => handlers.onSpatialTool?.(btn.dataset.spatialTool));
  }
  const sliderD = doc.getElementById("slider-diffusion");
  if (sliderD) {
    sliderD.addEventListener("input", (e) => handlers.onSpatialDiffusion?.(Number(e.target.value)));
  }
  const sliderAdv = doc.getElementById("slider-advection");
  if (sliderAdv) {
    sliderAdv.addEventListener("input", (e) => handlers.onSpatialAdvection?.(Number(e.target.value)));
  }
  const stochBtn = doc.getElementById("spatial-stochastic");
  if (stochBtn) {
    stochBtn.addEventListener("click", () => handlers.onSpatialStochastic?.());
  }
  const playBtn = doc.getElementById("spatial-play");
  if (playBtn) {
    playBtn.addEventListener("click", () => handlers.onSpatialTogglePlay?.());
  }
  const stepBtn = doc.getElementById("spatial-step");
  if (stepBtn) {
    stepBtn.addEventListener("click", () => handlers.onSpatialStep?.());
  }
  const resetBtn = doc.getElementById("spatial-reset");
  if (resetBtn) {
    resetBtn.addEventListener("click", () => handlers.onSpatialReset?.());
  }
}
