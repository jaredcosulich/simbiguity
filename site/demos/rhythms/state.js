// Pure state, presets, URL-hash codec, and regime descriptors for the Rhythms
// demo. Zero DOM dependencies so every helper can be unit-tested in Node.

export const PANELS = Object.freeze(["fireflies", "pair", "cortex"]);

export const PRESETS = Object.freeze({
  incoherent: Object.freeze({
    id: "incoherent",
    panel: "fireflies",
    label: "Below critical (K = 0.4)",
    summary:
      "Below the Kuramoto critical coupling K_c = 2γ = 1.00, each firefly keeps near its own natural rate. Phases scatter around the ring and the order-parameter arrow stays short.",
    k: 0.4,
    gamma: 0.5,
    noise: 0.0,
    n: 48,
    seed: 42,
    t: 14.0,
  }),
  synchronised: Object.freeze({
    id: "synchronised",
    panel: "fireflies",
    label: "Above critical (K = 2.4)",
    summary:
      "Above K_c = 1.00, mutual attraction pulls the fireflies into a tight pulsing cluster. The order-parameter arrow stretches toward the theoretical asymptote r∞ = √(1 − K_c / K) ≈ 0.76.",
    k: 2.4,
    gamma: 0.5,
    noise: 0.0,
    n: 48,
    seed: 42,
    t: 14.0,
  }),
  "locked-in-phase": Object.freeze({
    id: "locked-in-phase",
    panel: "pair",
    label: "Locked in phase (30°)",
    summary:
      "Two metronomes with Δω = 0.50 rad/s and attractive coupling K = 1.00 satisfy K ≥ |Δω|. They fall into a steady lead-lag lock at φ* = asin(0.5) = 30.0° (0.524 rad).",
    pairK: 1.0,
    dw: 0.5,
    antiPhase: false,
    phi0: 1.4,
    t: 18.0,
  }),
  "locked-anti-phase": Object.freeze({
    id: "locked-anti-phase",
    panel: "pair",
    label: "Locked in opposition",
    summary:
      "With anti-phase coupling (Huygens's two pendulum clocks on one wooden beam, 1665), the metronomes lock near 180° opposition: each ticks exactly between the other's beats.",
    pairK: 1.2,
    dw: 0.25,
    antiPhase: true,
    phi0: 0.5,
    t: 18.0,
  }),
  beating: Object.freeze({
    id: "beating",
    panel: "pair",
    label: "Beating (K < |Δω|)",
    summary:
      "When coupling K = 0.30 falls below detuning Δω = 0.50 rad/s, the faster metronome periodically laps the slower one with exact beat period T = 2π / √(Δω² − K²) = 15.71 s.",
    pairK: 0.3,
    dw: 0.5,
    antiPhase: false,
    phi0: 0.0,
    t: 32.0,
  }),
  alpha: Object.freeze({
    id: "alpha",
    panel: "cortex",
    label: "Eyes closed — Alpha (~10 Hz)",
    summary:
      "With Jansen & Rit's 1995 parameters and resting afferent drive p = 220 s⁻¹, excitatory and inhibitory interneurons pace the pyramidal output into a strong ~10.8 Hz Berger alpha rhythm.",
    input: 220,
    cortexNoise: 1.5,
    seed: 42,
  }),
  "eyes-open": Object.freeze({
    id: "eyes-open",
    panel: "cortex",
    label: "Eyes open — Alpha blocked",
    summary:
      "Raising afferent sensory input to p = 600 s⁻¹ (as when Berger's subject opened their eyes in Jena) pushes the column past its upper Hopf bifurcation: the 10 Hz alpha wave collapses.",
    input: 600,
    cortexNoise: 1.5,
    seed: 42,
  }),
});

export function defaultState(presetId = "synchronised") {
  const p = PRESETS[presetId] ?? PRESETS.synchronised;
  return {
    panel: p.panel,
    preset: p.id,
    k: p.k ?? 2.4,
    gamma: p.gamma ?? 0.5,
    noise: p.noise ?? 0.0,
    n: p.n ?? 48,
    pairK: p.pairK ?? 1.0,
    dw: p.dw ?? 0.5,
    antiPhase: p.antiPhase ?? false,
    phi0: p.phi0 ?? 1.4,
    input: p.input ?? 220,
    cortexNoise: p.cortexNoise ?? 1.5,
    seed: p.seed ?? 42,
    t: p.t ?? 14.0,
    frozen: false,
  };
}

function clamp(v, lo, hi) {
  return Math.min(hi, Math.max(lo, v));
}

function parseFinite(raw, fallback) {
  const n = Number(raw);
  return Number.isFinite(n) ? n : fallback;
}

