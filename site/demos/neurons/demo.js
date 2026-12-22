import { loadNeurons } from "../../js/engines/neurons.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import {
  applyPreset,
  axonDtForTemp,
  axonDurationForState,
  formatHash,
  parseHash,
  PRESETS,
} from "./state.js";
import {
  drawAxonSpacetime,
  drawAxonTraces,
  drawFiCurveChart,
  drawGatesChart,
  drawMembraneChart,
  drawNetworkConductances,
  drawNetworkVoltages,
} from "./charts.js";
import {
  formatAxonReadouts,
  formatMembraneReadouts,
  formatNetworkReadouts,
  writeReadouts,
} from "./readouts.js";

let engine = null;
let state = parseHash(window.location.hash);

function setStatus(text, isError = false) {
  const el = document.getElementById("status-msg");
  if (!el) return;
  el.textContent = text;
  el.hidden = !text;
  el.classList.toggle("error", isError);
}

function syncControlsFromState() {
  // Top panel tabs
  for (const btn of document.querySelectorAll("[data-panel]")) {
    const active = btn.dataset.panel === state.panel;
    btn.setAttribute("aria-selected", active ? "true" : "false");
  }
  for (const sec of document.querySelectorAll("[data-panel-section]")) {
    sec.hidden = sec.dataset.panelSection !== state.panel;
  }

  // Preset pills within active panel
  for (const btn of document.querySelectorAll("[data-preset]")) {
    const active = btn.dataset.preset === state.preset;
    btn.setAttribute("aria-selected", active ? "true" : "false");
  }

  const presetInfo = PRESETS[state.preset];
  const summaryEl = document.getElementById("preset-summary");
  if (summaryEl && presetInfo) {
    summaryEl.textContent = presetInfo.summary;
  }

  // Membrane controls
  const curSlider = document.getElementById("membrane-current");
  const curVal = document.getElementById("membrane-current-val");
  if (curSlider) curSlider.value = state.currentUa.toFixed(1);
  if (curVal) curVal.textContent = `${state.currentUa.toFixed(1)} µA/cm²`;

  const mTempSlider = document.getElementById("membrane-temp");
  const mTempVal = document.getElementById("membrane-temp-val");
  if (mTempSlider) mTempSlider.value = state.membraneTempC.toFixed(1);
  if (mTempVal) mTempVal.textContent = `${state.membraneTempC.toFixed(1)} °C`;

  const secondSlider = document.getElementById("second-pulse");
  const secondVal = document.getElementById("second-pulse-val");
  if (secondSlider) secondSlider.value = state.secondPulseDelayMs.toFixed(1);
  if (secondVal) {
    secondVal.textContent =
      state.secondPulseDelayMs > 0 ? `+${state.secondPulseDelayMs.toFixed(1)} ms` : "Off";
  }

  const refSlider = document.getElementById("lif-refractory");
  const refVal = document.getElementById("lif-refractory-val");
  if (refSlider) refSlider.value = state.lifRefractoryMs.toFixed(1);
  if (refVal) refVal.textContent = `${state.lifRefractoryMs.toFixed(1)} ms`;

  // Axon controls
  const myelinToggle = document.getElementById("axon-myelin");
  if (myelinToggle) myelinToggle.checked = state.myelin;

  const helmToggle = document.getElementById("axon-helmholtz");
  if (helmToggle) helmToggle.checked = state.showHelmholtz;

  const aTempSlider = document.getElementById("axon-temp");
  const aTempVal = document.getElementById("axon-temp-val");
  if (aTempSlider) aTempSlider.value = state.axonTempC.toFixed(1);
  if (aTempVal) aTempVal.textContent = `${state.axonTempC.toFixed(1)} °C`;

  const endBtn = document.getElementById("axon-stim-end");
  if (endBtn) {
    endBtn.textContent = state.stimEnd === 0 ? "Stimulate: Near end →" : "Stimulate: ← Far end";
  }

  // Network controls
  const inhSlider = document.getElementById("net-inhibition");
  const inhVal = document.getElementById("net-inhibition-val");
  if (inhSlider) inhSlider.value = state.inhibitionG.toFixed(2);
  if (inhVal) inhVal.textContent = `${state.inhibitionG.toFixed(2)} mS/cm²`;

  const drvSlider = document.getElementById("net-drive");
  const drvVal = document.getElementById("net-drive-val");
  if (drvSlider) drvSlider.value = state.driveUa.toFixed(1);
  if (drvVal) drvVal.textContent = `${state.driveUa.toFixed(1)} µA/cm²`;

  const tauSlider = document.getElementById("net-tau");
  const tauVal = document.getElementById("net-tau-val");
  if (tauSlider) tauSlider.value = state.tauSynMs.toFixed(1);
  if (tauVal) tauVal.textContent = `${state.tauSynMs.toFixed(1)} ms`;
}

