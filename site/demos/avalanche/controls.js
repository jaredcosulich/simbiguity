// controls.js — DOM control synchronization and event binding for the Avalanche showcase.

import { PRESET_INFO } from "./state.js";

function setText(doc, id, text) {
  const el = doc.getElementById(id);
  if (el) el.textContent = text;
}

/** Syncs tabs, preset copy, pause label, and click-mode toggle buttons. */
export function syncControls(doc, state, paused) {
  const info = PRESET_INFO[state.preset] || PRESET_INFO.dry;
  setText(doc, "scene-title", info.title);
  setText(doc, "scene-blurb", info.blurb);
  setText(doc, "scene-caption", info.caption);

  for (const btn of doc.querySelectorAll('.tabs [role="tab"]')) {
    btn.setAttribute("aria-selected", String(btn.dataset.preset === state.preset));
  }

  const pauseBtn = doc.getElementById("pause");
  if (pauseBtn) pauseBtn.textContent = paused ? "Resume" : "Pause";

  const clickBtn = doc.getElementById("toggle-click-mode");
  if (clickBtn) {
    clickBtn.textContent = state.clickMode === "berm"
      ? "Click mode: Place deflection berm"
      : "Click mode: Trigger slab release";
  }

  const entBox = doc.getElementById("entrainment-toggle");
  if (entBox) entBox.checked = Boolean(state.entrainment);
}

/** Syncs slider positions and formatted numeric value labels. */
export function syncInputs(doc, state) {
  const muEl = doc.getElementById("mu-slider");
  if (muEl) muEl.value = String(state.mu);
  setText(doc, "mu-val", state.mu.toFixed(3));

  const xiEl = doc.getElementById("xi-slider");
  if (xiEl) xiEl.value = String(Math.round(state.xi));
  setText(doc, "xi-val", `${Math.round(state.xi)} m/s²`);

  const slabEl = doc.getElementById("slab-slider");
  if (slabEl) slabEl.value = String(state.slab);
  setText(doc, "slab-val", `${state.slab.toFixed(1)} m`);
}

/** Binds preset tabs, action buttons, and physical parameter sliders. */
export function bindControls(doc, handlers) {
  for (const btn of doc.querySelectorAll('.tabs [role="tab"]')) {
    btn.addEventListener("click", () => handlers.onPreset(btn.dataset.preset));
  }
  doc.getElementById("trigger-crown")?.addEventListener("click", () => handlers.onTriggerCrown());
  doc.getElementById("add-berm")?.addEventListener("click", () => handlers.onAddBerm());
  doc.getElementById("toggle-click-mode")?.addEventListener("click", () => handlers.onToggleClickMode());
  doc.getElementById("pause")?.addEventListener("click", () => handlers.onTogglePause());
  doc.getElementById("restart")?.addEventListener("click", () => handlers.onRestart());

  doc.getElementById("mu-slider")?.addEventListener("input", (e) => {
    handlers.onMu(Number(e.target.value));
  });
  doc.getElementById("xi-slider")?.addEventListener("input", (e) => {
    handlers.onXi(Number(e.target.value));
  });
  doc.getElementById("slab-slider")?.addEventListener("input", (e) => {
    handlers.onSlab(Number(e.target.value));
  });
  doc.getElementById("entrainment-toggle")?.addEventListener("change", (e) => {
    handlers.onEntrainment(Boolean(e.target.checked));
  });
}
