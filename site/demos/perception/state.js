// Pure state management, presets, URL-hash codec and geometry helpers for the
// Perception demo. Zero DOM dependencies so every helper can be unit-tested in Node.

export const VIEWS = Object.freeze(["detection", "staircase", "reaction", "retinotopy"]);

export const HORTON_HOYT_A_MM = 17.3;
export const HORTON_HOYT_OFFSET_DEG = 0.75;
export const GRID_RADIUS_DEG = 16.0;
export const GRID_STEP_DEG = 0.4;

export const PRESETS = Object.freeze({
  "cautious-vs-bold": Object.freeze({
    id: "cautious-vs-bold",
    view: "detection",
    label: "Cautious vs bold (same d′)",
    summary:
      "Both observers have identical sensitivity (d′ = 2.00) and lie on the exact same ROC curve, yet the cautious observer (c = +0.70) catches 62% of signals with 4.5% false alarms while the bold observer (c = −0.70) catches 95.5% with 38% false alarms.",
    dPrime: 2.0,
    criterionA: 0.7,
    criterionB: -0.7,
  }),
  staircase: Object.freeze({
    id: "staircase",
    view: "staircase",
    label: "Levitt staircase (70.7%)",
    summary:
      "A 2-down 1-up Levitt staircase steps harder after two correct answers and easier after one mistake, homing in on the 70.7% contrast threshold trial by trial. Try the two grey patches yourself below.",
    seed: 42,
    trials: 60,
    stepDelta: 0.02,
    obsThreshold: 0.08,
    obsSigma: 0.04,
  }),
  reaction: Object.freeze({
    id: "reaction",
    view: "reaction",
    label: "Donders & Hick RT",
    summary:
      "Ex-Gaussian reaction times (200 trials each): simple RT averages 200 ms and choice RT 280 ms — Donders's subtraction isolates the 80 ms decision stage, while Hick's law predicts RT = a + b·log₂(n + 1).",
    seed: 7,
    trials: 200,
    hickA: 0.2,
    hickB: 0.15,
  }),
  "occipital-pole": Object.freeze({
    id: "occipital-pole",
    view: "retinotopy",
    label: "Left occipital pole lesion",
    summary:
      "A lesion near the left occipital pole (u = 18 mm, v = −3 mm, r = 10 mm) damages central V1 tissue and opens a right-side blind patch near fixation. Because central vision is heavily magnified, the central 10° occupies 46.06 mm of cortex.",
    lesionMode: "single",
    hemisphere: "left",
    monocularEye: "none",
    lesionU: 18.0,
    lesionV: -3.0,
    lesionRadius: 10.0,
    lesion2U: 35.8,
    lesion2V: -29.2,
    lesion2Radius: 7.6,
  }),
  "two-lesions": Object.freeze({
    id: "two-lesions",
    view: "retinotopy",
    label: "Two lesions, same blind patch",
    summary:
      "Inverse retinotopy is not unique: Lesion A (r = 6.0 mm) and Lesion B (r = 7.7 mm, shifted 2 mm deeper across the ventral V1/V2 vertical-meridian border) are distinct cortical wounds that carve out the same upper-right visual blind patch.",
    lesionMode: "compare",
    hemisphere: "left",
    monocularEye: "none",
    lesionU: 36.0,
    lesionV: -27.5,
    lesionRadius: 6.0,
    lesion2U: 35.8,
    lesion2V: -29.2,
    lesion2Radius: 7.6,
  }),
});

