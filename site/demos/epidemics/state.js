// state.js — URL hash state and scene presets for the Epidemics demo.

export const STEP_DT = 0.25; // days per simulation step

export const SCENE_PRESETS = Object.freeze({
  "well-mixed": {
    scene: "well-mixed",
    title: "Well-mixed village vs the SIR ODE curve",
    blurb:
      "An Erdős–Rényi village of 150 residents joined by random contacts. Watch the discrete outbreak track the smooth Kermack–McKendrick SIR curve, peak as susceptibles cross N / R0, and settle near the exact final size z = 1 − exp(−R0 z).",
    caption:
      "Click any villager to vaccinate them (Shift-click to introduce a case). Node size shows contact count.",
    network: "erdos-renyi",
    r0: 2.5,
    vax: 0.0,
    strategy: "targeted",
    dist: 1.0,
    isolate: 0.0,
    seed: 12,
    t: 22,
    play: false,
  },
  fizzle: {
    scene: "fizzle",
    title: "R0 just above 1 — stochastic fade-outs by chance",
    blurb:
      "At R0 = 1.35, the smooth ODE always predicts a small epidemic, yet a single patient zero in a real town of 100 often recovers before passing the illness on. The chart shows 12 seeded Gillespie stochastic trajectories from the same R0.",
    caption:
      "Press 'New seed' to replay chance: some introductions die out after 1–4 cases while others take off.",
    network: "erdos-renyi",
    r0: 1.35,
    vax: 0.0,
    strategy: "targeted",
    dist: 1.0,
    isolate: 0.0,
    seed: 7,
    t: 32,
    play: false,
  },
  vaccination: {
    scene: "vaccination",
    title: "Vaccinating hubs vs random villagers on a scale-free network",
    blurb:
      "Two identical Barabási–Albert villages with the exact same vaccine supply (20%) and initial cases. Random vaccination leaves the central super-connected hubs exposed; targeting the highest-degree hubs shatters transmission.",
    caption:
      "Left: random vaccination. Right: hub-targeted (or ring) vaccination with the exact same dose count.",
    network: "scale-free",
    r0: 2.6,
    vax: 0.2,
    strategy: "targeted",
    dist: 1.0,
    isolate: 0.0,
    seed: 19,
    t: 32,
    play: false,
  },
  distancing: {
    scene: "distancing",
    title: "Distancing & isolation — flattening the epidemic curve",
    blurb:
      "Lowering per-contact transmission (distancing) and isolating symptomatic cases cuts the effective reproduction number, pushing the infection peak below hospital capacity and spreading cases over a longer horizon.",
    caption:
      "Left: distancing & isolation active. Right: unmitigated baseline on the identical small-world contact graph.",
    network: "small-world",
    r0: 3.4,
    vax: 0.0,
    strategy: "targeted",
    dist: 0.55,
    isolate: 0.2,
    seed: 11,
    t: 28,
    play: false,
  },
});

function clamp(v, lo, hi) {
  return Math.min(hi, Math.max(lo, v));
}

/** Returns a fresh mutable state object for `sceneKey`. */
export function stateForScene(sceneKey) {
  const base = SCENE_PRESETS[sceneKey] ?? SCENE_PRESETS["well-mixed"];
  return {
    scene: base.scene,
    network: base.network,
    r0: base.r0,
    vax: base.vax,
    strategy: base.strategy,
    dist: base.dist,
    isolate: base.isolate,
    seed: base.seed,
    t: base.t,
    play: base.play,
  };
}

/** Parses URL hash parameters (`#scene=vaccination&r0=2.6&vax=0.2&t=32&play=0`). */
export function parseHash(hash) {
  const raw = (hash ?? "").replace(/^#/, "");
  const params = new URLSearchParams(raw);
  const sceneKey = params.get("scene");
  const st = stateForScene(sceneKey && SCENE_PRESETS[sceneKey] ? sceneKey : "well-mixed");

  const net = params.get("network");
  if (net === "erdos-renyi" || net === "scale-free" || net === "small-world") {
    st.network = net;
  }
  const strat = params.get("strategy");
  if (strat === "random" || strat === "targeted" || strat === "ring") {
    st.strategy = strat;
  }
  if (params.has("r0")) {
    const v = Number(params.get("r0"));
    if (Number.isFinite(v)) st.r0 = clamp(v, 0.5, 6.0);
  }
  if (params.has("vax")) {
    const v = Number(params.get("vax"));
    if (Number.isFinite(v)) st.vax = clamp(v, 0.0, 0.85);
  }
  if (params.has("dist")) {
    const v = Number(params.get("dist"));
    if (Number.isFinite(v)) st.dist = clamp(v, 0.2, 1.0);
  }
  if (params.has("isolate")) {
    const v = Number(params.get("isolate"));
    if (Number.isFinite(v)) st.isolate = clamp(v, 0.0, 1.0);
  }
  if (params.has("seed")) {
    const v = Number(params.get("seed"));
    if (Number.isFinite(v)) st.seed = Math.max(1, Math.round(v));
  }
  if (params.has("t")) {
    const v = Number(params.get("t"));
    if (Number.isFinite(v)) st.t = clamp(v, 0.0, 120.0);
  }
  if (params.has("play")) {
    const p = params.get("play");
    st.play = p === "1" || p === "true";
  }
  return st;
}

/** Formats the current state back into a canonical URL hash string. */
export function formatHash(st) {
  const parts = [
    `scene=${encodeURIComponent(st.scene)}`,
    `network=${encodeURIComponent(st.network)}`,
    `r0=${Number(st.r0).toFixed(2)}`,
    `vax=${Number(st.vax).toFixed(2)}`,
    `strategy=${encodeURIComponent(st.strategy)}`,
    `dist=${Number(st.dist).toFixed(2)}`,
    `isolate=${Number(st.isolate).toFixed(2)}`,
    `seed=${Math.round(st.seed)}`,
    `t=${Number(st.t).toFixed(1)}`,
    `play=${st.play ? 1 : 0}`,
  ];
  return `#${parts.join("&")}`;
}

/** Computes the integer number of fixed `STEP_DT` ticks to reach `targetTime`. */
export function stepsForTime(targetTime) {
  if (!Number.isFinite(targetTime) || targetTime <= 0) return 0;
  return Math.min(480, Math.round(targetTime / STEP_DT));
}