function renderMembrane() {
  const pulse1Start = 2.0;
  // If secondPulseDelayMs > 0, place second pulse relative to first pulse peak (~3.5 ms)
  const pulse2Start =
    state.secondPulseDelayMs > 0 ? pulse1Start + 1.5 + state.secondPulseDelayMs : 0.0;
  const pulse2Dur = state.secondPulseDelayMs > 0 ? 1.0 : 0.0;
  const dtMs = axonDtForTemp(state.membraneTempC);

  const hh = engine.simulateHh({
    pulse1Ua: state.currentUa,
    pulse1StartMs: pulse1Start,
    pulse1DurMs: state.pulseDurMs,
    pulse2Ua: state.currentUa,
    pulse2StartMs: pulse2Start,
    pulse2DurMs: pulse2Dur,
    tempC: state.membraneTempC,
    durationMs: 25.0,
    dtMs,
  });

  const fi = engine.simulateLifFiCurve({
    vRestMv: -70.0,
    vThMv: -55.0,
    rMohm: 10.0,
    tauMs: 10.0,
    refractoryMs: state.lifRefractoryMs,
    iMinNa: 0.0,
    iMaxNa: 4.0,
    count: 41,
  });

  drawMembraneChart(document.getElementById("membrane-v-canvas"), hh);
  drawGatesChart(document.getElementById("membrane-gates-canvas"), hh);
  drawFiCurveChart(document.getElementById("lif-fi-canvas"), fi);

  writeReadouts(
    document.getElementById("membrane-readouts"),
    formatMembraneReadouts(hh.metrics, fi.metrics),
  );
}

function renderAxon() {
  const durationMs = axonDurationForState(state);
  const dtMs = axonDtForTemp(state.axonTempC);

  const prop = engine.propagateAxon({
    myelinated: state.myelin,
    diameterUm: state.diameterUm,
    rIOhmCm: state.rIOhmCm,
    tempC: state.axonTempC,
    stimEnd: state.stimEnd,
    durationMs,
    dtMs,
  });

  drawAxonSpacetime(document.getElementById("axon-spacetime-canvas"), prop);

  let helm = null;
  let bareRefVel = null;

  if (state.showHelmholtz) {
    helm = engine.runHelmholtz({
      myelinated: state.myelin,
      diameterUm: state.diameterUm,
      rIOhmCm: state.rIOhmCm,
      tempC: state.axonTempC,
      durationMs: durationMs * 1.15,
      dtMs,
    });
    const titleEl = document.getElementById("axon-trace-title");
    if (titleEl) titleEl.textContent = "Helmholtz's 1850 two-site latency subtraction";
    drawAxonTraces(document.getElementById("axon-traces-canvas"), {
      times: helm.tMs,
      traceA: helm.nearTraceMv,
      traceB: helm.farTraceMv,
      labelA: `Near stim (${helm.metrics.nearPosMm.toFixed(1)} mm)`,
      labelB: `Far stim (${helm.metrics.farPosMm.toFixed(1)} mm)`,
      tA: helm.metrics.nearLatencyMs != null ? helm.metrics.nearLatencyMs + 0.5 : null,
      tB: helm.metrics.farLatencyMs != null ? helm.metrics.farLatencyMs + 0.5 : null,
    });
  } else {
    const titleEl = document.getElementById("axon-trace-title");
    if (titleEl) titleEl.textContent = "Two recording electrodes (A & B)";
    drawAxonTraces(document.getElementById("axon-traces-canvas"), {
      times: prop.frameTimesMs,
      traceA: prop.elecAV,
      traceB: prop.elecBV,
      labelA: `Electrode A (${prop.metrics.elecAPosMm.toFixed(1)} mm)`,
      labelB: `Electrode B (${prop.metrics.elecBPosMm.toFixed(1)} mm)`,
      tA: prop.metrics.arrivalAMs,
      tB: prop.metrics.arrivalBMs,
    });
  }

  if (state.myelin) {
    const bareRef = engine.propagateAxon({
      myelinated: false,
      diameterUm: state.diameterUm,
      rIOhmCm: state.rIOhmCm,
      tempC: state.axonTempC,
      stimEnd: 0,
      durationMs: Math.max(8.0, durationMs * 1.4),
      dtMs,
    });
    bareRefVel = bareRef.metrics.velocityMPerS;
  }

  writeReadouts(
    document.getElementById("axon-readouts"),
    formatAxonReadouts(prop.metrics, helm ? helm.metrics : null, bareRefVel),
  );
}