export function defaultState(presetId = "cautious-vs-bold") {
  const p = PRESETS[presetId] ?? PRESETS["cautious-vs-bold"];
  return {
    view: p.view,
    preset: p.id,
    dPrime: p.dPrime ?? 2.0,
    criterionA: p.criterionA ?? 0.7,
    criterionB: p.criterionB ?? -0.7,
    seed: p.seed ?? 42,
    trials: p.trials ?? (p.view === "reaction" ? 200 : 60),
    stepDelta: p.stepDelta ?? 0.02,
    obsThreshold: p.obsThreshold ?? 0.08,
    obsSigma: p.obsSigma ?? 0.04,
    hickA: p.hickA ?? 0.2,
    hickB: p.hickB ?? 0.15,
    lesionMode: p.lesionMode ?? "single",
    hemisphere: p.hemisphere ?? "left",
    monocularEye: p.monocularEye ?? "none",
    lesionU: p.lesionU ?? 18.0,
    lesionV: p.lesionV ?? -3.0,
    lesionRadius: p.lesionRadius ?? 10.0,
    lesion2U: p.lesion2U ?? 35.8,
    lesion2V: p.lesion2V ?? -29.5,
    lesion2Radius: p.lesion2Radius ?? 7.7,
  };
}

function clamp(v, lo, hi) {
  return Math.min(hi, Math.max(lo, v));
}

function parseFinite(raw, fallback) {
  const n = Number(raw);
  return Number.isFinite(n) ? n : fallback;
}

