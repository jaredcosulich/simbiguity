export const PANELS = Object.freeze(["slab", "head", "hand"]);

export const PRESETS = Object.freeze({
  "banana-25": {
    panel: "slab",
    label: "Tissue slab (ρ = 25 mm)",
    summary:
      "Photons enter at the source, scatter many times inside the tissue, and trace a curved banana of sensitivity before reaching the detector 25 mm away. Diffusion theory and Monte Carlo agree.",
    params: { muA: 0.01, muSPrime: 1.0, rhoMm: 25, photons: 3000 },
  },
  "banana-10": {
    panel: "slab",
    label: "Short separation (ρ = 10 mm)",
    summary:
      "At 10 mm separation the banana stays shallow (~3 mm deep) and the detected signal is bright — ideal for measuring superficial layers only.",
    params: { muA: 0.01, muSPrime: 1.0, rhoMm: 10, photons: 3000 },
  },
  "banana-35": {
    panel: "slab",
    label: "Deep separation (ρ = 35 mm)",
    summary:
      "Pulling the detector out to 35 mm forces surviving photons to dive much deeper, while total detected light drops by more than an order of magnitude.",
    params: { muA: 0.01, muSPrime: 1.0, rhoMm: 35, photons: 3000 },
  },
  "high-abs": {
    panel: "slab",
    label: "High absorption (μ_a = 0.04)",
    summary:
      "Quadrupling absorption shortens the penetration depth δ = 1/μ_eff by half: deep photons are absorbed before they can return to the surface.",
    params: { muA: 0.04, muSPrime: 1.0, rhoMm: 25, photons: 3000 },
  },
  burst: {
    panel: "head",
    label: "Brain activation burst",
    summary:
      "Active cortex draws oxygenated blood (+6.0 µM HbO₂) and flushes deoxyhaemoglobin (−3.0 µM HbR). Because 760 nm and 850 nm straddle the ~800 nm isosbestic point, their detector signals move in opposite directions.",
    params: { brainDeltaHbo2: 6.0, brainDeltaHbr: -3.0, scalpDeltaHbt: 0.0, longRhoMm: 30 },
  },
  "scalp-noise": {
    panel: "head",
    label: "Burst + scalp drift",
    summary:
      "A 10 µM systemic blood surge in the scalp corrupts the raw 30 mm channel. Subtracting the 8 mm short-separation channel (>90% scalp+skull) cleanly recovers the true cortical response.",
    params: { brainDeltaHbo2: 6.0, brainDeltaHbr: -3.0, scalpDeltaHbt: 10.0, longRhoMm: 30 },
  },
  baseline: {
    panel: "head",
    label: "Resting baseline",
    summary:
      "At rest both cortical and scalp haemoglobin changes are zero; 760 nm and 850 nm detectors hold steady at 0.00% change.",
    params: { brainDeltaHbo2: 0.0, brainDeltaHbr: 0.0, scalpDeltaHbt: 0.0, longRhoMm: 30 },
  },
  "candle-finger": {
    panel: "hand",
    label: "Candlelight through a finger",
    summary:
      "Hold a 10 mm finger before a candle: blue light is absorbed in the first millimetre by haemoglobin and melanin, while red light scatters all the way through as a warm crimson glow.",
    params: { thicknessMm: 10, oxygenation: 0.96, melanin: 0.03, focus: "finger" },
  },
  "thick-hand": {
    panel: "hand",
    label: "Thicker palm (16 mm)",
    summary:
      "Increasing tissue thickness to 16 mm dims even the red glow exponentially along exp(−μ_eff · d), while green and blue vanish completely.",
    params: { thicknessMm: 16, oxygenation: 0.96, melanin: 0.03, focus: "finger" },
  },
  "low-oxygen": {
    panel: "hand",
    label: "Deoxygenated blood (65% SpO₂)",
    summary:
      "Deoxyhaemoglobin absorbs 650 nm red nearly ten times more strongly than oxyhaemoglobin, deepening and dimming the transmitted glow.",
    params: { thicknessMm: 10, oxygenation: 0.65, melanin: 0.03, focus: "finger" },
  },
  materials: {
    panel: "hand",
    label: "Milk vs Marble vs Skin",
    summary:
      "Under the same white beam, whole milk spreads a wide neutral halo (ℓ_d = 10.9 mm red), marble glows cooler white (8.5 mm), and skin bleeds warm red around a tight blue core (3.67 mm red vs 0.68 mm blue).",
    params: { thicknessMm: 10, oxygenation: 0.96, melanin: 0.03, focus: "materials" },
  },
});

