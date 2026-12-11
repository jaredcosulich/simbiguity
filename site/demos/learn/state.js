// state.js — URL-hash state and curated presets for the Learn engine demo.

import { defaultPresetForPanel } from "./readouts.js";

export const PANELS = Object.freeze(["probes", "overfit", "masked", "scaling"]);

export const PRESETS = Object.freeze({
  "clean-probes": Object.freeze({
    id: "clean-probes",
    panel: "probes",
    label: "Clean decoding (both succeed)",
    summary:
      "Every token in the 8-channel painting recording carries the class pattern plus noise. Both the mean-pooled linear probe and the attentive probe decode held-out recordings cleanly, far above the shuffled-label baseline.",
    taskMode: 0,
    noise: 0.45,
    seed: 42,
  }),
  "local-token": Object.freeze({
    id: "local-token",
    panel: "probes",
    label: "Local token (attentive wins)",
    summary:
      "The painting identity lives in ONE brief onset token at a random time among 11 noisy distractors. Mean pooling dilutes that token across the whole window, while the attentive probe's learned query locks onto it and decodes held-out recordings.",
    taskMode: 1,
    noise: 0.45,
    seed: 42,
  }),
  overfitting: Object.freeze({
    id: "overfitting",
    panel: "overfit",
    label: "Overfitting (50 features, 20 examples)",
    summary:
      "With 50 features and only 20 training examples (no ridge penalty), logistic regression memorises 100% of the training labels by fitting noise — while held-out accuracy falls back near chance.",
    features: 50,
    examples: 20,
    ridge: 0.0,
    seed: 42,
  }),
  regularised: Object.freeze({
    id: "regularised",
    panel: "overfit",
    label: "Tamed with ridge (λ = 1.0)",
    summary:
      "Adding L2 ridge regularisation shrinks the noisy feature weights toward zero, closing the gap between training and held-out accuracy on the exact same dataset.",
    features: 50,
    examples: 20,
    ridge: 1.0,
    seed: 42,
  }),
  "masked-restore": Object.freeze({
    id: "masked-restore",
    panel: "masked",
    label: "75% hidden & restored + RVQ",
    summary:
      "Hiding 75% of a water-damaged 8-channel recording leaves only one quarter visible, yet cross-channel correlations restore the hidden cells with high R². Below, a 4-level residual vector quantiser (RVQ) shrinks reconstruction MSE at every codebook level.",
    maskRatio: 0.75,
    rvqLevels: 4,
    noise: 0.15,
    seed: 42,
  }),
  "scaling-law": Object.freeze({
    id: "scaling-law",
    panel: "scaling",
    label: "Five model sizes (power law)",
    summary:
      "Five deterministic two-layer MLPs of increasing width (hidden dim 2 → 32) are trained on a nonlinear 4-painting task. Held-out cross-entropy loss falls along a straight log–log power law L = a · C^p.",
    noise: 0.25,
    seed: 42,
  }),
});

export function defaultState() {
  return {
    panel: "probes",
    preset: "clean-probes",
    taskMode: 0,
    noise: 0.45,
    features: 50,
    examples: 20,
    ridge: 0.0,
    maskRatio: 0.75,
    rvqLevels: 4,
    seed: 42,
  };
}

export function applyPreset(state, presetId) {
  const p = PRESETS[presetId];
  if (!p) return { ...state };
  const next = { ...state, panel: p.panel, preset: p.id };
  if (p.panel === "probes") {
    next.taskMode = p.taskMode;
    next.noise = p.noise;
    next.seed = p.seed;
  } else if (p.panel === "overfit") {
    next.features = p.features;
    next.examples = p.examples;
    next.ridge = p.ridge;
    next.seed = p.seed;
  } else if (p.panel === "masked") {
    next.maskRatio = p.maskRatio;
    next.rvqLevels = p.rvqLevels;
    next.noise = p.noise;
    next.seed = p.seed;
  } else if (p.panel === "scaling") {
    next.noise = p.noise;
    next.seed = p.seed;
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
    if (!PRESETS[state.preset] || PRESETS[state.preset].panel !== panelKey) {
      state = applyPreset(state, defaultPresetForPanel(panelKey));
    }
  }

  if (params.has("noise")) {
    state.noise = clamp(params.get("noise"), 0.05, 1.5, state.noise);
  }
  if (params.has("features")) {
    state.features = Math.round(clamp(params.get("features"), 4, 60, state.features));
  }
  if (params.has("examples")) {
    state.examples = Math.round(clamp(params.get("examples"), 10, 60, state.examples));
  }
  if (params.has("ridge")) {
    state.ridge = clamp(params.get("ridge"), 0.0, 2.0, state.ridge);
  }
  if (params.has("maskRatio")) {
    state.maskRatio = clamp(params.get("maskRatio"), 0.1, 0.9, state.maskRatio);
  }
  if (params.has("rvqLevels")) {
    state.rvqLevels = Math.round(clamp(params.get("rvqLevels"), 1, 5, state.rvqLevels));
  }
  if (params.has("seed")) {
    state.seed = Math.round(clamp(params.get("seed"), 1, 9999, state.seed));
  }
  return state;
}

export function formatHash(state) {
  const p = new URLSearchParams();
  p.set("panel", state.panel);
  p.set("preset", state.preset);
  const base = PRESETS[state.preset];
  if (state.panel === "probes" && base && Math.abs(state.noise - base.noise) > 1e-6) {
    p.set("noise", state.noise.toFixed(2));
  } else if (state.panel === "overfit" && base) {
    if (state.features !== base.features) p.set("features", String(state.features));
    if (state.examples !== base.examples) p.set("examples", String(state.examples));
    if (Math.abs(state.ridge - base.ridge) > 1e-6) p.set("ridge", state.ridge.toFixed(2));
  } else if (state.panel === "masked" && base) {
    if (Math.abs(state.maskRatio - base.maskRatio) > 1e-6) {
      p.set("maskRatio", state.maskRatio.toFixed(2));
    }
    if (state.rvqLevels !== base.rvqLevels) p.set("rvqLevels", String(state.rvqLevels));
  } else if (state.panel === "scaling" && base && Math.abs(state.noise - base.noise) > 1e-6) {
    p.set("noise", state.noise.toFixed(2));
  }
  if (base && state.seed !== base.seed) {
    p.set("seed", String(state.seed));
  }
  return `#${p.toString()}`;
}
