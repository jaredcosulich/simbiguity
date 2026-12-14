// controls.js — DOM readout sync and input wiring for the Forest Succession demo.

import { formatHoverHint } from "./readouts.js";
import { PRESET_DEFAULTS } from "./state.js";

/** Computes the default burned-cell disturbance rectangle `[ix0, iz0, ix1, iz1]` for grid dims. */
export function computeFireRect(gridNx, gridNz) {
  const nx = Math.max(1, Math.floor(Number(gridNx) || 0));
  const nz = Math.max(1, Math.floor(Number(gridNz) || 0));
  return {
    ix0: Math.floor(nx * 0.2),
    iz0: Math.floor(nz * 0.25),
    ix1: Math.min(nx - 1, Math.floor(nx * 0.55)),
    iz1: Math.min(nz - 1, Math.floor(nz * 0.65)),
  };
}

/** Writes text to a DOM element by id if present. */
export function setElementText(id, value) {
  const el = document.getElementById(id);
  if (el) el.textContent = value;
}

/** Syncs tabs, view toggles, year slider, play label, and Yoda card visibility. */
export function syncControlsUi(state, playing, yodaCard) {
  const def = PRESET_DEFAULTS[state.preset];
  setElementText("scene-title", def.title);
  setElementText("scene-blurb", def.blurb);

  document.querySelectorAll("[data-preset]").forEach((btn) => {
    btn.setAttribute("aria-selected", String(btn.dataset.preset === state.preset));
  });
  document.querySelectorAll("[data-view]").forEach((btn) => {
    btn.setAttribute("aria-pressed", String(btn.dataset.view === state.view));
  });

  const slider = document.getElementById("year-slider");
  if (slider) {
    slider.max = String(def.maxYear);
    slider.value = String(Math.min(def.maxYear, state.year));
  }
  setElementText("year-val", `${state.year} yr`);
  const playBtn = document.getElementById("play-toggle");
  if (playBtn) playBtn.textContent = playing ? "Pause" : "Play centuries";
  if (yodaCard) yodaCard.hidden = state.preset !== "plantation";
}

/** Applies formatted stand readouts and canvas hover hint to the sidebar DOM. */
export function applyReadoutTexts(fmt, hoverTree) {
  if (fmt) {
    setElementText("r-year", fmt.year);
    setElementText("r-stems", fmt.stems);
    setElementText("r-ba", fmt.totalBa);
    setElementText("r-pioneer", fmt.pioneerShare);
    setElementText("r-tolerant", fmt.tolerantShare);
    setElementText("r-light", fmt.floorLight);
    setElementText("r-tallest", fmt.tallest);
    setElementText("r-mass", fmt.meanMass);
    setElementText("r-fallen", fmt.fallen);
    setElementText("r-yoda", fmt.yoda);
    setElementText("r-felled", fmt.lastFelled);
  }
  setElementText("scene-hint", formatHoverHint(hoverTree));
}

/** Attaches preset, view, timeline, disturbance, inspection, and canvas listeners. */
export function bindForestControls(standCanvas, handlers) {
  document.querySelectorAll("[data-preset]").forEach((btn) => {
    btn.addEventListener("click", () => handlers.onPreset(btn.dataset.preset));
  });

  document.querySelectorAll("[data-view]").forEach((btn) => {
    btn.addEventListener("click", () => handlers.onView(btn.dataset.view));
  });

  const slider = document.getElementById("year-slider");
  if (slider) {
    slider.addEventListener("input", () => handlers.onYearScrub(Number(slider.value)));
  }

  document.getElementById("play-toggle")?.addEventListener("click", handlers.onPlayToggle);
  document.getElementById("step-10")?.addEventListener("click", () => handlers.onStep(10));
  document.getElementById("step-50")?.addEventListener("click", () => handlers.onStep(50));
  document.getElementById("reset-clearing")?.addEventListener("click", handlers.onReset);
  document.getElementById("trigger-storm")?.addEventListener("click", handlers.onStorm);
  document.getElementById("trigger-fire")?.addEventListener("click", handlers.onFire);
  document.getElementById("inspect-tallest")?.addEventListener("click", handlers.onInspectTallest);

  standCanvas.addEventListener("pointermove", (ev) => {
    const rect = standCanvas.getBoundingClientRect();
    handlers.onCanvasHover(rect.width, rect.height, ev.clientX - rect.left, ev.clientY - rect.top);
  });

  standCanvas.addEventListener("pointerleave", handlers.onCanvasLeave);

  standCanvas.addEventListener("click", (ev) => {
    const rect = standCanvas.getBoundingClientRect();
    handlers.onCanvasClick(rect.width, rect.height, ev.clientX - rect.left, ev.clientY - rect.top);
  });

  new ResizeObserver(() => handlers.onResize()).observe(standCanvas);
  window.addEventListener("hashchange", handlers.onHashChange);
}
