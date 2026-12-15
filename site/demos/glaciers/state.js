// state.js — scenario metadata and URL-hash state codec for the Glaciers showcase.

export const SCENE_INFO = Object.freeze({
  grow: {
    title: "Growing glacier — snowfields feeding a valley tongue",
    blurb:
      "Snow accumulates above the amber equilibrium-line altitude (ELA), deforms under Glen's flow law (n = 3) and slides down the mountain cirque into the valley below, where it melts. Drag to orbit or shift the ELA to watch the ice tongue respond.",
    caption:
      "White firn above the dashed amber ELA contour; translucent blue glacial ice flowing down-valley with crevasse ogives below.",
    chartTitle: "Longitudinal thalweg profile & ELA",
    defaultEla: 2820,
    defaultGrad: 0.0065,
    defaultWarming: 0.0,
    defaultHideIce: false,
  },
  retreat: {
    title: "A warming century — terminus retreat marked by year",
    blurb:
      "Starting from a mature cool-climate valley glacier (Year 0), warming by +2.6 °C over a century lifts the effective ELA by ~400 m. Terracotta-to-gold moraine arcs on the valley floor mark where the snout stood every 20 years.",
    caption:
      "Dated moraine arcs trace the retreating glacier snout up-valley as the amber snowline climbs.",
    chartTitle: "Terminus retreat by year & longitudinal profile",
    defaultEla: 2680,
    defaultGrad: 0.0065,
    defaultWarming: 2.6,
    defaultHideIce: false,
  },
  carve: {
    title: "Carving — a V-shaped river valley turned into a U",
    blurb:
      "Weertman basal sliding generates bedrock abrasion proportional to sliding speed (ė = Ka·ub), fed directly into simbiguity-terrain's Heightfield. Over millennia of fast-forward carving, the sharp fluvial V-gorge widens and flattens into a steep-walled U-shaped glacial trough.",
    caption:
      "Pale glacially scoured granite walls and the cross-section plot show the original V-valley (dashed) carved into a U-trough (solid).",
    chartTitle: "Mid-valley cross-section: V-valley vs carved U-trough",
    defaultEla: 2780,
    defaultGrad: 0.0070,
    defaultWarming: 0.0,
    defaultHideIce: false,
  },
});

/** Parses URL hash parameters into a normalized glacier showcase state. */
export function stateFromHash(hash) {
  const params = new URLSearchParams((hash || "").replace(/^#/, ""));
  const rawScene = params.get("scene");
  const scene = Object.hasOwn(SCENE_INFO, rawScene) ? rawScene : "grow";
  const info = SCENE_INFO[scene];

  const elaRaw = Number(params.get("ela"));
  const ela = params.has("ela") && Number.isFinite(elaRaw)
    ? Math.max(2100, Math.min(3400, elaRaw))
    : info.defaultEla;

  const gradRaw = Number(params.get("grad"));
  const grad = params.has("grad") && Number.isFinite(gradRaw)
    ? Math.max(0.002, Math.min(0.014, gradRaw))
    : info.defaultGrad;

  const warmRaw = Number(params.get("warming"));
  const warming = params.has("warming") && Number.isFinite(warmRaw)
    ? Math.max(-3.0, Math.min(5.0, warmRaw))
    : info.defaultWarming;

  const hideIce = params.get("hideIce") === "1" || info.defaultHideIce;
  const still = params.get("still") === "1";

  return { scene, ela, grad, warming, hideIce, still };
}

/** Encodes showcase state into a compact URL hash string. */
export function hashFromState(state) {
  const info = SCENE_INFO[state.scene] || SCENE_INFO.grow;
  const params = new URLSearchParams();
  params.set("scene", state.scene);
  if (Math.abs(state.ela - info.defaultEla) >= 5) {
    params.set("ela", String(Math.round(state.ela)));
  }
  if (Math.abs(state.grad - info.defaultGrad) >= 0.0002) {
    params.set("grad", state.grad.toFixed(4));
  }
  if (Math.abs(state.warming - info.defaultWarming) >= 0.05) {
    params.set("warming", state.warming.toFixed(1));
  }
  if (state.hideIce) params.set("hideIce", "1");
  if (state.still) params.set("still", "1");
  return `#${params.toString()}`;
}
