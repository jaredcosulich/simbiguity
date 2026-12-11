// state.js — URL-hash state and curated presets for the Neurons demo.

export const PANELS = Object.freeze(["membrane", "axon", "network"]);

export const PRESETS = Object.freeze({
  // Panel 1: Membrane
  rest: Object.freeze({
    id: "rest",
    panel: "membrane",
    label: "At rest",
    summary:
      "With zero injected current at 6.3 °C, sodium, potassium and leak currents balance near −65.0 mV — the membrane sits quietly at rest.",
    currentUa: 0.0,
    pulseDurMs: 1.0,
    secondPulseDelayMs: 0.0,
    tempC: 6.3,
    lifRefractoryMs: 0.0,
  }),
  subthreshold: Object.freeze({
    id: "subthreshold",
    panel: "membrane",
    label: "Subthreshold pulse",
    summary:
      "A weak 3 µA/cm² pulse depolarises the membrane like a passive RC circuit, then decays back to −65 mV without opening enough Na⁺ channels to fire.",
    currentUa: 3.0,
    pulseDurMs: 1.0,
    secondPulseDelayMs: 0.0,
    tempC: 6.3,
    lifRefractoryMs: 0.0,
  }),
  suprathreshold: Object.freeze({
    id: "suprathreshold",
    panel: "membrane",
    label: "Action potential",
    summary:
      "A 15 µA/cm² pulse crosses threshold: m³ opens fast Na⁺ influx past +35 mV, then h inactivation and slow n⁴ K⁺ efflux drive repolarisation and afterhyperpolarisation.",
    currentUa: 15.0,
    pulseDurMs: 1.0,
    secondPulseDelayMs: 0.0,
    tempC: 6.3,
    lifRefractoryMs: 0.0,
  }),
  refractory: Object.freeze({
    id: "refractory",
    panel: "membrane",
    label: "Refractory period",
    summary:
      "A second identical 15 µA/cm² pulse 2 ms after the first spike finds Na⁺ inactivated (low h) and K⁺ still open (high n), so no second spike can fire.",
    currentUa: 15.0,
    pulseDurMs: 1.0,
    secondPulseDelayMs: 2.0,
    tempC: 6.3,
    lifRefractoryMs: 3.0,
  }),
  "fi-curve": Object.freeze({
    id: "fi-curve",
    panel: "membrane",
    label: "f–I curve (LIF)",
    summary:
      "A leaky integrate-and-fire neuron (V_rest −70 mV, V_th −55 mV, R 10 MΩ, τ 10 ms) stays silent below rheobase (1.5 nA), then climbs through 72.13 Hz at 2.0 nA.",
    currentUa: 12.0,
    pulseDurMs: 18.0,
    secondPulseDelayMs: 0.0,
    tempC: 6.3,
    lifRefractoryMs: 0.0,
  }),

  // Panel 2: Axon
  helmholtz: Object.freeze({
    id: "helmholtz",
    panel: "axon",
    label: "Helmholtz 1850 (squid 18.5 °C)",
    summary:
      "Hodgkin & Huxley's 476 µm squid giant axon at 18.5 °C conducts near 18.8 m/s. Stimulating near vs far from a distal electrode and subtracting latencies cancels initiation delay.",
    myelin: false,
    diameterUm: 476.0,
    rIOhmCm: 35.4,
    tempC: 18.5,
    stimEnd: 0,
    showHelmholtz: true,
  }),
  "cold-axon": Object.freeze({
    id: "cold-axon",
    panel: "axon",
    label: "Cold axon (6.3 °C)",
    summary:
      "At 6.3 °C (φ = 1.0), channel gates open and close 3.8× slower than at 18.5 °C, visibly slowing the propagating spike along the squid axon.",
    myelin: false,
    diameterUm: 476.0,
    rIOhmCm: 35.4,
    tempC: 6.3,
    stimEnd: 0,
    showHelmholtz: false,
  }),
  "warm-axon": Object.freeze({
    id: "warm-axon",
    panel: "axon",
    label: "Warm axon (22.0 °C)",
    summary:
      "Warming to 22.0 °C raises φ = 3^((T−6.3)/10) to 5.61, accelerating gating kinetics and speeding conduction across the same axon.",
    myelin: false,
    diameterUm: 476.0,
    rIOhmCm: 35.4,
    tempC: 22.0,
    stimEnd: 0,
    showHelmholtz: false,
  }),
  myelinated: Object.freeze({
    id: "myelinated",
    panel: "axon",
    label: "Myelinated saltatory (10 µm)",
    summary:
      "Passive myelinated internodes (low C_m, high R_m) between active nodes of Ranvier make the spike leap node to node at >5× the speed of a bare 10 µm axon.",
    myelin: true,
    diameterUm: 10.0,
    rIOhmCm: 100.0,
    tempC: 18.5,
    stimEnd: 0,
    showHelmholtz: false,
  }),
  "bare-10um": Object.freeze({
    id: "bare-10um",
    panel: "axon",
    label: "Bare 10 µm axon",
    summary:
      "Without myelin, a thin 10 µm axon must charge every micron of membrane capacitance along the way, creeping along at ~1.7 m/s.",
    myelin: false,
    diameterUm: 10.0,
    rIOhmCm: 100.0,
    tempC: 18.5,
    stimEnd: 0,
    showHelmholtz: false,
  }),

  // Panel 3: Small network
  oscillator: Object.freeze({
    id: "oscillator",
    panel: "network",
    label: "Half-centre oscillator",
    summary:
      "Two identical Hodgkin–Huxley neurons under tonic 10 µA/cm² drive inhibit each other through fast alpha synapses (E_syn = −80 mV, τ = 1.5 ms) and lock into exact 180° anti-phase alternation.",
    inhibitionG: 1.2,
    driveUa: 10.0,
    tauSynMs: 1.5,
    delayMs: 0.5,
  }),
  uncoupled: Object.freeze({
    id: "uncoupled",
    panel: "network",
    label: "Uncoupled (g_inh = 0)",
    summary:
      "With mutual inhibition switched off, both neurons fire independently at their intrinsic tonic rate instead of locking into anti-phase.",
    inhibitionG: 0.0,
    driveUa: 10.0,
    tauSynMs: 1.5,
    delayMs: 0.5,
  }),
});

