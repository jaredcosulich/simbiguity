// Pure state, preset definitions, URL hash codec, and WASM argument builders
// for the Fireflies pulse-coupled oscillators demo.

export const FIELD_SIZE = 60.0;
export const STEP_DT = 0.02;

export const NIGHT_MODES = Object.freeze({
  full: Object.freeze({
    label: "Full moon (~0.2 lx)",
    jd: 2460718.6666666665,
  }),
  quarter: Object.freeze({
    label: "First quarter (~0.02 lx)",
    jd: 2460829.6458333335,
  }),
  new: Object.freeze({
    label: "New moon (~0.001 lx)",
    jd: 2460851.6458333335,
  }),
});

export const SCENES = Object.freeze({
  dusk: Object.freeze({
    title: "Dusk: random flickering becoming unison",
    blurb:
      "180 fireflies scatter across a moonlit Smoky Mountains meadow with random phases and wide visibility. " +
      "Each concave Mirollo–Strogatz pulse pulls laggards forward until the entire meadow flashes as one.",
    count: 180,
    epsilon: 0.0015,
    radius: 90,
    adapt: 0.04,
    torch: false,
    torchPeriod: 1.2,
    occluder: false,
    eyeLevel: true,
    night: "full",
    t: 40.2,
    seed: 42,
  }),
  waves: Object.freeze({
    title: "Short visibility: waves of light rolling across the field",
    blurb:
      "Shortening sight range to 9 m breaks global unison into local neighbourhoods. " +
      "Flashes ripple across the meadow as travelling waves — toggle the stone wall to split the field in two.",
    count: 240,
    epsilon: 0.015,
    radius: 9,
    adapt: 0.02,
    torch: false,
    torchPeriod: 1.2,
    occluder: false,
    eyeLevel: false,
    night: "full",
    t: 30,
    seed: 19,
  }),
  torch: Object.freeze({
    title: "Leading the swarm with a flashing torch",
    blurb:
      "With Ermentrout (1991) frequency adaptation active, a steady amber torch flashing at 1.22 s (0.82 Hz) " +
      "slows the 1.0 Hz Pteroptyx swarm until the meadow locks to the torch's beat with near-zero lag.",
    count: 160,
    epsilon: 0.006,
    radius: 90,
    adapt: 0.14,
    torch: true,
    torchPeriod: 1.22,
    occluder: false,
    eyeLevel: false,
    night: "full",
    t: 35.4,
    seed: 7,
  }),
  wall: Object.freeze({
    title: "Dry-stone wall: two out-of-step meadows",
    blurb:
      "The 3D dry-stone wall matches the engine's LineOccluder bounds exactly, blocking line of sight across the centre " +
      "so the left and right halves of the field lock into independent rhythms.",
    count: 240,
    epsilon: 0.015,
    radius: 9,
    adapt: 0.02,
    torch: false,
    torchPeriod: 1.2,
    occluder: true,
    eyeLevel: false,
    night: "full",
    t: 30,
    seed: 19,
  }),
});

/** Clamps finite numeric input into `[lo, hi]`, returning `fallback` if absent or non-finite. */
export function clampNum(v, lo, hi, fallback) {
  if (v === null || v === undefined || v === "") return fallback;
  const n = Number(v);
  if (!Number.isFinite(n)) return fallback;
  return Math.max(lo, Math.min(hi, n));
}

/** Maps slider visibility radius (`>= 88` meaning all-to-all) to the WASM radius (`0.0` = ∞). */
export function effectiveRadius(r) {
  return r >= 88 ? 0.0 : r;
}

/** Resolves a night-phase key into its Julian day metadata. */
export function nightModeFor(key) {
  return NIGHT_MODES[key] ? key : "full";
}

/** Builds a fresh live-playing state object for a named scene preset. */
export function stateForScene(sceneKey) {
  const key = SCENES[sceneKey] ? sceneKey : "dusk";
  const base = SCENES[key];
  return {
    scene: key,
    count: base.count,
    epsilon: base.epsilon,
    radius: base.radius,
    adapt: base.adapt,
    torch: base.torch,
    torchPeriod: base.torchPeriod,
    occluder: base.occluder,
    eyeLevel: base.eyeLevel,
    night: base.night,
    seed: base.seed,
    t: base.t,
    play: true,
  };
}