/** Parses URL hash (e.g. `#view=retinotopy&preset=occipital-pole`) into a validated state object. */
export function parseHash(hash) {
  const clean = (hash || "").replace(/^#/, "").trim();
  if (!clean) return defaultState("cautious-vs-bold");

  const params = new URLSearchParams(clean);
  const presetParam = params.get("preset");
  const viewParam = params.get("view");

  let initialPreset = "cautious-vs-bold";
  if (presetParam && PRESETS[presetParam]) {
    initialPreset = presetParam;
  } else if (viewParam === "staircase") {
    initialPreset = "staircase";
  } else if (viewParam === "reaction") {
    initialPreset = "reaction";
  } else if (viewParam === "retinotopy") {
    initialPreset = "occipital-pole";
  }

  const state = defaultState(initialPreset);
  if (viewParam && VIEWS.includes(viewParam)) {
    state.view = viewParam;
  }
  if (params.has("dPrime")) {
    state.dPrime = clamp(parseFinite(params.get("dPrime"), state.dPrime), 0.2, 4.0);
  }
  if (params.has("criterionA")) {
    state.criterionA = clamp(parseFinite(params.get("criterionA"), state.criterionA), -2.0, 2.0);
  }
  if (params.has("criterionB")) {
    state.criterionB = clamp(parseFinite(params.get("criterionB"), state.criterionB), -2.0, 2.0);
  }
  if (params.has("seed")) {
    state.seed = Math.max(1, Math.round(parseFinite(params.get("seed"), state.seed)));
  }
  if (params.has("trials")) {
    state.trials = clamp(Math.round(parseFinite(params.get("trials"), state.trials)), 10, 2000);
  }
  if (params.has("lesionMode")) {
    const m = params.get("lesionMode");
    if (m === "single" || m === "compare" || m === "draw") state.lesionMode = m;
  }
  if (params.has("lesionHemi")) {
    const h = params.get("lesionHemi");
    if (h === "left" || h === "right") state.hemisphere = h;
  }
  if (params.has("eye")) {
    const e = params.get("eye");
    if (e === "none" || e === "left" || e === "right") state.monocularEye = e;
  }
  if (params.has("lesionU")) {
    state.lesionU = clamp(parseFinite(params.get("lesionU"), state.lesionU), 0, 75);
  }
  if (params.has("lesionV")) {
    state.lesionV = clamp(parseFinite(params.get("lesionV"), state.lesionV), -34, 34);
  }
  if (params.has("lesionRadius")) {
    state.lesionRadius = clamp(parseFinite(params.get("lesionRadius"), state.lesionRadius), 2, 16);
  }
  return state;
}

/** Serialises state back to a compact URL hash string (including leading `#`). */
export function formatHash(state) {
  const parts = [`view=${encodeURIComponent(state.view)}`];
  if (state.preset && PRESETS[state.preset] && PRESETS[state.preset].view === state.view) {
    parts.push(`preset=${encodeURIComponent(state.preset)}`);
  }
  const base = defaultState(state.preset);
  if (state.view === "detection") {
    if (Math.abs(state.dPrime - base.dPrime) > 1e-3) parts.push(`dPrime=${state.dPrime.toFixed(2)}`);
    if (Math.abs(state.criterionA - base.criterionA) > 1e-3) {
      parts.push(`criterionA=${state.criterionA.toFixed(2)}`);
    }
    if (Math.abs(state.criterionB - base.criterionB) > 1e-3) {
      parts.push(`criterionB=${state.criterionB.toFixed(2)}`);
    }
  } else if (state.view === "staircase") {
    if (state.seed !== base.seed) parts.push(`seed=${state.seed}`);
    if (state.trials !== base.trials) parts.push(`trials=${state.trials}`);
  } else if (state.view === "reaction") {
    if (state.seed !== base.seed) parts.push(`seed=${state.seed}`);
  } else if (state.view === "retinotopy") {
    if (state.lesionMode !== base.lesionMode) parts.push(`lesionMode=${state.lesionMode}`);
    if (state.hemisphere !== base.hemisphere) parts.push(`lesionHemi=${state.hemisphere}`);
    if (state.monocularEye !== base.monocularEye) parts.push(`eye=${state.monocularEye}`);
    if (Math.abs(state.lesionU - base.lesionU) > 0.1) parts.push(`lesionU=${state.lesionU.toFixed(1)}`);
    if (Math.abs(state.lesionV - base.lesionV) > 0.1) parts.push(`lesionV=${state.lesionV.toFixed(1)}`);
    if (Math.abs(state.lesionRadius - base.lesionRadius) > 0.1) {
      parts.push(`lesionRadius=${state.lesionRadius.toFixed(1)}`);
    }
  }
  return `#${parts.join("&")}`;
}

/** Vertical-meridian V1 boundary `|v_max(u)| = A · arccos(exp(-u / A))` in mm. */
export function v1BoundaryV(uMm) {
  if (uMm <= 0) return 0;
  const r = Math.min(1, Math.max(-1, Math.exp(-uMm / HORTON_HOYT_A_MM)));
  return HORTON_HOYT_A_MM * Math.acos(r);
}

/** Cortical distance along the horizontal meridian `A · ln((E + a) / a)` in mm. */
export function corticalDistanceMm(eccDeg) {
  return HORTON_HOYT_A_MM * Math.log((eccDeg + HORTON_HOYT_OFFSET_DEG) / HORTON_HOYT_OFFSET_DEG);
}

/** Deterministic pseudo-random side ("left" | "right") for interactive 2AFC grey-patch trials. */
export function lighterPatchSide(seed, trialIndex) {
  let x = ((seed >>> 0) ^ Math.imul(trialIndex + 1, 2654435761)) >>> 0;
  x ^= x >>> 16;
  x = Math.imul(x, 0x7feb352d) >>> 0;
  x ^= x >>> 15;
  return (x & 1) === 0 ? "left" : "right";
}

/** Computes two sRGB grey luminance levels (`0..255`) for a base intensity and Weber contrast `delta`. */
export function greyPatchLevels(baseLuminance, contrastDelta, lighterSide) {
  const delta = Math.max(0.005, Math.min(0.45, contrastDelta));
  const darker = Math.round(clamp(baseLuminance, 40, 190));
  const lighter = Math.round(clamp(darker * (1 + delta), darker + 1, 250));
  return lighterSide === "left"
    ? { left: lighter, right: darker }
    : { left: darker, right: lighter };
}

/** Builds a histogram over `[minVal, maxVal]` with `bins` equal-width buckets (returns density). */
export function buildHistogramDensity(samples, minVal, maxVal, bins = 24) {
  const counts = new Array(bins).fill(0);
  if (!samples || samples.length === 0 || maxVal <= minVal) {
    return { binWidth: 1, bins: counts.map(() => 0) };
  }
  const width = (maxVal - minVal) / bins;
  for (const s of samples) {
    const idx = Math.floor((s - minVal) / width);
    if (idx >= 0 && idx < bins) counts[idx] += 1;
  }
  const norm = samples.length * width;
  return {
    binWidth: width,
    bins: counts.map((c, i) => ({
      x0: minVal + i * width,
      x1: minVal + (i + 1) * width,
      density: c / norm,
    })),
  };
}