export function defaultState() {
  return {
    panel: "membrane",
    preset: "suprathreshold",
    // Membrane
    currentUa: 15.0,
    pulseDurMs: 1.0,
    secondPulseDelayMs: 0.0,
    membraneTempC: 6.3,
    lifRefractoryMs: 0.0,
    // Axon
    myelin: false,
    diameterUm: 476.0,
    rIOhmCm: 35.4,
    axonTempC: 18.5,
    stimEnd: 0,
    showHelmholtz: true,
    // Network
    inhibitionG: 1.2,
    driveUa: 10.0,
    tauSynMs: 1.5,
    delayMs: 0.5,
  };
}

export function applyPreset(state, presetId) {
  const p = PRESETS[presetId];
  if (!p) return { ...state };
  const next = { ...state, panel: p.panel, preset: p.id };
  if (p.panel === "membrane") {
    next.currentUa = p.currentUa;
    next.pulseDurMs = p.pulseDurMs;
    next.secondPulseDelayMs = p.secondPulseDelayMs;
    next.membraneTempC = p.tempC;
    next.lifRefractoryMs = p.lifRefractoryMs;
  } else if (p.panel === "axon") {
    next.myelin = p.myelin;
    next.diameterUm = p.diameterUm;
    next.rIOhmCm = p.rIOhmCm;
    next.axonTempC = p.tempC;
    next.stimEnd = p.stimEnd;
    next.showHelmholtz = p.showHelmholtz;
  } else if (p.panel === "network") {
    next.inhibitionG = p.inhibitionG;
    next.driveUa = p.driveUa;
    next.tauSynMs = p.tauSynMs;
    next.delayMs = p.delayMs;
  }
  return next;
}

export function clamp(val, min, max, fallback) {
  const n = Number(val);
  if (!Number.isFinite(n)) return fallback;
  return Math.min(max, Math.max(min, n));
}

