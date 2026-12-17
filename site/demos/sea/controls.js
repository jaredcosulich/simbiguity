// controls.js — Control panel formatting, sync and event binding for the sea demo.

import { PRESETS, formatHour } from "./state.js";

/**
 * Computes formatted control input values and ARIA pressed states from `state`. Pure.
 */
export function controlDisplays(state) {
  return {
    wind: String(state.wind),
    windOut: `${state.wind.toFixed(1)} m/s`,
    depth: String(state.depth),
    depthOut: `${state.depth.toFixed(state.depth < 10 ? 1 : 0)} m`,
    fetch: String(Math.round(state.fetch / 1000)),
    fetchOut: `${(state.fetch / 1000).toFixed(state.fetch < 10000 ? 1 : 0)} km`,
    hour: String(state.hour),
    hourOut: formatHour(state.hour),
    weatherPressed: String(Boolean(state.weatherWind)),
    preset: state.preset || "",
  };
}

/** Syncs all sea-demo sliders, outputs and toggle buttons in `doc` to `state`. */
export function syncControls(doc, state) {
  const d = controlDisplays(state);
  const setVal = (id, v) => {
    const el = doc.getElementById(id);
    if (el) el.value = v;
  };
  const setText = (id, v) => {
    const el = doc.getElementById(id);
    if (el) el.textContent = v;
  };
  setVal("wind", d.wind);
  setText("wind-out", d.windOut);
  setVal("depth", d.depth);
  setText("depth-out", d.depthOut);
  setVal("fetch", d.fetch);
  setText("fetch-out", d.fetchOut);
  setVal("hour", d.hour);
  setText("hour-out", d.hourOut);

  const weatherBtn = doc.getElementById("weather-toggle");
  if (weatherBtn) weatherBtn.setAttribute("aria-pressed", d.weatherPressed);
  for (const btn of doc.querySelectorAll("[data-preset]")) {
    btn.setAttribute("aria-pressed", String(btn.dataset.preset === d.preset));
  }
  for (const btn of doc.querySelectorAll("[data-gpu-res]")) {
    if (btn.dataset?.gpuRes === undefined) continue;
    btn.setAttribute("aria-pressed", String(Number(btn.dataset.gpuRes) === Number(state.gpuRes || 1024)));
  }
  const compareBtn = doc.getElementById("compare-toggle");
  if (compareBtn) compareBtn.setAttribute("aria-pressed", String(Boolean(state.compare)));
  const simCpuBtn = doc.getElementById("sim-cpu-toggle");
  if (simCpuBtn) simCpuBtn.setAttribute("aria-pressed", String(state.simMode === "cpu"));
}

/**
 * Wires every slider, preset button, weather toggle and reset button in `doc`.
 */
export function bindControls(
  doc,
  { onPatch, onPreset, onToggleWeather, onReset, onGpuRes = null, onToggleCompare = null, onToggleCpu = null },
) {
  const bindSlider = (id, toPatch) => {
    const el = doc.getElementById(id);
    if (el) el.addEventListener("input", (e) => onPatch(toPatch(Number(e.target.value))));
  };
  bindSlider("wind", (wind) => ({ preset: "", wind, weatherWind: false }));
  bindSlider("depth", (depth) => ({ preset: "", depth }));
  bindSlider("fetch", (km) => ({ preset: "", fetch: km * 1000 }));
  bindSlider("hour", (hour) => ({ preset: "", hour }));

  const weatherBtn = doc.getElementById("weather-toggle");
  if (weatherBtn) weatherBtn.addEventListener("click", () => onToggleWeather());

  for (const btn of doc.querySelectorAll("[data-preset]")) {
    btn.addEventListener("click", () => {
      const preset = PRESETS[btn.dataset.preset];
      if (preset) onPreset(preset);
    });
  }

  const resetBtn = doc.getElementById("reset");
  if (resetBtn) resetBtn.addEventListener("click", () => onReset());

  for (const btn of doc.querySelectorAll("[data-gpu-res]")) {
    if (btn.dataset?.gpuRes === undefined) continue;
    btn.addEventListener("click", () => {
      const res = Number.parseInt(btn.dataset.gpuRes, 10);
      if (Number.isFinite(res)) onGpuRes?.(res);
    });
  }
  const compareBtn = doc.getElementById("compare-toggle");
  if (compareBtn) compareBtn.addEventListener("click", () => onToggleCompare?.());
  const simCpuBtn = doc.getElementById("sim-cpu-toggle");
  if (simCpuBtn) simCpuBtn.addEventListener("click", () => onToggleCpu?.());
}
