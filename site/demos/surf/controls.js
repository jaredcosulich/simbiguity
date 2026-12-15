// controls.js — binds and synchronizes coastal preset buttons, physical
// parameter sliders, and dye/playback actions for `site/demos/surf/`.

import { formatHour, PRESET_INFO } from "./state.js";

function setOut(doc, id, text) {
  const el = doc.getElementById(id);
  if (el) el.textContent = text;
}

function setVal(doc, id, val) {
  const el = doc.getElementById(id);
  if (el) el.value = String(val);
}

/** Syncs pressed states, preset caption, and pause button text. */
export function syncControls(doc, state, paused) {
  for (const btn of doc.querySelectorAll("[data-preset]")) {
    const active = btn.dataset.preset === state.preset;
    btn.setAttribute("aria-pressed", active ? "true" : "false");
  }
  const captionEl = doc.getElementById("preset-caption");
  const info = PRESET_INFO[state.preset] || PRESET_INFO.plunging;
  if (captionEl) captionEl.textContent = info.caption;

  const pauseBtn = doc.getElementById("toggle-pause");
  if (pauseBtn) {
    pauseBtn.textContent = paused ? "Resume surf" : "Pause surf";
    pauseBtn.setAttribute("aria-pressed", paused ? "true" : "false");
  }
}

/** Syncs all slider positions and numeric `<output>` labels. */
export function syncInputs(doc, state) {
  setVal(doc, "height", state.height.toFixed(2));
  setOut(doc, "height-out", `${state.height.toFixed(2)} m`);

  setVal(doc, "period", state.period.toFixed(1));
  setOut(doc, "period-out", `${state.period.toFixed(1)} s`);

  setVal(doc, "angle", state.angle.toFixed(0));
  setOut(doc, "angle-out", `${Math.round(state.angle)}°`);

  setVal(doc, "slope", state.slope.toFixed(3));
  setOut(doc, "slope-out", state.slope.toFixed(3));

  setVal(doc, "hour", state.hour.toFixed(2));
  setOut(doc, "hour-out", formatHour(state.hour));
}

/** Attaches DOM listeners to preset buttons, sliders, and action buttons. */
export function bindControls(doc, handlers) {
  for (const btn of doc.querySelectorAll("[data-preset]")) {
    btn.addEventListener("click", () => handlers.onPreset(btn.dataset.preset));
  }

  const bindRange = (id, key) => {
    const el = doc.getElementById(id);
    if (!el) return;
    el.addEventListener("input", () => handlers.onParam(key, Number(el.value)));
  };

  bindRange("height", "height");
  bindRange("period", "period");
  bindRange("angle", "angle");
  bindRange("slope", "slope");
  bindRange("hour", "hour");

  doc.getElementById("drop-dye")?.addEventListener("click", () => handlers.onDropDye());
  doc.getElementById("clear-dye")?.addEventListener("click", () => handlers.onClearDye());
  doc.getElementById("toggle-pause")?.addEventListener("click", () => handlers.onTogglePause());
  doc.getElementById("reset-view")?.addEventListener("click", () => handlers.onReset());
}
