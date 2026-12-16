// DOM control synchronisation, status banner, and event wiring for the Fireflies demo.

import { formatCameraHint } from "./meadow-view.js";
import { SCENES } from "./state.js";

/** Shows or hides the loading/error status banner. */
export function showStatus(doc, msg, isError = false) {
  const el = doc.getElementById("status-msg");
  if (!el) return;
  if (!msg) {
    el.hidden = true;
    return;
  }
  el.textContent = msg;
  el.className = isError ? "error" : "";
  el.hidden = false;
}

/** Synchronises tab selection, checkboxes, sliders, and read-back labels with `state`. */
export function syncControls(doc, state) {
  const byId = (id) => doc.getElementById(id);
  const meta = SCENES[state.scene] || SCENES.dusk;
  byId("scene-title").textContent = meta.title;
  byId("scene-blurb").textContent = meta.blurb;
  for (const btn of doc.querySelectorAll('[role="tab"]')) {
    btn.setAttribute("aria-selected", btn.dataset.scene === state.scene ? "true" : "false");
  }
  byId("play-btn").textContent = state.play ? "Pause" : "Play";
  byId("torch-toggle").checked = state.torch;
  byId("occluder-toggle").checked = state.occluder;

  const eyeToggle = byId("eye-level-toggle");
  if (eyeToggle) eyeToggle.checked = Boolean(state.eyeLevel);

  const nightSelect = byId("night-select");
  if (nightSelect && state.night) nightSelect.value = state.night;

  const caption = byId("meadow-caption");
  if (caption) caption.textContent = formatCameraHint(Boolean(state.eyeLevel));

  byId("radius-slider").value = String(state.radius);
  byId("radius-val").textContent = state.radius >= 88 ? "All" : `${Math.round(state.radius)} m`;

  byId("epsilon-slider").value = String(state.epsilon);
  byId("epsilon-val").textContent = state.epsilon.toFixed(3);

  byId("adapt-slider").value = String(state.adapt);
  byId("adapt-val").textContent = state.adapt.toFixed(2);

  byId("torch-period-slider").value = String(state.torchPeriod);
  byId("torch-period-val").textContent = `${state.torchPeriod.toFixed(2)} s`;
}

/** Binds all UI controls, keyboard shortcuts, and hashchange listeners. */
export function wireControls(doc, win, callbacks) {
  const byId = (id) => doc.getElementById(id);

  for (const btn of doc.querySelectorAll('[role="tab"]')) {
    btn.addEventListener("click", () => callbacks.onSelectScene(btn.dataset.scene));
  }
  byId("play-btn").addEventListener("click", () => callbacks.onTogglePlay());
  byId("pulse-btn").addEventListener("click", () => callbacks.onManualTorch());
  if (!callbacks.skipCanvasClick) {
    byId("meadow-canvas").addEventListener("click", (e) => {
      if (callbacks.onCanvasClick) callbacks.onCanvasClick(e);
      else callbacks.onManualTorch();
    });
  }
  byId("reset-btn").addEventListener("click", () => callbacks.onReset());

  byId("torch-toggle").addEventListener("change", (e) => {
    callbacks.onParamChange("torch", Boolean(e.target.checked));
  });
  byId("occluder-toggle").addEventListener("change", (e) => {
    callbacks.onParamChange("occluder", Boolean(e.target.checked));
  });
  byId("eye-level-toggle")?.addEventListener("change", (e) => {
    callbacks.onParamChange("eyeLevel", Boolean(e.target.checked));
  });
  byId("night-select")?.addEventListener("change", (e) => {
    callbacks.onParamChange("night", e.target.value);
  });
  byId("radius-slider").addEventListener("input", (e) => {
    callbacks.onParamChange("radius", Number(e.target.value));
  });
  byId("epsilon-slider").addEventListener("input", (e) => {
    callbacks.onParamChange("epsilon", Number(e.target.value));
  });
  byId("adapt-slider").addEventListener("input", (e) => {
    callbacks.onParamChange("adapt", Number(e.target.value));
  });
  byId("torch-period-slider").addEventListener("input", (e) => {
    callbacks.onParamChange("torchPeriod", Number(e.target.value));
  });

  win.addEventListener("keydown", (e) => {
    if (e.code === "Space" && doc.activeElement?.tagName !== "BUTTON") {
      e.preventDefault();
      callbacks.onManualTorch();
    }
  });
  win.addEventListener("hashchange", () => callbacks.onHashChange());
}
