// crystal-studio.js — interactive "Grow a snowflake" Nakaya–Libbrecht diagram
// and Rust-rendered hexagonal crystal preview for the winter demo.

import {
  bindNakayaDrag,
  drawNakayaDiagram,
  nakayaToPixel,
  pixelToNakaya,
} from "./nakaya-diagram.js";
import { CRYSTAL_PRESETS } from "./state.js";

export { drawNakayaDiagram, nakayaToPixel, pixelToNakaya };

/** Formats a crystal's layer trajectory as a concise human-readable summary. */
export function formatPathSummary(layers) {
  return layers
    .map((l, i) => `L${i + 1}: ${l.tempC.toFixed(0)} °C, σ=${l.supersat.toFixed(2)} (${l.steps})`)
    .join(" → ");
}

/** Formats crystal telemetry from `SnowCrystal.readouts()` into element id -> text pairs. */
export function formatCrystalReadouts(r, layers) {
  const habitLabel = r.habit.charAt(0).toUpperCase() + r.habit.slice(1);
  const modelLabel = r.model === "gravner-griffeath"
    ? "Gravner–Griffeath (2009)"
    : "Reiter (2005)";
  return {
    "c-habit": habitLabel,
    "c-model": modelLabel,
    "c-steps": `${r.step_count}`,
    "c-cells": `${r.frozen_cells} cells (r=${r.max_radius})`,
    "c-fill": `${(r.fill_ratio * 100).toFixed(1)}%`,
    "c-ratio": `${r.c_to_a_ratio.toFixed(2)}`,
    "c-sym": r.symmetry_error === 0 ? "0.000000 (exact 60°)" : r.symmetry_error.toExponential(2),
    "c-temp": `${r.temp_c.toFixed(1)} °C`,
    "c-sup": `σ = ${r.supersaturation.toFixed(2)}`,
    "c-params": r.model === "gravner-griffeath"
      ? `ρ=${r.gg_rho.toFixed(2)}, β=${r.gg_beta.toFixed(2)}`
      : `β=${r.reiter_beta.toFixed(2)}, γ=${r.reiter_gamma.toFixed(4)}`,
    "c-path": formatPathSummary(layers),
  };
}

/** Creates and drives the interactive "Grow a snowflake" studio controller. */
export function createCrystalStudio(doc, snowApi, onStateChange) {
  const crystalCanvas = doc.getElementById("crystal-view");
  const nakayaCanvas = doc.getElementById("nakaya-canvas");
  const modelSelect = doc.getElementById("crystal-model");
  const stepBtn = doc.getElementById("crystal-step");
  const regrowBtn = doc.getElementById("crystal-regrow");

  let crystal = null;
  let currentModel = "reiter";
  let currentPreset = "dendrite";
  let layers = CRYSTAL_PRESETS.dendrite.layers.map((l) => ({ ...l }));

  const render = () => {
    if (!crystal || !crystalCanvas) return;
    const w = crystalCanvas.width;
    const h = crystalCanvas.height;
    const ctx = crystalCanvas.getContext("2d");
    const rgba = crystal.render(w, h);
    ctx.putImageData(new ImageData(rgba, w, h), 0, 0);

    if (nakayaCanvas) drawNakayaDiagram(nakayaCanvas, layers);

    const formatted = formatCrystalReadouts(crystal.readouts(), layers);
    for (const [id, text] of Object.entries(formatted)) {
      const el = doc.getElementById(id);
      if (el) el.textContent = text;
    }
  };

  const rebuild = () => {
    crystal?.free();
    const first = layers[0] || { tempC: -15, supersat: 0.24, steps: 90 };
    crystal = snowApi.crystal({
      model: currentModel,
      tempC: first.tempC,
      supersaturation: first.supersat,
      radius: 48,
      seed: 1,
    });
    crystal.growThrough(layers);
    render();
  };

  const loadState = (preset, model) => {
    currentPreset = CRYSTAL_PRESETS[preset] ? preset : "dendrite";
    currentModel = model === "gravner-griffeath" ? "gravner-griffeath" : "reiter";
    layers = CRYSTAL_PRESETS[currentPreset].layers.map((l) => ({ ...l }));
    if (modelSelect) modelSelect.value = currentModel;
    for (const btn of doc.querySelectorAll("[data-crystal-preset]")) {
      btn.setAttribute(
        "aria-pressed",
        btn.dataset.crystalPreset === currentPreset ? "true" : "false",
      );
    }
    const info = CRYSTAL_PRESETS[currentPreset];
    const titleEl = doc.getElementById("scene-title");
    if (titleEl) titleEl.textContent = info.title;
    const blurbEl = doc.getElementById("scene-blurb");
    if (blurbEl) blurbEl.textContent = info.blurb;
    rebuild();
  };

  for (const btn of doc.querySelectorAll("[data-crystal-preset]")) {
    btn.addEventListener("click", () => onStateChange({ preset: btn.dataset.crystalPreset }));
  }
  if (modelSelect) {
    modelSelect.addEventListener("change", () => onStateChange({ model: modelSelect.value }));
  }
  if (stepBtn) {
    stepBtn.addEventListener("click", () => {
      if (!crystal) return;
      crystal.step(10);
      if (layers.length > 0) layers[layers.length - 1].steps += 10;
      render();
    });
  }
  if (regrowBtn) {
    regrowBtn.addEventListener("click", () => rebuild());
  }
  if (nakayaCanvas) {
    bindNakayaDrag(
      nakayaCanvas,
      () => layers,
      (nextLayers) => {
        layers = nextLayers;
        rebuild();
      },
      () => {
        for (const btn of doc.querySelectorAll("[data-crystal-preset]")) {
          btn.setAttribute("aria-pressed", "false");
        }
      },
    );
  }

  return {
    loadState,
    free: () => {
      crystal?.free();
      crystal = null;
    },
  };
}
