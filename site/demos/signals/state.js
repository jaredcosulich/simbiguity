// state.js — URL hash parsing and state validation for the Signals demo.
// Keeps hash state pure and unit-testable without a browser DOM.

export const DEFAULT_STATE = Object.freeze({
  view: "filter",
  // Filter & Welch view
  rateHz: 200,
  humAmp: 1.6,
  noiseAmp: 1.2,
  notchOn: true,
  notchQ: 30,
  bandpassOn: true,
  bpLowHz: 6,
  bpHighHz: 18,
  zeroPhase: true,
  robustScaleOn: false,
  // Sampling & Aliasing view
  toneHz: 130,
  aliasRateHz: 200,
  // Trial Averaging view
  numTrials: 100,
  epochNoise: 2.0,
  seed: 42,
  // Synchrony view
  detuneHz: 0.0,
  phaseOffsetDeg: 45,
  syncNoise: 0.0,
  driftStrength: 0.0,
});

export const VALID_VIEWS = Object.freeze(["filter", "aliasing", "epochs", "sync"]);

function clampNumber(val, min, max, fallback) {
  const n = Number(val);
  if (!Number.isFinite(n)) return fallback;
  return Math.max(min, Math.min(max, n));
}

function parseBool(val, fallback) {
  if (val === "1" || val === "true") return true;
  if (val === "0" || val === "false") return false;
  return fallback;
}

export function parseHash(hashString) {
  const state = { ...DEFAULT_STATE };
  const raw = (hashString || "").replace(/^#/, "");
  if (!raw) return state;

  const params = new URLSearchParams(raw);
  const view = params.get("view");
  if (view && VALID_VIEWS.includes(view)) state.view = view;

  if (params.has("rate")) {
    const r = clampNumber(params.get("rate"), 60, 500, state.rateHz);
    if (state.view === "aliasing") {
      state.aliasRateHz = r;
    } else {
      state.rateHz = Math.max(120, Math.min(400, r));
    }
  }
  if (params.has("hum")) {
    state.humAmp = clampNumber(params.get("hum"), 0, 3.0, state.humAmp);
  }
  if (params.has("noise")) {
    const n = Number(params.get("noise"));
    if (Number.isFinite(n)) {
      if (state.view === "epochs") {
        state.epochNoise = clampNumber(n, 0.2, 4.0, state.epochNoise);
      } else if (state.view === "sync") {
        state.syncNoise = clampNumber(n, 0, 1.5, state.syncNoise);
      } else {
        state.noiseAmp = clampNumber(n, 0, 2.5, state.noiseAmp);
      }
    }
  }
  if (params.has("notch")) {
    state.notchOn = parseBool(params.get("notch"), state.notchOn);
  }
  if (params.has("notchQ")) {
    state.notchQ = clampNumber(params.get("notchQ"), 2, 60, state.notchQ);
  }
  if (params.has("bandpass")) {
    state.bandpassOn = parseBool(params.get("bandpass"), state.bandpassOn);
  }
  if (params.has("bpLow")) {
    state.bpLowHz = clampNumber(params.get("bpLow"), 1, 30, state.bpLowHz);
  }
  if (params.has("bpHigh")) {
    state.bpHighHz = clampNumber(params.get("bpHigh"), 10, 60, state.bpHighHz);
  }
  if (state.bpHighHz <= state.bpLowHz + 1) {
    state.bpHighHz = Math.min(60, state.bpLowHz + 2);
  }
  if (params.has("zeroPhase")) {
    state.zeroPhase = parseBool(params.get("zeroPhase"), state.zeroPhase);
  }
  if (params.has("robust")) {
    state.robustScaleOn = parseBool(params.get("robust"), state.robustScaleOn);
  }

  if (params.has("tone")) {
    state.toneHz = clampNumber(params.get("tone"), 10, 220, state.toneHz);
  }
  if (params.has("trials")) {
    state.numTrials = Math.round(clampNumber(params.get("trials"), 1, 200, state.numTrials));
  }
  if (params.has("seed")) {
    state.seed = Math.round(clampNumber(params.get("seed"), 1, 9999, state.seed));
  }
  if (params.has("detune")) {
    state.detuneHz = clampNumber(params.get("detune"), 0, 1.5, state.detuneHz);
  }
  if (params.has("phase")) {
    state.phaseOffsetDeg = Math.round(clampNumber(params.get("phase"), -180, 180, state.phaseOffsetDeg));
  }
  if (params.has("drift")) {
    state.driftStrength = clampNumber(params.get("drift"), 0, 3.5, state.driftStrength);
  }
  return state;
}

export function serializeHash(state) {
  const params = new URLSearchParams();
  params.set("view", state.view);
  if (state.view === "filter") {
    params.set("hum", Number(state.humAmp).toFixed(1));
    params.set("noise", Number(state.noiseAmp).toFixed(1));
    params.set("notch", state.notchOn ? "1" : "0");
    params.set("bandpass", state.bandpassOn ? "1" : "0");
    if (!state.zeroPhase) params.set("zeroPhase", "0");
    if (state.robustScaleOn) params.set("robust", "1");
    if (state.bpLowHz !== DEFAULT_STATE.bpLowHz) params.set("bpLow", String(Math.round(state.bpLowHz)));
    if (state.bpHighHz !== DEFAULT_STATE.bpHighHz) params.set("bpHigh", String(Math.round(state.bpHighHz)));
  } else if (state.view === "aliasing") {
    params.set("tone", String(Math.round(state.toneHz)));
    params.set("rate", String(Math.round(state.aliasRateHz)));
  } else if (state.view === "epochs") {
    params.set("trials", String(Math.round(state.numTrials)));
    params.set("noise", Number(state.epochNoise).toFixed(1));
  } else if (state.view === "sync") {
    params.set("detune", Number(state.detuneHz).toFixed(2));
    params.set("phase", String(Math.round(state.phaseOffsetDeg)));
    params.set("drift", Number(state.driftStrength).toFixed(1));
    if (state.syncNoise > 0) params.set("noise", Number(state.syncNoise).toFixed(2));
  }
  return "#" + params.toString();
}
