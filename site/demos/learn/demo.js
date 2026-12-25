// demo.js — interactive controller for the Learn engine demo.

import { loadLearn } from "../../js/engines/learn.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { applyPreset, formatHash, parseHash, PRESETS } from "./state.js";
import {
  defaultPresetForPanel,
  formatMaskedReadouts,
  formatOverfitReadouts,
  formatProbeReadouts,
  formatScalingReadouts,
} from "./readouts.js";
import {
  drawAttentionChart,
  drawMaskedHeatmaps,
  drawOverfitCurveChart,
  drawOverfitWeightsChart,
  drawProbeLossChart,
  drawRvqErrorChart,
  drawScalingAccuracyChart,
  drawScalingLawChart,
} from "./charts.js";

let engine = null;
let state = parseHash(window.location.hash);

function setStatus(text, isError = false) {
  const el = document.getElementById("status-msg");
  if (!el) return;
  el.textContent = text;
  el.hidden = !text;
  el.classList.toggle("error", isError);
}

function setText(id, text) {
  const el = document.getElementById(id);
  if (el) el.textContent = text;
}

function syncControlsFromState() {
  for (const btn of document.querySelectorAll("[data-panel]")) {
    btn.setAttribute("aria-selected", btn.dataset.panel === state.panel ? "true" : "false");
  }
  for (const sec of document.querySelectorAll("[data-panel-section]")) {
    sec.hidden = sec.dataset.panelSection !== state.panel;
  }
  for (const btn of document.querySelectorAll("[data-preset]")) {
    btn.setAttribute("aria-selected", btn.dataset.preset === state.preset ? "true" : "false");
  }

  const presetInfo = PRESETS[state.preset];
  if (presetInfo) setText("preset-summary", presetInfo.summary);

  const probeNoise = document.getElementById("probe-noise");
  if (probeNoise) probeNoise.value = state.noise.toFixed(2);
  setText("probe-noise-val", state.noise.toFixed(2));

  const featSlider = document.getElementById("overfit-features");
  if (featSlider) featSlider.value = String(state.features);
  setText("overfit-features-val", String(state.features));

  const exSlider = document.getElementById("overfit-examples");
  if (exSlider) exSlider.value = String(state.examples);
  setText("overfit-examples-val", String(state.examples));

  const ridgeSlider = document.getElementById("overfit-ridge");
  if (ridgeSlider) ridgeSlider.value = state.ridge.toFixed(2);
  setText("overfit-ridge-val", state.ridge.toFixed(2));

  const maskSlider = document.getElementById("masked-ratio");
  if (maskSlider) maskSlider.value = Math.round(state.maskRatio * 100);
  setText("masked-ratio-val", `${Math.round(state.maskRatio * 100)}%`);

  const rvqSlider = document.getElementById("masked-rvq");
  if (rvqSlider) rvqSlider.value = String(state.rvqLevels);
  setText("masked-rvq-val", String(state.rvqLevels));

  const scaleNoise = document.getElementById("scaling-noise");
  if (scaleNoise) scaleNoise.value = state.noise.toFixed(2);
  setText("scaling-noise-val", state.noise.toFixed(2));
}

function applyReadouts(map) {
  for (const [id, text] of Object.entries(map)) {
    setText(id, text);
  }
}

function renderProbes() {
  const res = engine.compareProbes({
    taskMode: state.taskMode,
    noise: state.noise,
    seed: state.seed,
  });
  drawProbeLossChart(document.getElementById("chart-probe-loss"), res);
  drawAttentionChart(document.getElementById("chart-probe-attn"), res, state.taskMode);
  applyReadouts(formatProbeReadouts(res.metrics));
}

function renderOverfit() {
  const res = engine.sweepOverfitting({
    features: state.features,
    nTrain: state.examples,
    l2: state.ridge,
    seed: state.seed,
  });
  drawOverfitCurveChart(document.getElementById("chart-overfit-curve"), res);
  drawOverfitWeightsChart(document.getElementById("chart-overfit-weights"), res);
  applyReadouts(formatOverfitReadouts(res.metrics));
}

function renderMasked() {
  const res = engine.restoreMasked({
    maskRatio: state.maskRatio,
    rvqLevels: state.rvqLevels,
    noise: state.noise,
    seed: state.seed,
  });
  drawMaskedHeatmaps(document.getElementById("chart-masked-heatmaps"), res);
  drawRvqErrorChart(document.getElementById("chart-rvq-mse"), res);
  applyReadouts(formatMaskedReadouts(res.metrics));
}

function renderScaling() {
  const res = engine.fitScalingLaw({
    noise: state.noise,
    seed: state.seed,
  });
  drawScalingLawChart(document.getElementById("chart-scaling-loglog"), res);
  drawScalingAccuracyChart(document.getElementById("chart-scaling-acc"), res);
  applyReadouts(formatScalingReadouts(res.metrics));
}

function renderActive() {
  if (!engine) return;
  syncControlsFromState();
  try {
    if (state.panel === "probes") renderProbes();
    else if (state.panel === "overfit") renderOverfit();
    else if (state.panel === "masked") renderMasked();
    else if (state.panel === "scaling") renderScaling();
    setStatus("");
  } catch (err) {
    setStatus(`Simulation error: ${err.message}`, true);
  }
}

function updateHashAndRender() {
  const nextHash = formatHash(state);
  if (window.location.hash !== nextHash) {
    history.replaceState(null, "", nextHash);
  }
  renderActive();
}

function wireEvents() {
  for (const btn of document.querySelectorAll("[data-panel]")) {
    btn.addEventListener("click", () => {
      state = applyPreset(state, defaultPresetForPanel(btn.dataset.panel));
      updateHashAndRender();
    });
  }

  for (const btn of document.querySelectorAll("[data-preset]")) {
    btn.addEventListener("click", () => {
      state = applyPreset(state, btn.dataset.preset);
      updateHashAndRender();
    });
  }

  const bindSlider = (id, fn) => {
    const el = document.getElementById(id);
    if (!el) return;
    el.addEventListener("input", () => {
      fn(Number(el.value));
      updateHashAndRender();
    });
  };

  bindSlider("probe-noise", (v) => {
    state.noise = v;
  });
  bindSlider("overfit-features", (v) => {
    state.features = Math.round(v);
  });
  bindSlider("overfit-examples", (v) => {
    state.examples = Math.round(v);
  });
  bindSlider("overfit-ridge", (v) => {
    state.ridge = v;
  });
  bindSlider("masked-ratio", (v) => {
    state.maskRatio = v / 100;
  });
  bindSlider("masked-rvq", (v) => {
    state.rvqLevels = Math.round(v);
  });
  bindSlider("scaling-noise", (v) => {
    state.noise = v;
  });

  window.addEventListener("hashchange", () => {
    state = parseHash(window.location.hash);
    renderActive();
  });
  window.addEventListener("resize", () => renderActive());
}

async function init() {
  wireEvents();
  syncControlsFromState();
  setStatus("Loading simbiguity-learn WebAssembly engine…");
  try {
    engine = await loadLearn();
    renderActive();
    markReadyAfterFirstFrame();
  } catch (err) {
    setStatus(`Failed to load simbiguity-learn WASM: ${err.message}`, true);
  }
}

init();
