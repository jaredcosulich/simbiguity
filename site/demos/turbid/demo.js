import { loadTurbid } from "../../js/engines/turbid.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { PRESETS, applyPreset, parseHash, serializeHash } from "./state.js";
import {
  formatControlLabels,
  formatHandReadouts,
  formatHeadReadouts,
  formatSlabReadouts,
  renderReadoutsHtml,
} from "./readouts.js";
import { drawReflectanceCurve, drawSlabCrossSection } from "./render-slab.js";
import { drawHeadLayers, drawHeadSpectra } from "./render-head.js";
import { drawFingerCandle, drawMaterialsGlow } from "./render-hand.js";

let engine = null;
let state = parseHash(window.location.hash);

const $ = (id) => document.getElementById(id);

function setStatus(msg, isError = false) {
  const el = $("status-msg");
  if (!el) return;
  if (!msg) {
    el.hidden = true;
    el.textContent = "";
    el.classList.remove("error");
    return;
  }
  el.hidden = false;
  el.textContent = msg;
  el.classList.toggle("error", isError);
}

function renderReadouts(containerId, pairs) {
  const el = $(containerId);
  if (!el) return;
  el.innerHTML = renderReadoutsHtml(pairs);
}

function syncControls() {
  document.querySelectorAll("[data-panel]").forEach((btn) => {
    btn.setAttribute("aria-selected", String(btn.dataset.panel === state.panel));
  });
  document.querySelectorAll("[data-panel-section]").forEach((sec) => {
    sec.hidden = sec.dataset.panelSection !== state.panel;
  });
  document.querySelectorAll("[data-preset]").forEach((btn) => {
    btn.setAttribute("aria-selected", String(btn.dataset.preset === state.preset));
  });

  const preset = PRESETS[state.preset];
  const sumEl = $("preset-summary");
  if (sumEl) {
    sumEl.textContent = preset ? preset.summary : "Explore light scattering and absorption.";
  }

  $("slab-rho").value = String(state.rhoMm);
  $("slab-mua").value = String(state.muA);
  $("slab-musp").value = String(state.muSPrime);
  $("head-hbo2").value = String(state.brainDeltaHbo2);
  $("head-hbr").value = String(state.brainDeltaHbr);
  $("head-scalp").value = String(state.scalpDeltaHbt);
  $("head-rho").value = String(state.longRhoMm);
  $("hand-thick").value = String(state.thicknessMm);
  $("hand-oxy").value = String(Math.round(state.oxygenation * 100));
  $("hand-mel").value = String(Math.round(state.melanin * 100));

  for (const [id, text] of Object.entries(formatControlLabels(state))) {
    $(id).textContent = text;
  }
}

function evaluateAndRender() {
  if (!engine) return;
  syncControls();
  try {
    if (state.panel === "slab") {
      const data = engine.evalSlab({
        muA: state.muA,
        muSPrime: state.muSPrime,
        g: 0.85,
        nIn: 1.4,
        rhoMm: state.rhoMm,
        photons: state.photons,
        seed: 42,
      });
      drawSlabCrossSection($("slab-cross-canvas"), data, state.rhoMm);
      drawReflectanceCurve($("slab-curve-canvas"), data, state.rhoMm);
      renderReadouts("slab-readouts", formatSlabReadouts(data.summary));
    } else if (state.panel === "head") {
      const data = engine.evalHead({
        brainDeltaHbo2: state.brainDeltaHbo2,
        brainDeltaHbr: state.brainDeltaHbr,
        scalpDeltaHbt: state.scalpDeltaHbt,
        longRhoMm: state.longRhoMm,
        shortRhoMm: state.shortRhoMm,
        seed: 101,
      });
      drawHeadLayers($("head-layers-canvas"), data);
      drawHeadSpectra($("head-spectra-canvas"), data);
      renderReadouts("head-readouts", formatHeadReadouts(data.summary));
    } else {
      const data = engine.evalHand({
        thicknessMm: state.thicknessMm,
        oxygenation: state.oxygenation,
        melanin: state.melanin,
        seed: 7,
      });
      drawFingerCandle($("hand-finger-canvas"), data);
      drawMaterialsGlow($("hand-materials-canvas"), data);
      renderReadouts("hand-readouts", formatHandReadouts(data));
    }
    setStatus("");
  } catch (err) {
    setStatus(`Simulation error: ${err.message}`, true);
  }
}

function updateUrl() {
  const next = serializeHash(state);
  if (window.location.hash !== next) {
    history.replaceState(null, "", next);
  }
}

function bindEvents() {
  document.querySelectorAll("[data-panel]").forEach((btn) => {
    btn.addEventListener("click", () => {
      const panel = btn.dataset.panel;
      const defaultPreset = panel === "slab" ? "banana-25" : panel === "head" ? "burst" : "candle-finger";
      state = applyPreset(state, defaultPreset);
      updateUrl();
      evaluateAndRender();
    });
  });

  document.querySelectorAll("[data-preset]").forEach((btn) => {
    btn.addEventListener("click", () => {
      state = applyPreset(state, btn.dataset.preset);
      updateUrl();
      evaluateAndRender();
    });
  });

  const bindRange = (id, key, scale = 1) => {
    $(id).addEventListener("input", (e) => {
      state[key] = Number(e.target.value) * scale;
      updateUrl();
      evaluateAndRender();
    });
  };
  bindRange("slab-rho", "rhoMm");
  bindRange("slab-mua", "muA");
  bindRange("slab-musp", "muSPrime");
  bindRange("head-hbo2", "brainDeltaHbo2");
  bindRange("head-hbr", "brainDeltaHbr");
  bindRange("head-scalp", "scalpDeltaHbt");
  bindRange("head-rho", "longRhoMm");
  bindRange("hand-thick", "thicknessMm");
  bindRange("hand-oxy", "oxygenation", 0.01);
  bindRange("hand-mel", "melanin", 0.01);

  window.addEventListener("hashchange", () => {
    state = parseHash(window.location.hash);
    evaluateAndRender();
  });
  window.addEventListener("resize", evaluateAndRender);
}

async function boot() {
  setStatus("Loading simbiguity-turbid WebAssembly module…");
  bindEvents();
  try {
    engine = await loadTurbid();
    evaluateAndRender();
    markReadyAfterFirstFrame();
  } catch (err) {
    setStatus(`Failed to load WASM bridge: ${err.message}`, true);
  }
}

boot();
