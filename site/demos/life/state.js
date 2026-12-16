// state.js — URL hash parsing and scene metadata for the Living Things demo.
// Keeps hash state pure and unit-testable without a browser DOM.

export const SCENE_SLUGS = Object.freeze([
  "cycles",
  "garden",
  "vines",
  "mendel",
  "daisyworld",
  "spatial",
]);

export const SPATIAL_PRESETS = Object.freeze({
  invasion: {
    code: 0,
    diffusion: 0.25,
    advection: 0.0,
    stochastic: false,
    tool: "rabbits",
    label: "Rabbits invading empty island (wave)",
  },
  spirals: {
    code: 1,
    diffusion: 0.16,
    advection: 0.0,
    stochastic: false,
    tool: "foxes",
    label: "Foxes following (spirals & patches)",
  },
  refuge: {
    code: 2,
    diffusion: 0.18,
    advection: 0.0,
    stochastic: false,
    tool: "refuge",
    label: "Refuge saving prey from collapse",
  },
  migration: {
    code: 3,
    diffusion: 0.15,
    advection: 2.2,
    stochastic: false,
    tool: "rabbits",
    label: "Seasonal migration toward better grazing",
  },
});

export const DAISYWORLD_PRESETS = Object.freeze({
  brightening: {
    luminosity: 1.0,
    lifeless: false,
    label: "Brightening star (black → white, L = 1.00)",
  },
  cool: {
    luminosity: 0.72,
    lifeless: false,
    label: "Cool young star (black daisies warm, L = 0.72)",
  },
  lifeless: {
    luminosity: 1.0,
    lifeless: true,
    label: "Lifeless planet (bare rock, L = 1.00)",
  },
  collapse: {
    luminosity: 1.62,
    lifeless: false,
    label: "Thermal collapse (star too bright, L = 1.62)",
  },
});

export const GARDEN_PRESETS = Object.freeze({
  balanced: { aphids: 520, ladybirds: 32, birds: 4, label: "Balanced season (520 / 32 / 4)" },
  alt: { aphids: 740, ladybirds: 44, birds: 5, label: "Second balance (740 / 44 / 5)" },
  collapse: {
    aphids: 520,
    ladybirds: 4,
    birds: 28,
    label: "Tipped into collapse: too many birds (520 / 4 / 28)",
  },
  overdose: {
    aphids: 300,
    ladybirds: 110,
    birds: 2,
    label: "Ladybird surge & crash (300 / 110 / 2)",
  },
});