/** Parses URL hash query parameters into a validated fireflies demo state. */
export function parseHash(hash) {
  const raw = (hash || "").replace(/^#/, "");
  const params = new URLSearchParams(raw);
  const sceneKey = SCENES[params.get("scene")] ? params.get("scene") : "dusk";
  const base = SCENES[sceneKey];
  const hasExplicitT = params.has("t");
  const playParam = params.get("play");
  const play = playParam !== null ? playParam === "1" || playParam === "true" : !hasExplicitT;
  const night = params.has("night") ? nightModeFor(params.get("night")) : base.night;
  return {
    scene: sceneKey,
    count: Math.round(clampNum(params.get("count"), 20, 600, base.count)),
    epsilon: clampNum(params.get("epsilon"), 0, 0.08, base.epsilon),
    radius: clampNum(params.get("radius"), 6, 90, base.radius),
    adapt: clampNum(params.get("adapt"), 0, 0.2, base.adapt),
    torch: params.has("torch")
      ? params.get("torch") === "1" || params.get("torch") === "true"
      : base.torch,
    torchPeriod: clampNum(params.get("torchPeriod"), 0.72, 1.42, base.torchPeriod),
    occluder: params.has("occluder")
      ? params.get("occluder") === "1" || params.get("occluder") === "true"
      : base.occluder,
    eyeLevel: params.has("eye")
      ? params.get("eye") === "1" || params.get("eye") === "true"
      : base.eyeLevel,
    night,
    seed: Math.round(clampNum(params.get("seed"), 1, 99999, base.seed)),
    t: clampNum(params.get("t"), 0, 120, base.t),
    play,
  };
}

/** Serialises fireflies demo state into a canonical URL hash string. */
export function formatHash(st) {
  const p = new URLSearchParams();
  p.set("scene", st.scene);
  p.set("radius", String(Math.round(st.radius)));
  p.set("epsilon", st.epsilon.toFixed(3));
  p.set("adapt", st.adapt.toFixed(2));
  if (st.torch) {
    p.set("torch", "1");
    p.set("torchPeriod", st.torchPeriod.toFixed(2));
  }
  if (st.occluder) p.set("occluder", "1");
  if (st.eyeLevel) p.set("eye", "1");
  if (st.night && st.night !== "full") p.set("night", nightModeFor(st.night));
  if (!st.play) {
    p.set("t", st.t.toFixed(1));
    p.set("play", "0");
  }
  return `#${p.toString()}`;
}

/** Builds arguments for `rhythmsApi.evalFireflies`. */
export function buildEvalArgs(st) {
  return {
    n: st.count,
    fieldSize: FIELD_SIZE,
    epsilon: st.epsilon,
    visibilityRadius: effectiveRadius(st.radius),
    adaptationRate: st.adapt,
    torchEnabled: st.torch,
    torchPeriod: st.torchPeriod,
    occluderEnabled: st.occluder,
    duration: st.t,
    dt: STEP_DT,
    seed: st.seed,
  };
}

/** Builds arguments for `rhythmsApi.initLiveFireflies`. */
export function buildLiveInitArgs(st) {
  return {
    n: st.count,
    fieldSize: FIELD_SIZE,
    epsilon: st.epsilon,
    visibilityRadius: effectiveRadius(st.radius),
    adaptationRate: st.adapt,
    torchEnabled: st.torch,
    torchPeriod: st.torchPeriod,
    occluderEnabled: st.occluder,
    seed: st.seed,
  };
}

/** Builds arguments for `rhythmsApi.stepLiveFireflies`. */
export function buildLiveStepArgs(st, steps = 2) {
  return {
    epsilon: st.epsilon,
    visibilityRadius: effectiveRadius(st.radius),
    adaptationRate: st.adapt,
    torchEnabled: st.torch,
    torchPeriod: st.torchPeriod,
    occluderEnabled: st.occluder,
    steps,
    dt: STEP_DT,
  };
}
