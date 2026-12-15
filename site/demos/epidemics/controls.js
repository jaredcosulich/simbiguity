// controls.js — syncs DOM controls, tabs, and event handlers for the Epidemics demo.

import { SCENE_PRESETS } from "./state.js";

const CHART_TITLES = Object.freeze({
  "well-mixed": "Epidemic curve — village vs SIR ODE",
  fizzle: "Stochastic Gillespie ensemble vs ODE (R₀ near 1)",
  vaccination: "Active infections — random vs hub/ring vaccination",
  distancing: "Flattening the curve — distancing vs unmitigated",
});

/** Syncs tabs, titles, sliders, and button labels to `state`. */
export function syncControls(doc, state) {
  const preset = SCENE_PRESETS[state.scene] ?? SCENE_PRESETS["well-mixed"];
  const set = (id, text) => {
    const el = doc.getElementById(id);
    if (el) el.textContent = text;
  };
  set("scene-title", preset.title);
  set("scene-blurb", preset.blurb);
  set("scene-caption", preset.caption);
  set("chart-title", CHART_TITLES[state.scene] ?? CHART_TITLES["well-mixed"]);

  for (const btn of doc.querySelectorAll('.tabs button[role="tab"]')) {
    btn.setAttribute("aria-selected", btn.dataset.scene === state.scene ? "true" : "false");
  }

  const playBtn = doc.getElementById("btn-play");
  if (playBtn) playBtn.textContent = state.play ? "Pause" : "Start";

  const setVal = (id, v) => {
    const el = doc.getElementById(id);
    if (el) el.value = String(v);
  };
  setVal("sl-r0", state.r0.toFixed(2));
  setVal("sl-vax", Math.round(state.vax * 100));
  setVal("sl-dist", Math.round(state.dist * 100));
  setVal("sl-iso", Math.round(state.isolate * 100));
  setVal("sel-network", state.network);
  setVal("sel-strategy", state.strategy);

  set("val-r0", state.r0.toFixed(2));
  set("val-vax", `${Math.round(state.vax * 100)}%`);
  set("val-dist", `${Math.round(state.dist * 100)}%`);
  set("val-iso", `${Math.round(state.isolate * 100)}%`);
}

/** Shows a brief status message under the controls. */
export function showStatus(doc, text) {
  const el = doc.getElementById("status-banner");
  if (el) el.textContent = text;
}

/** Wires tab clicks, buttons, sliders, and hash changes to callbacks. */
export function wireControls(doc, win, handlers) {
  for (const btn of doc.querySelectorAll('.tabs button[role="tab"]')) {
    btn.addEventListener("click", () => handlers.onSelectScene(btn.dataset.scene));
  }
  doc.getElementById("btn-play")?.addEventListener("click", handlers.onTogglePlay);
  doc.getElementById("btn-step")?.addEventListener("click", handlers.onStepDays);
  doc.getElementById("btn-seed")?.addEventListener("click", handlers.onNewSeed);
  doc.getElementById("btn-reset")?.addEventListener("click", handlers.onReset);

  doc.getElementById("sl-r0")?.addEventListener("input", (e) => {
    handlers.onParamChange("r0", Number(e.target.value));
  });
  doc.getElementById("sl-vax")?.addEventListener("input", (e) => {
    handlers.onParamChange("vax", Number(e.target.value) / 100);
  });
  doc.getElementById("sl-dist")?.addEventListener("input", (e) => {
    handlers.onParamChange("dist", Number(e.target.value) / 100);
  });
  doc.getElementById("sl-iso")?.addEventListener("input", (e) => {
    handlers.onParamChange("isolate", Number(e.target.value) / 100);
  });
  doc.getElementById("sel-network")?.addEventListener("change", (e) => {
    handlers.onParamChange("network", e.target.value);
  });
  doc.getElementById("sel-strategy")?.addEventListener("change", (e) => {
    handlers.onParamChange("strategy", e.target.value);
  });

  win.addEventListener("hashchange", () => handlers.onHashChange(win.location.hash));
}
