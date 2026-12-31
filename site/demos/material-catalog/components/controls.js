// controls.js — tab strip, filter pills, compare pickers, and floor finish/wetness controls.

import { DEFAULT_COMPARE, FLOOR_CANDIDATES } from "../state.js";
import { el } from "./dom.js";

/** Populates the three compare `<select>` pickers and the floor material picker from `entries`. */
export function populateSelects(entries) {
  const solids = entries.filter((e) => e.phase === "solid");
  for (let i = 0; i < 3; i++) {
    const sel = document.getElementById(`compare-${i}`);
    if (sel) sel.replaceChildren(...entries.map((e) => el("option", { value: e.id }, `${e.name} (${e.id})`)));
  }
  const floorSel = document.getElementById("floor-material");
  if (!floorSel) return;
  const floorList = FLOOR_CANDIDATES
    .map((id) => entries.find((e) => e.id === id))
    .filter(Boolean);
  const extras = solids.filter((e) => !FLOOR_CANDIDATES.includes(e.id) && e.look);
  floorSel.replaceChildren(
    ...[...floorList, ...extras].map((e) => el("option", { value: e.id }, e.name)),
  );
}

/** Syncs tabs, view blurbs, toolbars, pills, dropdowns, and wetness readout to `state`. */
export function syncControls(state) {
  document.querySelectorAll(".tabs [data-scene]").forEach((btn) => {
    btn.setAttribute("aria-selected", String(btn.dataset.scene === state.scene));
  });
  document.querySelectorAll("[data-about]").forEach((p) => {
    p.hidden = p.dataset.about !== state.scene;
  });
  const catalogControls = document.getElementById("catalog-controls");
  const compareControls = document.getElementById("compare-controls");
  const floorControls = document.getElementById("floor-controls");
  if (catalogControls) catalogControls.hidden = state.scene !== "catalog";
  if (compareControls) compareControls.hidden = state.scene !== "compare";
  if (floorControls) floorControls.hidden = state.scene !== "floor";

  document.querySelectorAll("#filter-pills [data-filter]").forEach((btn) => {
    btn.setAttribute("aria-pressed", String(btn.dataset.filter === state.filter));
  });
  state.compare.forEach((id, i) => {
    const sel = document.getElementById(`compare-${i}`);
    if (sel) sel.value = id;
  });
  const floorSel = document.getElementById("floor-material");
  if (floorSel) floorSel.value = state.floor;
  document.querySelectorAll("#finish-pills [data-finish]").forEach((btn) => {
    btn.setAttribute("aria-pressed", String(btn.dataset.finish === state.finish));
  });
  const wetInput = document.getElementById("wetness");
  const wetVal = document.getElementById("wetness-value");
  if (wetInput) wetInput.value = String(state.wetness);
  if (wetVal) wetVal.textContent = `${state.wetness}%`;
}

/** Attaches event listeners for every toolbar and tab control, calling `update(patch)`. */
export function bindControls(getState, update) {
  document.querySelectorAll(".tabs [data-scene]").forEach((btn) => {
    btn.addEventListener("click", () => update({ scene: btn.dataset.scene }));
  });
  document.querySelectorAll("#filter-pills [data-filter]").forEach((btn) => {
    btn.addEventListener("click", () => update({ filter: btn.dataset.filter }));
  });
  for (let i = 0; i < 3; i++) {
    const sel = document.getElementById(`compare-${i}`);
    if (!sel) continue;
    sel.addEventListener("change", (ev) => {
      const next = [...getState().compare];
      next[i] = ev.target.value;
      update({ compare: next });
    });
  }
  const resetBtn = document.getElementById("compare-reset");
  if (resetBtn) {
    resetBtn.addEventListener("click", () => update({ compare: [...DEFAULT_COMPARE] }));
  }
  const floorSel = document.getElementById("floor-material");
  if (floorSel) {
    floorSel.addEventListener("change", (ev) => update({ floor: ev.target.value }));
  }
  document.querySelectorAll("#finish-pills [data-finish]").forEach((btn) => {
    btn.addEventListener("click", () => update({ finish: btn.dataset.finish }));
  });
  const wetInput = document.getElementById("wetness");
  if (wetInput) {
    wetInput.addEventListener("input", (ev) => update({ wetness: Number(ev.target.value) }));
  }
}
