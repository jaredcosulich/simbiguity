// controls.js — DOM control bindings and visual synchronization for the
// Frozen Lake & Polar Sea showcase.

import { PRESET_INFO } from "./state.js";

/** Wires preset tabs, simulation buttons, load picker, and parameter sliders. */
export function bindControls(doc, handlers) {
  for (const btn of doc.querySelectorAll("[data-preset]")) {
    btn.addEventListener("click", () => handlers.onPreset(btn.dataset.preset));
  }

  doc.getElementById("step-days")?.addEventListener("click", () => handlers.onStepDays(3.0));
  doc.getElementById("pause")?.addEventListener("click", () => handlers.onTogglePause());
  doc.getElementById("restart")?.addEventListener("click", () => handlers.onRestart());
  doc.getElementById("offshore-burst")?.addEventListener("click", () => handlers.onWindDirection(-14.0));
  doc.getElementById("onshore-burst")?.addEventListener("click", () => handlers.onWindDirection(14.0));

  doc.getElementById("temp-slider")?.addEventListener("input", (e) => {
    handlers.onTemp(Number(e.target.value));
  });
  doc.getElementById("wind-slider")?.addEventListener("input", (e) => {
    handlers.onWind(Number(e.target.value));
  });
  doc.getElementById("snow-slider")?.addEventListener("input", (e) => {
    handlers.onSnow(Number(e.target.value));
  });
  doc.getElementById("salinity-slider")?.addEventListener("input", (e) => {
    handlers.onSalinity(Number(e.target.value));
  });
  doc.getElementById("thickness-slider")?.addEventListener("input", (e) => {
    handlers.onThickness(Number(e.target.value));
  });
  doc.getElementById("speed-slider")?.addEventListener("input", (e) => {
    handlers.onSpeed(Number(e.target.value));
  });
  doc.getElementById("load-select")?.addEventListener("change", (e) => {
    handlers.onLoad(e.target.value);
  });
}

/** Updates preset tab highlights, narrative headings, and play/pause label. */
export function syncControls(doc, state, paused) {
  const info = PRESET_INFO[state.preset] || PRESET_INFO["black-ice"];
  for (const btn of doc.querySelectorAll("[data-preset]")) {
    btn.setAttribute("aria-selected", btn.dataset.preset === state.preset ? "true" : "false");
  }
  const setText = (id, text) => {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  };
  setText("scene-title", info.title);
  setText("scene-blurb", info.blurb);
  setText("scene-caption", info.caption);
  setText("chart-title", info.chartTitle);
  setText("pause", paused ? "Resume" : "Pause");

  const windActions = doc.getElementById("pack-wind-actions");
  if (windActions) {
    windActions.hidden = !(state.preset === "polar-sea" || state.salinity >= 20);
  }
}

/** Synchronizes slider positions and live value labels. */
export function syncInputs(doc, state, liveIceCm = null) {
  const setVal = (id, v) => {
    const el = doc.getElementById(id);
    if (el) el.value = String(v);
  };
  const setText = (id, text) => {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  };

  setVal("temp-slider", state.temp);
  setText("temp-val", `${state.temp.toFixed(1)} °C`);

  setVal("wind-slider", state.wind);
  const windDir = state.wind > 0.4 ? "onshore" : state.wind < -0.4 ? "offshore" : "calm";
  setText("wind-val", `${state.wind >= 0 ? "+" : ""}${state.wind.toFixed(1)} m/s (${windDir})`);

  setVal("snow-slider", state.snow);
  setText("snow-val", `${state.snow.toFixed(1)} cm/day`);

  setVal("salinity-slider", state.salinity);
  setText("salinity-val", `${state.salinity.toFixed(1)} psu`);

  const hCm = liveIceCm !== null ? liveIceCm : (state.thickness ?? 15);
  setVal("thickness-slider", Math.max(0, Math.min(50, hCm)));
  setText("thickness-val", `${hCm.toFixed(1)} cm`);

  setVal("speed-slider", state.speed);
  setText("speed-val", `${state.speed.toFixed(1)}×`);

  const sel = doc.getElementById("load-select");
  if (sel) sel.value = state.load;
}
