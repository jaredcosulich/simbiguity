// controls.js — DOM control bindings and synchronization for the Glaciers showcase.

import { SCENE_INFO } from "./state.js";

/** Wires scenario tabs, simulation action buttons, and climate sliders. */
export function bindControls(doc, handlers) {
  for (const btn of doc.querySelectorAll(".tabs button[data-scene]")) {
    btn.addEventListener("click", () => handlers.onScene(btn.dataset.scene));
  }

  doc.getElementById("step-years")?.addEventListener("click", () => handlers.onStepYears(25));
  doc.getElementById("toggle-ice")?.addEventListener("click", () => handlers.onToggleIce());
  doc.getElementById("pause")?.addEventListener("click", () => handlers.onTogglePause());
  doc.getElementById("restart")?.addEventListener("click", () => handlers.onRestart());

  doc.getElementById("ela-slider")?.addEventListener("input", (e) => {
    const val = Number(e.target.value);
    const label = doc.getElementById("ela-val");
    if (label) label.textContent = `${Math.round(val)} m`;
    handlers.onEla(val);
  });

  doc.getElementById("warming-slider")?.addEventListener("input", (e) => {
    const val = Number(e.target.value);
    const label = doc.getElementById("warming-val");
    if (label) label.textContent = `${val >= 0 ? "+" : ""}${val.toFixed(1)} °C`;
    handlers.onWarming(val);
  });

  doc.getElementById("grad-slider")?.addEventListener("input", (e) => {
    const val = Number(e.target.value);
    const label = doc.getElementById("grad-val");
    if (label) label.textContent = `${(val * 1000).toFixed(1)} mm/yr·m`;
    handlers.onGrad(val);
  });
}

/** Updates active tab aria state, descriptive headers, and button labels. */
export function syncControls(doc, state, paused) {
  const info = SCENE_INFO[state.scene] || SCENE_INFO.grow;

  for (const btn of doc.querySelectorAll(".tabs button[data-scene]")) {
    btn.setAttribute("aria-selected", String(btn.dataset.scene === state.scene));
  }

  const titleEl = doc.getElementById("scene-title");
  if (titleEl) titleEl.textContent = info.title;
  const blurbEl = doc.getElementById("scene-blurb");
  if (blurbEl) blurbEl.textContent = info.blurb;
  const captionEl = doc.getElementById("scene-caption");
  if (captionEl) captionEl.textContent = info.caption;
  const chartTitleEl = doc.getElementById("chart-title");
  if (chartTitleEl) chartTitleEl.textContent = info.chartTitle;

  const stepBtn = doc.getElementById("step-years");
  if (stepBtn) {
    stepBtn.textContent = state.scene === "carve" ? "+25 yr carving" : "+25 yr flow";
  }

  const iceBtn = doc.getElementById("toggle-ice");
  if (iceBtn) {
    iceBtn.textContent = state.hideIce ? "Show glacier ice" : "Hide ice (inspect bed)";
  }

  const pauseBtn = doc.getElementById("pause");
  if (pauseBtn) {
    pauseBtn.textContent = paused ? "Play" : "Pause";
  }
}

/** Synchronizes slider positions and formatted readout badges with state. */
export function syncInputs(doc, ela, grad, warming) {
  const elaSlider = doc.getElementById("ela-slider");
  if (elaSlider) elaSlider.value = String(Math.round(ela));
  const elaLabel = doc.getElementById("ela-val");
  if (elaLabel) elaLabel.textContent = `${Math.round(ela)} m`;

  const warmSlider = doc.getElementById("warming-slider");
  if (warmSlider) warmSlider.value = warming.toFixed(1);
  const warmLabel = doc.getElementById("warming-val");
  if (warmLabel) warmLabel.textContent = `${warming >= 0 ? "+" : ""}${warming.toFixed(1)} °C`;

  const gradSlider = doc.getElementById("grad-slider");
  if (gradSlider) gradSlider.value = grad.toFixed(4);
  const gradLabel = doc.getElementById("grad-val");
  if (gradLabel) gradLabel.textContent = `${(grad * 1000).toFixed(1)} mm/yr·m`;
}