function renderNetwork() {
  const osc = engine.simulateOscillator({
    inhibitionG: state.inhibitionG,
    driveUa: state.driveUa,
    tauSynMs: state.tauSynMs,
    delayMs: state.delayMs,
    durationMs: 120.0,
    dtMs: 0.02,
  });

  drawNetworkVoltages(document.getElementById("network-v-canvas"), osc);
  drawNetworkConductances(document.getElementById("network-g-canvas"), osc);
  writeReadouts(
    document.getElementById("network-readouts"),
    formatNetworkReadouts(osc.metrics),
  );
}

function renderAll() {
  if (!engine) return;
  syncControlsFromState();

  const nextHash = formatHash(state);
  if (window.location.hash !== nextHash) {
    window.history.replaceState(null, "", nextHash);
  }

  if (state.panel === "membrane") renderMembrane();
  else if (state.panel === "axon") renderAxon();
  else renderNetwork();
}

function wireEvents() {
  for (const btn of document.querySelectorAll("[data-panel]")) {
    btn.addEventListener("click", () => {
      const panel = btn.dataset.panel;
      const defaultPreset =
        panel === "membrane" ? "suprathreshold" : panel === "axon" ? "helmholtz" : "oscillator";
      state = applyPreset(state, defaultPreset);
      renderAll();
    });
  }

  for (const btn of document.querySelectorAll("[data-preset]")) {
    btn.addEventListener("click", () => {
      state = applyPreset(state, btn.dataset.preset);
      renderAll();
    });
  }

  const bindRange = (id, fn) => {
    const el = document.getElementById(id);
    if (el) el.addEventListener("input", () => { fn(Number(el.value)); renderAll(); });
  };

  bindRange("membrane-current", (v) => { state.currentUa = v; });
  bindRange("membrane-temp", (v) => { state.membraneTempC = v; });
  bindRange("second-pulse", (v) => { state.secondPulseDelayMs = v; });
  bindRange("lif-refractory", (v) => { state.lifRefractoryMs = v; });

  const myelinEl = document.getElementById("axon-myelin");
  if (myelinEl) {
    myelinEl.addEventListener("change", () => {
      state.myelin = myelinEl.checked;
      if (state.myelin) {
        state.diameterUm = 10.0;
        state.rIOhmCm = 100.0;
        state.preset = "myelinated";
      } else {
        state.preset = state.diameterUm >= 200 ? "helmholtz" : "bare-10um";
      }
      renderAll();
    });
  }

  const helmEl = document.getElementById("axon-helmholtz");
  if (helmEl) {
    helmEl.addEventListener("change", () => {
      state.showHelmholtz = helmEl.checked;
      renderAll();
    });
  }

  bindRange("axon-temp", (v) => { state.axonTempC = v; });

  const stimEndBtn = document.getElementById("axon-stim-end");
  if (stimEndBtn) {
    stimEndBtn.addEventListener("click", () => {
      state.stimEnd = state.stimEnd === 0 ? 1 : 0;
      renderAll();
    });
  }

  bindRange("net-inhibition", (v) => { state.inhibitionG = v; });
  bindRange("net-drive", (v) => { state.driveUa = v; });
  bindRange("net-tau", (v) => { state.tauSynMs = v; });

  window.addEventListener("hashchange", () => {
    state = parseHash(window.location.hash);
    renderAll();
  });
  window.addEventListener("resize", () => renderAll());
}

async function init() {
  wireEvents();
  syncControlsFromState();
  try {
    engine = await loadNeurons();
    setStatus("");
    renderAll();
    markReadyAfterFirstFrame();
  } catch (err) {
    setStatus(`Failed to load neurons WASM engine: ${err.message}`, true);
  }
}

init();