/** Parses URL hash (e.g. `#panel=fireflies&k=0.4`) into a validated state object. */
export function parseHash(hash) {
  const clean = (hash || "").replace(/^#/, "").trim();
  if (!clean) return defaultState("synchronised");

  const params = new URLSearchParams(clean);
  const presetParam = params.get("preset");
  const panelParam = params.get("panel");

  let initialPreset = "synchronised";
  if (presetParam && PRESETS[presetParam]) {
    initialPreset = presetParam;
  } else if (panelParam === "pair") {
    initialPreset = "locked-in-phase";
  } else if (panelParam === "cortex") {
    initialPreset = "alpha";
  } else if (params.has("k") && parseFinite(params.get("k"), 2.4) < 1.0) {
    initialPreset = "incoherent";
  }

  const state = defaultState(initialPreset);
  if (panelParam && PANELS.includes(panelParam)) {
    state.panel = panelParam;
  }
  if (params.has("k")) {
    const val = clamp(parseFinite(params.get("k"), state.k), 0, 4.0);
    if (state.panel === "pair") state.pairK = clamp(val, 0, 2.5);
    else state.k = val;
  }
  if (params.has("gamma")) {
    state.gamma = clamp(parseFinite(params.get("gamma"), state.gamma), 0.1, 1.5);
  }
  if (params.has("dw")) {
    state.dw = clamp(parseFinite(params.get("dw"), state.dw), -1.5, 1.5);
  }
  if (params.has("antiPhase")) {
    const raw = params.get("antiPhase");
    state.antiPhase = raw === "1" || raw === "true";
  }
  if (params.has("input")) {
    state.input = clamp(parseFinite(params.get("input"), state.input), 60, 700);
  }
  if (params.has("seed")) {
    state.seed = Math.max(1, Math.round(parseFinite(params.get("seed"), state.seed)));
  }
  if (params.has("t")) {
    state.t = clamp(parseFinite(params.get("t"), state.t), 0, 60);
    state.frozen = true;
  }
  return state;
}

/** Serialises state back to a compact URL hash string (including leading `#`). */
export function formatHash(state) {
  const parts = [`panel=${encodeURIComponent(state.panel)}`];
  if (state.preset && PRESETS[state.preset] && PRESETS[state.preset].panel === state.panel) {
    parts.push(`preset=${encodeURIComponent(state.preset)}`);
  }
  const base = defaultState(state.preset);
  if (state.panel === "fireflies") {
    if (Math.abs(state.k - base.k) > 1e-2) parts.push(`k=${state.k.toFixed(2)}`);
    if (Math.abs(state.gamma - base.gamma) > 1e-2) parts.push(`gamma=${state.gamma.toFixed(2)}`);
  } else if (state.panel === "pair") {
    if (Math.abs(state.pairK - base.pairK) > 1e-2) parts.push(`k=${state.pairK.toFixed(2)}`);
    if (Math.abs(state.dw - base.dw) > 1e-2) parts.push(`dw=${state.dw.toFixed(2)}`);
    if (state.antiPhase !== base.antiPhase) parts.push(`antiPhase=${state.antiPhase ? 1 : 0}`);
  } else if (state.panel === "cortex") {
    if (Math.abs(state.input - base.input) > 0.5) parts.push(`input=${Math.round(state.input)}`);
  }
  if (state.frozen) {
    parts.push(`t=${state.t.toFixed(1)}`);
  }
  return `#${parts.join("&")}`;
}

/**
 * Firefly flash intensity in `[0, 1]` from phase `theta` (rad): peaks sharply
 * near `theta = 0 (mod 2π)` like a real bioluminescent flash pulse.
 */
export function fireflyGlow(theta) {
  const pulse = 0.5 * (1.0 + Math.cos(theta));
  return Math.pow(pulse, 4);
}

/** Plain-English regime label for the two-oscillator pair. */
export function describePairRegime(snap, antiPhase) {
  if (!snap.isLocked) return "Beating (phase slipping)";
  return antiPhase ? "Locked in opposition (anti-phase)" : "Locked in phase";
}

/** Plain-English regime label for the Jansen–Rit cortical column. */
export function describeCortexRegime(snap) {
  if (snap.peakToPeakMv < 2.2 || snap.alphaBandShare < 0.65) {
    return "Alpha blocked (desynchronised / eyes open)";
  }
  if (snap.peakFreqHz >= 8.0 && snap.peakFreqHz <= 12.5) {
    return "Alpha rhythm (~10 Hz, eyes closed)";
  }
  if (snap.peakFreqHz < 6.0) return "Slow spike-wave (< 6 Hz)";
  return `Active rhythm (${snap.peakFreqHz.toFixed(1)} Hz)`;
}
