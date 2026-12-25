import { loadHemodynamics } from "../../js/engines/hemodynamics.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import {
  buildNeuralDrive,
  COMPLIANT_COMPLIANCE,
  defaultState,
  findPeakAndUndershoot,
  formatHash,
  parseHash,
  PRESETS,
  PULSE_DT_S,
  PULSE_DURATION_S,
  TIMELINE_DT_S,
  TIMELINE_DURATION_S,
  toggleEventAtTime,
} from "./state.js";
import { drawBalloonChart, drawPulseChart, drawTimelineChart } from "./charts.js";
import {
  formatBalloonReadouts,
  formatPulseReadouts,
  formatTimelineReadouts,
  summarizeBalloon,
  writeReadouts,
} from "./readouts.js";

let engine = null;
let state = parseHash(window.location.hash);
let timelineGeom = null;

function setStatus(text, isError = false) {
  const el = document.getElementById("status-msg");
  if (!el) return;
  el.textContent = text;
  el.hidden = !text;
  el.classList.toggle("error", isError);
}

function syncControlsFromState() {
  for (const btn of document.querySelectorAll("[data-preset]")) {
    const active = btn.dataset.preset === state.preset;
    btn.setAttribute("aria-selected", active ? "true" : "false");
  }
  const summaryEl = document.getElementById("preset-summary");
  if (summaryEl) {
    const presetInfo = PRESETS[state.preset] ?? PRESETS.single;
    summaryEl.textContent = presetInfo.summary;
  }
  const compSlider = document.getElementById("compliance-slider");
  const compVal = document.getElementById("compliance-value");
  if (compSlider) compSlider.value = state.compliance.toFixed(2);
  if (compVal) compVal.textContent = `${state.compliance.toFixed(2)} mL/mmHg`;

  const resSlider = document.getElementById("resistance-slider");
  const resVal = document.getElementById("resistance-value");
  if (resSlider) resSlider.value = state.resistance.toFixed(2);
  if (resVal) resVal.textContent = `${state.resistance.toFixed(2)} mmHg·s/mL`;

  const deconvToggle = document.getElementById("deconv-toggle");
  if (deconvToggle) deconvToggle.checked = state.showDeconvolution;
}

