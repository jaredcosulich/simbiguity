// controls.js — DOM control bindings and UI synchronization for the
// Evolution & Peppered Moth 3D woodland showcase.

import { PRESET_INFO } from "./state.js";

function setText(doc, id, text) {
  const el = doc.getElementById(id);
  if (el) el.textContent = text;
}

function setValue(doc, id, value) {
  const el = doc.getElementById(id);
  if (el) el.value = String(value);
}

/** Syncs scenario header, tab selection, pause button, and context visibility. */
export function syncControls(doc, state, paused) {
  const info = PRESET_INFO[state.preset] || PRESET_INFO["clean-1848"];
  setText(doc, "scene-title", info.title);
  setText(doc, "scene-blurb", info.blurb);
  setText(doc, "scene-caption", info.caption);
  setText(doc, "chart-title", info.chartTitle);
  const legendText =
    state.preset === "drift-lab"
      ? "Dashed amber line: Kimura & Ohta (1969) 4N neutral fixation-time expectation."
      : state.preset === "cline"
        ? "Solid: deme frequency · dashed: Nagylaki closed-form profile · w = √(3m/s)."
        : "Solid: melanic · dashed: allele p · ◆ cited Manchester surveys (Cook 2003).";
  setText(doc, "chart-legend", legendText);

  for (const btn of doc.querySelectorAll('[role="tab"][data-preset]')) {
    btn.setAttribute("aria-selected", btn.dataset.preset === state.preset ? "true" : "false");
  }

  const pauseBtn = doc.getElementById("pause");
  if (pauseBtn) pauseBtn.textContent = paused ? "Resume" : "Pause";

  const driftBtns = doc.getElementById("drift-quick-n");
  if (driftBtns) driftBtns.hidden = state.preset !== "drift-lab";

  const migWrap = doc.getElementById("migration-wrap");
  if (migWrap) migWrap.hidden = state.preset !== "cline";
}

/** Syncs slider input values and formatted value labels. */
export function syncInputs(doc, state) {
  setValue(doc, "year-slider", Math.round(state.year));
  setText(doc, "year-val", String(Math.round(state.year)));

  setValue(doc, "soot-slider", state.soot.toFixed(2));
  setText(doc, "soot-val", `${Math.round(state.soot * 100)}%`);

  setValue(doc, "n-slider", state.n);
  setText(doc, "n-val", String(state.n));

  setValue(doc, "predation-slider", state.predation.toFixed(2));
  setText(doc, "predation-val", `${Math.round(state.predation * 100)}%`);

  setValue(doc, "dominance-slider", state.dominance.toFixed(2));
  const domLabel =
    state.dominance >= 0.85
      ? "dominant (1.0)"
      : state.dominance <= 0.15
        ? "recessive (0.0)"
        : `intermediate (${state.dominance.toFixed(2)})`;
  setText(doc, "dominance-val", domLabel);

  setValue(doc, "migration-slider", state.migration.toFixed(3));
  setText(doc, "migration-val", `m = ${state.migration.toFixed(2)}`);
}

/** Binds tabs, action buttons, drift N shortcuts, and sliders to `handlers`. */
export function bindControls(doc, handlers) {
  for (const btn of doc.querySelectorAll('[role="tab"][data-preset]')) {
    btn.addEventListener("click", () => handlers.onPreset(btn.dataset.preset));
  }

  doc.getElementById("step-gens")?.addEventListener("click", () => handlers.onStepGens(10));
  doc.getElementById("pause")?.addEventListener("click", () => handlers.onTogglePause());
  doc.getElementById("restart")?.addEventListener("click", () => handlers.onRestart());

  for (const btn of doc.querySelectorAll("[data-drift-n]")) {
    btn.addEventListener("click", () => {
      const n = Number(btn.dataset.driftN);
      if (Number.isFinite(n)) handlers.onPopulation(n);
    });
  }

  doc.getElementById("year-slider")?.addEventListener("input", (e) => {
    const year = Number(e.target.value);
    setText(doc, "year-val", String(Math.round(year)));
    handlers.onYear(year);
  });

  doc.getElementById("soot-slider")?.addEventListener("input", (e) => {
    const soot = Number(e.target.value);
    setText(doc, "soot-val", `${Math.round(soot * 100)}%`);
    handlers.onSoot(soot);
  });

  doc.getElementById("n-slider")?.addEventListener("input", (e) => {
    const n = Math.round(Number(e.target.value));
    setText(doc, "n-val", String(n));
    handlers.onPopulation(n);
  });

  doc.getElementById("predation-slider")?.addEventListener("input", (e) => {
    const predation = Number(e.target.value);
    setText(doc, "predation-val", `${Math.round(predation * 100)}%`);
    handlers.onPredation(predation);
  });

  doc.getElementById("dominance-slider")?.addEventListener("input", (e) => {
    const dominance = Number(e.target.value);
    handlers.onDominance(dominance);
  });

  doc.getElementById("migration-slider")?.addEventListener("input", (e) => {
    const migration = Number(e.target.value);
    setText(doc, "migration-val", `m = ${migration.toFixed(2)}`);
    handlers.onMigration(migration);
  });
}