export const SCENE_META = Object.freeze({
  cycles: {
    title: "Predator–prey oscillations — Lotka–Volterra & conserved phase loop",
    blurb:
      "Classic two-species Lotka–Volterra equations (α = 1.1, β = 0.4, δ = 0.1, γ = 0.4) integrated by fourth-order Runge–Kutta. Prey rise first, predators follow, and every orbit around the coexistence equilibrium (4.00, 2.75) conserves the Hamiltonian invariant V(x, y).",
    primaryPlotTitle: "Populations over time x(t), y(t)",
    primaryPlotCaption: "t: 0 → 28",
    primaryLegendA: "Prey x(t)",
    primaryLegendB: "Predators y(t)",
    primaryLegendC: "",
    secondaryPlotTitle: "Phase-plane orbit (x, y)",
    secondaryPlotCaption: "closed loop around (γ/δ, α/β)",
    secondaryLegendA: "Trajectory (x(t), y(t))",
    secondaryLegendB: "Equilibrium (4.00, 2.75)",
  },
  garden: {
    title: "The Predator Garden — aphids, ladybirds & birds across a 90-day season",
    blurb:
      "In the Conservatory's predator garden, aphids grow logistically toward carrying capacity K = 2 000, ladybirds eat aphids, and birds eat ladybirds. Any population driven below 1 individual goes permanently extinct (0) — balance all three so the garden survives a 90-day season.",
    primaryPlotTitle: "90-day Conservatory season",
    primaryPlotCaption: "days 0 → 90",
    primaryLegendA: "Aphids (÷10)",
    primaryLegendB: "Ladybirds (1×)",
    primaryLegendC: "Birds (×10)",
    secondaryPlotTitle: "Aphid–Ladybird phase plane (A, L)",
    secondaryPlotCaption: "spiral vs extinction boundary",
    secondaryLegendA: "Season trajectory (A, L)",
    secondaryLegendB: "Interior balance (600, 35)",
  },
  vines: {
    title: "The Breeding Vines — incomplete dominance & the recessive blue bloom",
    blurb:
      "The Conservatory vines carry an incompletely dominant pigment gene: BB blooms crimson, Bb blooms violet-pink, and the prized cerulean blue bloom hides behind homozygous recessive bb. Cross two pink carriers (Bb × Bb) to raise blue blooms in 1/4 of the offspring.",
    primaryPlotTitle: "Running phenotype fraction vs sample size n",
    primaryPlotCaption: "1 → N offspring",
    primaryLegendA: "Recessive blue (bb) fraction",
    primaryLegendB: "Crimson (BB) fraction",
    primaryLegendC: "Exact Punnett expectation",
    secondaryPlotTitle: "Expected vs observed phenotype proportions",
    secondaryPlotCaption: "Punnett ratio vs seeded draw",
    secondaryLegendA: "Expected Punnett ratio",
    secondaryLegendB: "Observed seeded fraction",
  },
  mendel: {
    title: "Mendel's 1866 peas — 3:1 monohybrid, 9:3:3:1 dihybrid & Pearson's χ²",
    blurb:
      "Gregor Mendel counted 5 474 round and 1 850 wrinkled F2 peas (2.96 : 1). Exact rational Punnett enumeration predicts 3/4 : 1/4, and Pearson's chi-squared statistic (χ² = 0.263) confirms how closely real seeded crosses scatter around the textbook expectation.",
    primaryPlotTitle: "Running phenotype fraction vs sample size n",
    primaryPlotCaption: "convergence to Punnett ratio",
    primaryLegendA: "Recessive fraction",
    primaryLegendB: "Dominant fraction",
    primaryLegendC: "Exact Punnett expectation",
    secondaryPlotTitle: "Expected vs observed phenotype proportions",
    secondaryPlotCaption: "Punnett ratio vs observed",
    secondaryLegendA: "Expected Punnett ratio",
    secondaryLegendB: "Observed fraction",
  },
  daisyworld: {
    title: "Daisyworld — a planet whose life keeps its own temperature steady",
    blurb:
      "Watson & Lovelock (1983) coupled black daisies (albedo 0.25) and white daisies (albedo 0.75) to Stefan–Boltzmann radiation balance (S = 917 W/m², bare ground 0.50, optimum 22.5 °C). As the star brightens, black daisies warm a dim sun and white daisies cool a bright sun — holding climate nearly flat until the star grows too bright for any daisy.",
    primaryPlotTitle: "Planet temperature vs star luminosity L",
    primaryPlotCaption: "°C across L: 0.5 → 2.0",
    primaryLegendA: "With daisies T(L)",
    primaryLegendB: "Lifeless bare planet",
    primaryLegendC: "Current star L",
    secondaryPlotTitle: "Daisy coverage vs star luminosity L",
    secondaryPlotCaption: "fraction of planet surface",
    secondaryLegendA: "Black daisies (A = 0.25)",
    secondaryLegendB: "White daisies (A = 0.75)",
    secondaryLegendC: "Current star L",
  },
  spatial: {
    title: "Predators and prey across a landscape — waves, refuges & seasonal migration",
    blurb:
      "Populations spread across a 64×64 habitat grid by reaction–diffusion and habitat-gradient migration. Release rabbits to watch a Fisher–KPP invasion wave move at 2√(rD), add foxes to form spirals and patches, paint predator-free refuges to prevent collapse, or track herds following seasonal grazing — compared directly against the well-mixed point model.",
    primaryPlotTitle: "Spatial vs point model",
    primaryPlotCaption: "mean density",
    primaryLegendA: "Spatial prey (rabbits)",
    primaryLegendB: "Spatial predators (foxes)",
    primaryLegendC: "Point-model prey (D = 0)",
    secondaryPlotTitle: "Phase plane (prey, pred)",
    secondaryPlotCaption: "spatial vs point",
    secondaryLegendA: "Spatial landscape mean",
    secondaryLegendB: "Well-mixed point model",
  },
});

/** Builds default state for a given scene slug. Pure. */
export function defaultSceneState(rawScene) {
  const scene = Object.hasOwn(SCENE_META, rawScene) ? rawScene : "cycles";
  return {
    scene,
    preset: "balanced",
    prey: 6.0,
    predators: 1.8,
    aphids: GARDEN_PRESETS.balanced.aphids,
    ladybirds: GARDEN_PRESETS.balanced.ladybirds,
    birds: GARDEN_PRESETS.balanced.birds,
    crossMode: scene === "mendel" ? 3 : 0,
    parentA: 1,
    parentB: 1,
    count: 20,
    seed: 42,
    daisyPreset: "brightening",
    luminosity: DAISYWORLD_PRESETS.brightening.luminosity,
    lifeless: DAISYWORLD_PRESETS.brightening.lifeless,
    spatialPreset: "invasion",
    diffusion: SPATIAL_PRESETS.invasion.diffusion,
    advection: SPATIAL_PRESETS.invasion.advection,
    stochastic: SPATIAL_PRESETS.invasion.stochastic,
    spatialTool: SPATIAL_PRESETS.invasion.tool,
  };
}