function renderAll() {
  if (!engine) return;
  syncControlsFromState();

  const nextHash = formatHash(state);
  if (window.location.hash !== nextHash) {
    window.history.replaceState(null, "", nextHash);
  }

  // 1. Canonical HRF response (events or sustained block)
  let hrfSeries;
  if (state.mode === "block") {
    hrfSeries = engine.convolveBlock(
      state.blockStart,
      state.blockDuration,
      1.0,
      TIMELINE_DT_S,
      TIMELINE_DURATION_S,
      false,
    );
  } else {
    const evList = state.events.map((onset) => ({ onset, amplitude: 1.0 }));
    hrfSeries = engine.convolveEvents(evList, TIMELINE_DT_S, TIMELINE_DURATION_S, false);
  }

  // Optional ridge deconvolution (downsampled to 0.5 s for crisp 69x69 solve)
  let deconvSeries = null;
  if (state.showDeconvolution) {
    const stride = 10;
    const coarse = [];
    for (let i = 0; i < hrfSeries.length; i += stride) coarse.push(hrfSeries[i]);
    const coarseRec = engine.deconvolve(coarse, TIMELINE_DT_S * stride, 0.015);
    deconvSeries = new Array(hrfSeries.length);
    for (let i = 0; i < hrfSeries.length; i++) {
      const idx = Math.min(coarseRec.length - 1, Math.floor(i / stride));
      deconvSeries[i] = coarseRec[idx];
    }
  }

  // 2. Nonlinear Balloon–Windkessel response
  const neuralDrive = buildNeuralDrive(state, TIMELINE_DURATION_S, TIMELINE_DT_S);
  const balloon = engine.simulateBalloon(neuralDrive, TIMELINE_DT_S, state.restingVolumeMl, 3.0);
  const balloonBoldPct = balloon.bold.map((b) => b * 100.0);

  const peakInfo = findPeakAndUndershoot(hrfSeries, TIMELINE_DT_S);
  const onsetRef = state.mode === "block" ? state.blockStart : (state.events[0] ?? 0);

  const timelineCanvas = document.getElementById("timeline-canvas");
  timelineGeom = drawTimelineChart(timelineCanvas, {
    state,
    durationS: TIMELINE_DURATION_S,
    dtS: TIMELINE_DT_S,
    hrfSeries,
    balloonBoldPct,
    deconvSeries,
    peakInfo,
  });

  // Balloon chart + arterial Windkessel pulse wave
  const balloonCanvas = document.getElementById("balloon-canvas");
  drawBalloonChart(balloonCanvas, {
    durationS: TIMELINE_DURATION_S,
    dtS: TIMELINE_DT_S,
    flow: balloon.flow,
    volume: balloon.volume,
    deoxyHb: balloon.deoxyHb,
  });

  const balloonSummary = summarizeBalloon(balloon, balloonBoldPct);

  // 3. Arterial Windkessel pulse wave + compliant reference
  const pulse = engine.simulateWindkessel({
    resistance: state.resistance,
    compliance: state.compliance,
    impedance: state.impedance,
    durationSeconds: PULSE_DURATION_S,
    dtSeconds: PULSE_DT_S,
  });
  const compliantRef = engine.simulateWindkessel({
    resistance: state.resistance,
    compliance: COMPLIANT_COMPLIANCE,
    impedance: 0.05,
    durationSeconds: PULSE_DURATION_S,
    dtSeconds: PULSE_DT_S,
  });

  const pulseCanvas = document.getElementById("pulse-canvas");
  drawPulseChart(pulseCanvas, {
    durationS: PULSE_DURATION_S,
    dtS: PULSE_DT_S,
    arterialPressure: pulse.arterialPressure,
    referencePressure: compliantRef.arterialPressure,
    metrics: pulse.metrics,
  });

  writeReadouts(document, {
    timeline: formatTimelineReadouts(peakInfo, onsetRef, balloonSummary.peakBoldPct),
    balloon: formatBalloonReadouts(balloonSummary),
    pulse: formatPulseReadouts(pulse.metrics, compliantRef.metrics),
  });
}

function bindEvents() {
  for (const btn of document.querySelectorAll("[data-preset]")) {
    btn.addEventListener("click", () => {
      state = defaultState(btn.dataset.preset);
      renderAll();
    });
  }

  document.getElementById("clear-events-btn").addEventListener("click", () => {
    state.mode = "events";
    state.events = [];
    renderAll();
  });

  document.getElementById("deconv-toggle").addEventListener("change", (e) => {
    state.showDeconvolution = e.target.checked;
    renderAll();
  });

  document.getElementById("compliance-slider").addEventListener("input", (e) => {
    state.compliance = Number(e.target.value);
    renderAll();
  });

  document.getElementById("resistance-slider").addEventListener("input", (e) => {
    state.resistance = Number(e.target.value);
    renderAll();
  });

  document.getElementById("timeline-canvas").addEventListener("click", (e) => {
    if (!timelineGeom) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const x = e.clientX - rect.left;
    const t = ((x - timelineGeom.padLeft) / timelineGeom.plotWidth) * timelineGeom.durationS;
    if (t < 0 || t > timelineGeom.durationS) return;
    state.mode = "events";
    state.events = toggleEventAtTime(state.events, t);
    renderAll();
  });

  window.addEventListener("hashchange", () => {
    state = parseHash(window.location.hash);
    renderAll();
  });

  window.addEventListener("resize", () => renderAll());
}

async function main() {
  bindEvents();
  try {
    engine = await loadHemodynamics();
    setStatus("");
    renderAll();
    markReadyAfterFirstFrame();
  } catch (err) {
    setStatus(`Could not load hemodynamics WebAssembly bridge: ${err.message}`, true);
    console.error(err);
  }
}

main();