export function defaultState() {
  return {
    panel: "slab",
    preset: "banana-25",
    muA: 0.01,
    muSPrime: 1.0,
    rhoMm: 25,
    photons: 3000,
    brainDeltaHbo2: 6.0,
    brainDeltaHbr: -3.0,
    scalpDeltaHbt: 0.0,
    longRhoMm: 30,
    shortRhoMm: 8,
    thicknessMm: 10,
    oxygenation: 0.96,
    melanin: 0.03,
    focus: "finger",
  };
}

export function applyPreset(state, presetKey) {
  const preset = PRESETS[presetKey];
  if (!preset) return state;
  return { ...state, panel: preset.panel, preset: presetKey, ...preset.params };
}

function numParam(params, key, fallback, min, max) {
  const raw = params.get(key);
  if (raw === null || raw === "") return fallback;
  const v = Number(raw);
  if (!Number.isFinite(v)) return fallback;
  return Math.min(max, Math.max(min, v));
}

export function parseHash(hash) {
  let state = defaultState();
  const clean = (hash || "").replace(/^#/, "");
  if (!clean) return state;
  const params = new URLSearchParams(clean);
  const preset = params.get("preset");
  if (preset && PRESETS[preset]) {
    state = applyPreset(state, preset);
  }
  const panel = params.get("panel");
  if (panel && PANELS.includes(panel)) {
    state.panel = panel;
    if (!preset) {
      if (panel === "head") state = applyPreset(state, "burst");
      else if (panel === "hand") state = applyPreset(state, "candle-finger");
    }
  }
  if (params.get("view") === "materials") {
    state = applyPreset(state, "materials");
  }
  if (params.get("burst") === "1") {
    state = applyPreset(state, "burst");
  }
  state.rhoMm = numParam(params, "rho", state.rhoMm, 6, 42);
  state.muA = numParam(params, "mua", state.muA, 0.002, 0.08);
  state.muSPrime = numParam(params, "musp", state.muSPrime, 0.3, 3.0);
  state.brainDeltaHbo2 = numParam(params, "hbo2", state.brainDeltaHbo2, -4, 12);
  state.brainDeltaHbr = numParam(params, "hbr", state.brainDeltaHbr, -6, 4);
  state.scalpDeltaHbt = numParam(params, "scalp", state.scalpDeltaHbt, 0, 15);
  state.longRhoMm = numParam(params, "long", state.longRhoMm, 20, 40);
  state.thicknessMm = numParam(params, "thick", state.thicknessMm, 5, 20);
  state.oxygenation = numParam(params, "oxy", state.oxygenation, 0.5, 1.0);
  state.melanin = numParam(params, "mel", state.melanin, 0.0, 0.3);
  return state;
}

export function serializeHash(state) {
  const params = new URLSearchParams();
  params.set("panel", state.panel);
  if (state.preset) params.set("preset", state.preset);
  if (state.panel === "slab") {
    params.set("rho", String(Math.round(state.rhoMm)));
  } else if (state.panel === "head") {
    params.set("hbo2", state.brainDeltaHbo2.toFixed(1));
    params.set("hbr", state.brainDeltaHbr.toFixed(1));
    if (state.scalpDeltaHbt > 0) params.set("scalp", state.scalpDeltaHbt.toFixed(1));
  } else if (state.panel === "hand") {
    params.set("thick", String(Math.round(state.thicknessMm)));
  }
  return `#${params.toString()}`;
}
