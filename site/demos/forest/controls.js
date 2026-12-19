// controls.js — DOM readout sync and input wiring for the 3D Forest Succession demo.

import { formatHoverHint } from "./readouts.js";
import { PRESET_DEFAULTS, seasonSlugForDoy } from "./state.js";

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

/** Formats day-of-year and air temperature for the season dial readout. */
export function formatSeasonLabel(doy, tempC) {
  const slug = seasonSlugForDoy(doy);
  const name = slug === "custom" ? "Season" : slug[0].toUpperCase() + slug.slice(1);
  return `${name} · Day ${Math.round(doy)} (${Math.round(tempC)} °C)`;
}

/** Syncs tabs, tool/season/camera toggles, year & season sliders, play label, and Yoda card visibility. */
export function syncControlsUi(state, playing, yodaCard) {
  const def = PRESET_DEFAULTS[state.preset];
  setElementText("scene-title", def.title);
  setElementText("scene-blurb", def.blurb);

  document.querySelectorAll("[data-preset]").forEach((btn) => {
    btn.setAttribute("aria-selected", String(btn.dataset.preset === state.preset));
  });
  document.querySelectorAll("[data-tool]").forEach((btn) => {
    btn.setAttribute("aria-pressed", String(btn.dataset.tool === state.tool));
  });
  const activeSeason = seasonSlugForDoy(state.doy);
  document.querySelectorAll("[data-season]").forEach((btn) => {
    btn.setAttribute("aria-pressed", String(btn.dataset.season === activeSeason));
  });
  document.querySelectorAll("[data-cam]").forEach((btn) => {
    btn.setAttribute("aria-pressed", String(btn.dataset.cam === state.cam));
  });
  const hillBtn = document.getElementById("toggle-hillside");
  if (hillBtn) hillBtn.setAttribute("aria-pressed", String(Boolean(state.hillside)));

  const slider = document.getElementById("year-slider");
  if (slider) {
    slider.max = String(def.maxYear);
    slider.value = String(Math.min(def.maxYear, state.year));
  }
  setElementText("year-val", `${state.year} yr`);

  const doySlider = document.getElementById("season-slider");
  if (doySlider) doySlider.value = String(Math.round(state.doy));
  setElementText("season-val", formatSeasonLabel(state.doy, state.tempC));

  const playBtn = document.getElementById("play-toggle");
  if (playBtn) playBtn.textContent = playing ? "Pause" : "Play centuries";
  if (yodaCard) yodaCard.hidden = state.preset !== "plantation";

  const canvas = document.getElementById("stand-view");
  if (canvas) {
    canvas.style.cursor = state.tool === "orbit" ? "grab" : "crosshair";
  }
}

/** Applies formatted stand readouts and canvas hint to the sidebar DOM. */
export function applyReadoutTexts(fmt, hoverTree, tool = "orbit") {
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
  setElementText("scene-hint", formatHoverHint(hoverTree, tool));
}

/** Attaches preset, tool, season, camera, timeline, disturbance, inspection, and canvas listeners. */
export function bindForestControls(standCanvas, handlers) {
  document.querySelectorAll("[data-preset]").forEach((btn) => {
    btn.addEventListener("click", () => handlers.onPreset(btn.dataset.preset));
  });

  document.querySelectorAll("[data-tool]").forEach((btn) => {
    btn.addEventListener("click", () => handlers.onTool(btn.dataset.tool));
  });

  document.querySelectorAll("[data-season]").forEach((btn) => {
    btn.addEventListener("click", () => handlers.onSeasonPreset(btn.dataset.season));
  });

  document.querySelectorAll("[data-cam]").forEach((btn) => {
    btn.addEventListener("click", () => handlers.onCameraPreset(btn.dataset.cam));
  });

  const slider = document.getElementById("year-slider");
  if (slider) {
    slider.addEventListener("input", () => handlers.onYearScrub(Number(slider.value)));
  }

  const seasonSlider = document.getElementById("season-slider");
  if (seasonSlider) {
    seasonSlider.addEventListener("input", () => handlers.onSeasonScrub(Number(seasonSlider.value)));
  }

  document.getElementById("toggle-hillside")?.addEventListener("click", handlers.onHillsideToggle);
  document.getElementById("play-toggle")?.addEventListener("click", handlers.onPlayToggle);
  document.getElementById("step-10")?.addEventListener("click", () => handlers.onStep(10));
  document.getElementById("step-50")?.addEventListener("click", () => handlers.onStep(50));
  document.getElementById("reset-clearing")?.addEventListener("click", handlers.onReset);
  document.getElementById("trigger-storm")?.addEventListener("click", handlers.onStorm);
  document.getElementById("trigger-fire")?.addEventListener("click", handlers.onFire);
  document.getElementById("inspect-tallest")?.addEventListener("click", handlers.onInspectTallest);

  standCanvas.addEventListener("click", (ev) => {
    const rect = standCanvas.getBoundingClientRect();
    handlers.onCanvasClick(rect.width, rect.height, ev.clientX - rect.left, ev.clientY - rect.top);
  });

  const observer = new ResizeObserver(() => handlers.onResize());
  observer.observe(standCanvas);
  window.addEventListener("hashchange", handlers.onHashChange);
  return { observer };
}
