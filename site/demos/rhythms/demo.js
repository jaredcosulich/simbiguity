// Interactive Rhythms engine demo driven by simbiguity-rhythms-wasm.

import { loadRhythms } from "../../js/engines/rhythms.js";
import { markReadyAfterFirstFrame } from "../../js/frame-pacer.js";
import { formatHash, parseHash } from "./state.js";
import { drawFireflyRing, drawOrderChart } from "./fireflies-view.js";
import { drawMetronomes, drawPairChart } from "./pair-view.js";
import { drawEegTrace, drawSpectrumChart } from "./cortex-view.js";
import {
  updateCortexReadouts,
  updateFireflyReadouts,
  updatePairReadouts,
} from "./readouts.js";
import { syncTabsAndControls, wireEvents } from "./controls.js";

const byId = (id) => document.getElementById(id);

let api = null;
let state = parseHash(window.location.hash);
let playing = false;
let rafId = 0;

function showStatus(msg, isError = false) {
  const el = byId("status-msg");
  if (!msg) {
    el.hidden = true;
    return;
  }
  el.textContent = msg;
  el.className = isError ? "error" : "";
  el.hidden = false;
}

function updateHash() {
  const next = formatHash(state);
  if (window.location.hash !== next) {
    history.replaceState(null, "", next);
  }
}

function syncControls() {
  syncTabsAndControls(state, playing, document, byId);
}

function renderStatic() {
  syncControls();
  updateHash();
  if (!api) return;

  if (state.panel === "fireflies") {
    const snap = api.evalKuramoto({
      n: state.n,
      centerOmega: 3.2,
      gamma: state.gamma,
      coupling: state.k,
      noise: state.noise,
      duration: state.t,
      dt: 0.02,
      seed: state.seed,
    });
    drawFireflyRing(byId("firefly-canvas"), snap);
    drawOrderChart(byId("order-canvas"), snap, state.k);
    updateFireflyReadouts(snap, state.k, byId);
  } else if (state.panel === "pair") {
    const base = 3.0;
    const snap = api.evalPair({
      omega1: base + 0.5 * state.dw,
      omega2: base - 0.5 * state.dw,
      coupling: state.pairK,
      antiPhase: state.antiPhase,
      phi0: state.phi0,
      duration: state.t,
      dt: 0.02,
    });
    drawMetronomes(byId("metronome-canvas"), snap, state.antiPhase);
    drawPairChart(byId("pair-canvas"), snap);
    updatePairReadouts(snap, state, byId);
  } else if (state.panel === "cortex") {
    const snap = api.evalCortex({
      inputMean: state.input,
      inputNoise: state.cortexNoise,
      warmupS: 2.0,
      durationS: 4.096,
      sampleRateHz: 250.0,
      seed: state.seed,
    });
    drawEegTrace(byId("eeg-canvas"), snap);
    drawSpectrumChart(byId("spectrum-canvas"), snap);
    updateCortexReadouts(snap, byId);
  }
}

function stopLive() {
  playing = false;
  if (rafId) {
    cancelAnimationFrame(rafId);
    rafId = 0;
  }
  syncControls();
}

function startLive() {
  if (!api) return;
  stopLive();
  playing = true;
  state.frozen = false;

  if (state.panel === "fireflies") {
    api.initLiveKuramoto({
      n: state.n,
      centerOmega: 3.2,
      gamma: state.gamma,
      coupling: state.k,
      noise: state.noise,
      seed: state.seed,
    });
  } else if (state.panel === "pair") {
    const base = 3.0;
    api.initLivePair({
      omega1: base + 0.5 * state.dw,
      omega2: base - 0.5 * state.dw,
      coupling: state.pairK,
      antiPhase: state.antiPhase,
      phi0: state.phi0,
    });
  } else {
    playing = false;
    renderStatic();
    return;
  }

  syncControls();
  const tick = () => {
    if (!playing || !api) return;
    if (state.panel === "fireflies") {
      const snap = api.stepLiveKuramoto({
        coupling: state.k,
        noise: state.noise,
        steps: 2,
        dt: 0.02,
      });
      drawFireflyRing(byId("firefly-canvas"), snap);
      drawOrderChart(byId("order-canvas"), snap, state.k);
      updateFireflyReadouts(snap, state.k, byId);
    } else if (state.panel === "pair") {
      const base = 3.0;
      const snap = api.stepLivePair({
        omega1: base + 0.5 * state.dw,
        omega2: base - 0.5 * state.dw,
        coupling: state.pairK,
        antiPhase: state.antiPhase,
        steps: 3,
        dt: 0.02,
      });
      drawMetronomes(byId("metronome-canvas"), snap, state.antiPhase);
      drawPairChart(byId("pair-canvas"), snap);
      updatePairReadouts(snap, state, byId);
    }
    rafId = requestAnimationFrame(tick);
  };
  rafId = requestAnimationFrame(tick);
}

async function init() {
  wireEvents({
    getState: () => state,
    setState: (next) => {
      state = next;
    },
    isPlaying: () => playing,
    stopLive,
    startLive,
    renderStatic,
    syncControls,
    root: document,
    byId,
    win: window,
  });
  syncControls();
  try {
    api = await loadRhythms();
    showStatus("");
    renderStatic();
    markReadyAfterFirstFrame();
  } catch (err) {
    showStatus(`Failed to load rhythms WASM module: ${err.message}`, true);
  }
}

init();
