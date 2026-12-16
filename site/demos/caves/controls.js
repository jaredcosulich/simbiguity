// controls.js — DOM control bindings and synchronization for the Caves & Groundwater showcase.

import { PRESET_INFO } from "./state.js";

/** Wires preset tabs, action buttons, and hydrology/chemistry sliders. */
export function bindControls(doc, handlers) {
  for (const btn of doc.querySelectorAll(".tabs button[data-preset]")) {
    btn.addEventListener("click", () => handlers.onPreset(btn.dataset.preset));
  }

  doc.getElementById("step-years")?.addEventListener("click", () => handlers.onStepYears());
  doc.getElementById("pause")?.addEventListener("click", () => handlers.onTogglePause());
  doc.getElementById("restart")?.addEventListener("click", () => handlers.onRestart());

  doc.getElementById("rain-slider")?.addEventListener("input", (e) => {
    const val = Number(e.target.value);
    const label = doc.getElementById("rain-val");
    if (label) label.textContent = `${Math.round(val)} mm/yr`;
    handlers.onRain(val);
  });

  doc.getElementById("well-slider")?.addEventListener("input", (e) => {
    const val = Number(e.target.value);
    const label = doc.getElementById("well-val");
    if (label) label.textContent = `${val.toFixed(1)} L/s`;
    handlers.onWell(val);
  });

  doc.getElementById("soil-pco2-slider")?.addEventListener("input", (e) => {
    const val = Number(e.target.value);
    const label = doc.getElementById("soil-pco2-val");
    if (label) label.textContent = `${(val * 100).toFixed(2)}% atm`;
    handlers.onSoilPco2(val);
  });

  doc.getElementById("cave-pco2-slider")?.addEventListener("input", (e) => {
    const val = Number(e.target.value);
    const label = doc.getElementById("cave-pco2-val");
    if (label) label.textContent = `${(val * 100).toFixed(2)}% atm`;
    handlers.onCavePco2(val);
  });
}

/** Updates active tab ARIA state, descriptive copy, and button labels. */
export function syncControls(doc, state, paused) {
  const info = PRESET_INFO[state.preset] || PRESET_INFO.hillside;

  for (const btn of doc.querySelectorAll(".tabs button[data-preset]")) {
    btn.setAttribute("aria-selected", String(btn.dataset.preset === state.preset));
  }

  const setText = (id, text) => {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  };
  setText("scene-title", info.title);
  setText("scene-blurb", info.blurb);
  setText("scene-caption", info.caption);
  setText("chart-title", info.chartTitle);
  setText("step-years", info.stepLabel);
  setText("pause", paused ? "Play" : "Pause");
}

/** Synchronizes slider positions and formatted readout badges with state. */
export function syncInputs(doc, state) {
  const setSlider = (sliderId, valStr, labelId, labelText) => {
    const s = doc.getElementById(sliderId);
    if (s) s.value = valStr;
    const l = doc.getElementById(labelId);
    if (l) l.textContent = labelText;
  };
  setSlider("rain-slider", String(Math.round(state.rain)), "rain-val", `${Math.round(state.rain)} mm/yr`);
  setSlider("well-slider", state.wellRate.toFixed(1), "well-val", `${state.wellRate.toFixed(1)} L/s`);
  setSlider(
    "soil-pco2-slider",
    state.soilPco2.toFixed(4),
    "soil-pco2-val",
    `${(state.soilPco2 * 100).toFixed(2)}% atm`,
  );
  setSlider(
    "cave-pco2-slider",
    state.cavePco2.toFixed(4),
    "cave-pco2-val",
    `${(state.cavePco2 * 100).toFixed(2)}% atm`,
  );
}
