// state.js — URL hash parsing and scene metadata for the Flocks and Schools demo.
// Keeps hash state pure and unit-testable without a browser DOM.

export const SCENE_SLUGS = Object.freeze(["murmuration", "sardines", "vicsek", "single"]);

export const SCENE_META = Object.freeze({
  murmuration: {
    title: "Starling murmuration at dusk — 5 000 birds & diving falcon",
    blurb:
      "Five thousand European starlings coordinate through their 7 nearest visible neighbours, banking into dusk turns while WeatherSim wind drifts the flock and a falcon triggers flash-expansion waves.",
    hint: "Drag to orbit, scroll to zoom. Click anywhere in the sky (or switch to Steer mode) to send the falcon diving through that spot.",
    predLabel: "Auto-swoop falcon",
    plotTitle: "Order parameter φ(t)",
    plotCaption: "0 → 1",
    firstLegend: "Order φ = |Σvᵢ|/(N·v)",
    secondLegend: "Agitation wave",
    warmupSteps: 8,
    defaultNoise: 0.14,
    defaultWind: 0.45,
  },
  sardines: {
    title: "Sardine school — splitting around a predator & re-forming",
    blurb:
      "One thousand five hundred sardines swim at 1.2–4.5 m/s around underwater reef boulders. As the hunting predator cuts through, the school parts cleanly on both sides and closes back behind it.",
    hint: "Drag to orbit, scroll to zoom. Click the school to steer the hunting predator through the sardines.",
    predLabel: "Auto-hunt shark",
    plotTitle: "Order parameter φ(t)",
    plotCaption: "0 → 1",
    firstLegend: "Order φ = |Σvᵢ|/(N·v)",
    secondLegend: "Agitation wave",
    warmupSteps: 20,
    defaultNoise: 0.08,
    defaultWind: 0.0,
  },
  vicsek: {
    title: "Vicsek (1995) model — order-to-chaos phase transition",
    blurb:
      "Four hundred self-propelled particles in a periodic 2D box (density ρ = 4, radius r = 1). Colour encodes heading angle: drag η down toward 0 to watch spontaneous global order emerge, or up toward 2π to melt into chaos.",
    hint: "Drag the angular noise slider η from 0 (ordered, φ → 1) to 2π ≈ 6.28 (disordered, φ < 0.1) and watch φ(t) respond live.",
    predLabel: "Predator",
    plotTitle: "Order parameter φ(η)",
    plotCaption: "η: 0 → 2π",
    firstLegend: "Phase curve φ(η)",
    secondLegend: "Live (η, φ)",
    warmupSteps: 140,
    defaultNoise: 0.35,
    defaultWind: 0.0,
  },
  single: {
    title: "Single starling — zero neighbours, straight steady flight",
    blurb:
      "With no flockmates, no predator and no wind, Reynolds' local rules produce zero steering force: a lone starling flies dead straight at its cruising speed. Collective motion is purely emergent.",
    hint: "Drag to orbit the camera around the lone starling as it holds a constant heading.",
    predLabel: "Predator",
    plotTitle: "Order parameter φ(t)",
    plotCaption: "0 → 1",
    firstLegend: "Order φ = |Σvᵢ|/(N·v)",
    secondLegend: "Agitation",
    warmupSteps: 18,
    defaultNoise: 0.0,
    defaultWind: 0.0,
  },
});

/** Builds the default interactive state for a given scene slug. Pure. */
export function defaultSceneState(rawScene) {
  const scene = Object.hasOwn(SCENE_META, rawScene) ? rawScene : "murmuration";
  const meta = SCENE_META[scene];
  return {
    scene,
    still: false,
    noise: meta.defaultNoise,
    warmup: meta.warmupSteps,
    count: 0,
    wind: meta.defaultWind,
  };
}

/** Parses URL hash parameters into a validated demo state object. Pure. */
export function stateFromHash(hash) {
  const params = new URLSearchParams((hash || "").replace(/^#/, ""));
  const base = defaultSceneState(params.get("scene"));
  const still = params.get("still") === "1" || params.get("still") === "true";

  const noiseParam = params.get("noise");
  const noise = noiseParam !== null && noiseParam !== "" && Number.isFinite(Number(noiseParam))
    ? Math.max(0, Math.min(6.283, Number(noiseParam)))
    : base.noise;

  const stepsParam = params.get("steps");
  const warmup = stepsParam !== null && stepsParam !== "" && Number.isFinite(Number(stepsParam))
    ? Math.max(0, Math.min(2400, Math.round(Number(stepsParam))))
    : base.warmup;

  const countParam = params.get("count");
  const count = countParam !== null && countParam !== "" && Number.isFinite(Number(countParam))
    ? Math.max(0, Math.min(8000, Math.round(Number(countParam))))
    : 0;

  return { ...base, still, noise, warmup, count };
}

/** Serializes demo state into a shareable URL hash string. Pure. */
export function hashFromState(st) {
  const params = new URLSearchParams();
  const scene = Object.hasOwn(SCENE_META, st.scene) ? st.scene : "murmuration";
  params.set("scene", scene);
  if (scene === "vicsek") params.set("noise", Number(st.noise || 0).toFixed(2));
  if (st.still) params.set("still", "1");
  return `#${params.toString()}`;
}