/** Parses URL hash parameters into a validated demo state object. Pure. */
export function stateFromHash(hash) {
  const params = new URLSearchParams((hash || "").replace(/^#/, ""));
  const base = defaultSceneState(params.get("scene"));

  const presetParam = params.get("preset");
  const preset = presetParam && Object.hasOwn(GARDEN_PRESETS, presetParam)
    ? presetParam
    : base.preset;
  const presetVals = GARDEN_PRESETS[preset];

  const daisyPreset = presetParam && Object.hasOwn(DAISYWORLD_PRESETS, presetParam)
    ? presetParam
    : base.daisyPreset;
  const daisyPresetVals = DAISYWORLD_PRESETS[daisyPreset];

  const spatialPreset = presetParam && Object.hasOwn(SPATIAL_PRESETS, presetParam)
    ? presetParam
    : base.spatialPreset;
  const spatialPresetVals = SPATIAL_PRESETS[spatialPreset];

  const num = (key, fallback, lo, hi) => {
    const raw = params.get(key);
    if (raw === null || raw === "") return fallback;
    const v = Number(raw);
    return Number.isFinite(v) ? Math.max(lo, Math.min(hi, v)) : fallback;
  };

  const rawLifeless = params.get("lifeless");
  const lifeless = rawLifeless === null
    ? daisyPresetVals.lifeless
    : rawLifeless === "1" || rawLifeless === "true";

  const rawStochastic = params.get("stochastic");
  const stochastic = rawStochastic === null
    ? spatialPresetVals.stochastic
    : rawStochastic === "1" || rawStochastic === "true";

  const rawTool = params.get("tool");
  const validTools = new Set(["rabbits", "foxes", "refuge", "erase"]);
  const spatialTool = rawTool && validTools.has(rawTool) ? rawTool : spatialPresetVals.tool;

  return {
    ...base,
    preset,
    daisyPreset,
    spatialPreset,
    prey: num("prey", base.prey, 0.2, 16.0),
    predators: num("predators", base.predators, 0.2, 16.0),
    aphids: num("aphids", presetVals.aphids, 0, 2000),
    ladybirds: num("ladybirds", presetVals.ladybirds, 0, 160),
    birds: num("birds", presetVals.birds, 0, 40),
    crossMode: Math.round(num("mode", base.crossMode, 0, 3)),
    parentA: Math.round(num("pa", base.parentA, 0, 4)),
    parentB: Math.round(num("pb", base.parentB, 0, 4)),
    count: Math.round(num("n", base.count, 1, 10000)),
    seed: Math.round(num("seed", base.seed, 1, 999999)),
    luminosity: num("lum", daisyPresetVals.luminosity, 0.5, 2.0),
    lifeless,
    diffusion: num("d", spatialPresetVals.diffusion, 0.0, 0.6),
    advection: num("adv", spatialPresetVals.advection, 0.0, 3.5),
    stochastic,
    spatialTool,
  };
}

/** Serializes demo state into a shareable URL hash string. Pure. */
export function hashFromState(st) {
  const params = new URLSearchParams();
  const scene = Object.hasOwn(SCENE_META, st.scene) ? st.scene : "cycles";
  params.set("scene", scene);
  if (scene === "garden" && st.preset && st.preset !== "balanced") {
    params.set("preset", st.preset);
  }
  if (scene === "vines" || scene === "mendel") {
    if (st.count !== 20) params.set("n", String(st.count));
    if (scene === "mendel" && st.crossMode !== 3) params.set("mode", String(st.crossMode));
  }
  if (scene === "daisyworld") {
    if (st.daisyPreset && st.daisyPreset !== "brightening" && st.daisyPreset !== "custom") {
      params.set("preset", st.daisyPreset);
    } else if (st.daisyPreset === "custom") {
      params.set("lum", Number(st.luminosity).toFixed(2));
      if (st.lifeless) params.set("lifeless", "1");
    }
  }
  if (scene === "spatial") {
    if (st.spatialPreset && st.spatialPreset !== "invasion") {
      params.set("preset", st.spatialPreset);
    }
    if (st.stochastic) params.set("stochastic", "1");
  }
  return `#${params.toString()}`;
}
