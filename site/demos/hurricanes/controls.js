// controls.js — DOM control binding and synchronization for the Hurricanes demo.

import { PRESET_INFO } from "./state.js";

/** Syncs tab selection, copy, buttons, and slider readouts with `state`. */
export function syncControls(doc, state, paused) {
  const info = PRESET_INFO[state.preset] || PRESET_INFO.orbit;

  for (const btn of doc.querySelectorAll(".tabs button[data-preset]")) {
    const active = btn.dataset.preset === state.preset;
    btn.setAttribute("aria-selected", active ? "true" : "false");
  }

  const titleEl = doc.getElementById("scene-title");
  if (titleEl) titleEl.textContent = info.title;
  const blurbEl = doc.getElementById("scene-blurb");
  if (blurbEl) blurbEl.textContent = info.blurb;
  const captionEl = doc.getElementById("scene-caption");
  if (captionEl) captionEl.textContent = info.caption;

  const viewBtn = doc.getElementById("toggle-view");
  if (viewBtn) {
    viewBtn.textContent = state.view === "eye" ? "View from orbit" : "Drop into the eye";
  }

  const landfallBtn = doc.getElementById("steer-ashore");
  if (landfallBtn) {
    landfallBtn.textContent = state.landfall ? "Return over open sea" : "Steer ashore";
    landfallBtn.setAttribute("aria-pressed", state.landfall ? "true" : "false");
  }

  const pauseBtn = doc.getElementById("pause");
  if (pauseBtn) pauseBtn.textContent = paused ? "Resume" : "Pause";

  syncInputs(doc, state);
}

/** Syncs range slider positions and numeric labels with `state`. */
export function syncInputs(doc, state) {
  const pairs = [
    ["sst-slider", "sst-val", state.sst, `${state.sst.toFixed(1)} °C`],
    ["outflow-slider", "outflow-val", state.outflow, `${state.outflow.toFixed(1)} °C`],
    [
      "lat-slider",
      "lat-val",
      state.lat,
      state.lat === 0 ? "0.0° (Equator)" : `${Math.abs(state.lat).toFixed(1)}° ${state.lat > 0 ? "N" : "S"}`,
    ],
    ["speed-slider", "speed-val", state.speed, `${state.speed.toFixed(1)} m/s`],
  ];
  for (const [sliderId, labelId, val, text] of pairs) {
    const slider = doc.getElementById(sliderId);
    if (slider) slider.value = String(val);
    const label = doc.getElementById(labelId);
    if (label) label.textContent = text;
  }
}

/** Binds all DOM controls to controller callbacks. */
export function bindControls(doc, handlers) {
  for (const btn of doc.querySelectorAll(".tabs button[data-preset]")) {
    btn.addEventListener("click", () => handlers.onPreset(btn.dataset.preset));
  }
  doc.getElementById("step-hours")?.addEventListener("click", () => handlers.onStepHours(6));
  doc.getElementById("toggle-view")?.addEventListener("click", () => handlers.onToggleView());
  doc.getElementById("steer-ashore")?.addEventListener("click", () => handlers.onSteerAshore());
  doc.getElementById("pause")?.addEventListener("click", () => handlers.onTogglePause());
  doc.getElementById("restart")?.addEventListener("click", () => handlers.onRestart());

  doc.getElementById("sst-slider")?.addEventListener("input", (e) => {
    handlers.onSst(Number(e.target.value));
  });
  doc.getElementById("outflow-slider")?.addEventListener("input", (e) => {
    handlers.onOutflow(Number(e.target.value));
  });
  doc.getElementById("lat-slider")?.addEventListener("input", (e) => {
    handlers.onLatitude(Number(e.target.value));
  });
  doc.getElementById("speed-slider")?.addEventListener("input", (e) => {
    handlers.onSpeed(Number(e.target.value));
  });
}