export function parseHash(hashStr) {
  const raw = (hashStr || "").replace(/^#/, "").trim();
  let state = defaultState();
  if (!raw) return state;

  const params = new URLSearchParams(raw);
  const presetKey = params.get("preset");
  if (presetKey && PRESETS[presetKey]) {
    state = applyPreset(state, presetKey);
  }
  const panelKey = params.get("panel");
  if (panelKey && PANELS.includes(panelKey)) {
    state.panel = panelKey;
    // If preset belonged to a different panel, choose the panel's default preset.
    if (!PRESETS[state.preset] || PRESETS[state.preset].panel !== panelKey) {
      const fallbackPreset =
        panelKey === "membrane"
          ? "suprathreshold"
          : panelKey === "axon"
            ? "helmholtz"
            : "oscillator";
      state = applyPreset(state, fallbackPreset);
    }
  }

  if (params.has("current")) {
    state.currentUa = clamp(params.get("current"), 0, 30, state.currentUa);
  }
  if (params.has("pulse")) {
    state.pulseDurMs = clamp(params.get("pulse"), 0.5, 20, state.pulseDurMs);
  }
  if (params.has("second")) {
    state.secondPulseDelayMs = clamp(params.get("second"), 0, 20, state.secondPulseDelayMs);
  }
  if (params.has("temp")) {
    const t = clamp(params.get("temp"), 4, 28, state.axonTempC);
    if (state.panel === "membrane") state.membraneTempC = t;
    else state.axonTempC = t;
  }
  if (params.has("myelin")) {
    state.myelin = params.get("myelin") === "1" || params.get("myelin") === "true";
    if (state.myelin && state.diameterUm > 30) {
      state.diameterUm = 10.0;
      state.rIOhmCm = 100.0;
    }
  }
  if (params.has("diameter")) {
    state.diameterUm = clamp(params.get("diameter"), 2, 600, state.diameterUm);
    state.rIOhmCm = state.diameterUm >= 200 ? 35.4 : 100.0;
  }
  if (params.has("stimEnd")) {
    state.stimEnd = params.get("stimEnd") === "1" || params.get("stimEnd") === "far" ? 1 : 0;
  }
  if (params.has("helmholtz")) {
    state.showHelmholtz = params.get("helmholtz") === "1" || params.get("helmholtz") === "true";
  }
  if (params.has("inhibition")) {
    state.inhibitionG = clamp(params.get("inhibition"), 0, 6, state.inhibitionG);
  }
  if (params.has("drive")) {
    state.driveUa = clamp(params.get("drive"), 5, 18, state.driveUa);
  }
  if (params.has("tauSyn")) {
    state.tauSynMs = clamp(params.get("tauSyn"), 2, 15, state.tauSynMs);
  }
  return state;
}

export function formatHash(state) {
  const p = new URLSearchParams();
  p.set("panel", state.panel);
  p.set("preset", state.preset);
  if (state.panel === "membrane") {
    const base = PRESETS[state.preset];
    if (!base || Math.abs(state.currentUa - base.currentUa) > 1e-6) {
      p.set("current", state.currentUa.toFixed(1));
    }
    if (!base || Math.abs(state.membraneTempC - base.tempC) > 1e-6) {
      p.set("temp", state.membraneTempC.toFixed(1));
    }
    if (!base || Math.abs(state.secondPulseDelayMs - base.secondPulseDelayMs) > 1e-6) {
      p.set("second", state.secondPulseDelayMs.toFixed(1));
    }
  } else if (state.panel === "axon") {
    const base = PRESETS[state.preset];
    if (!base || state.myelin !== base.myelin) p.set("myelin", state.myelin ? "1" : "0");
    if (!base || Math.abs(state.axonTempC - base.tempC) > 1e-6) {
      p.set("temp", state.axonTempC.toFixed(1));
    }
    if (!base || state.stimEnd !== base.stimEnd) p.set("stimEnd", state.stimEnd ? "far" : "near");
    if (!base || state.showHelmholtz !== base.showHelmholtz) {
      p.set("helmholtz", state.showHelmholtz ? "1" : "0");
    }
  } else if (state.panel === "network") {
    const base = PRESETS[state.preset];
    if (!base || Math.abs(state.inhibitionG - base.inhibitionG) > 1e-6) {
      p.set("inhibition", state.inhibitionG.toFixed(2));
    }
    if (!base || Math.abs(state.driveUa - base.driveUa) > 1e-6) {
      p.set("drive", state.driveUa.toFixed(1));
    }
  }
  return `#${p.toString()}`;
}

export function axonDurationForState(state) {
  if (state.myelin) return state.axonTempC < 12 ? 9.0 : 5.5;
  if (state.diameterUm < 50) return state.axonTempC < 12 ? 12.0 : 7.5;
  if (state.axonTempC < 10) return 11.0;
  if (state.axonTempC < 15) return 8.0;
  return 6.0;
}

export function axonDtForTemp(tempC) {
  const phi = Math.pow(3.0, (tempC - 6.3) / 10.0);
  return Math.min(0.02, 0.04 / phi);
}
