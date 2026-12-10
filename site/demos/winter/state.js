// state.js — URL-hash state and scenario metadata for the winter garden demo.

export const SCENE_INFO = Object.freeze({
  overnight: {
    title: "Overnight snowfall — roofs and fence tops white, walls bare",
    blurb: "Snow settles in proportion to upward exposure max(0, n·up) and sky visibility. Fresh snow density follows Hedstrom & Pomeroy (1998) while vertical brick walls and fence posts stay strictly bare.",
    caption: "Drag to orbit · Scroll to zoom · Watch snow cap the 28° roof and fence rail while vertical walls stay bare.",
    defaultSpeed: 3600,
  },
  thaw: {
    title: "Sunny midday thaw — south-facing roof clears first, north stays white",
    blurb: "Direct winter sunlight hits the south-facing slate slope at a high angle, supplying absorbed shortwave energy (1 − α)·S that warms the pack to 0 °C and melts it at 334 kJ/kg while the shaded north slope stays snow-covered.",
    caption: "Right slope faces south (+Z, sunlit & clearing); left slope faces north (−Z, shaded & white).",
    defaultSpeed: 1800,
  },
  pond: {
    title: "A pond freezing over five cold nights — Stefan's law",
    blurb: "Freezing water conducts heat upward through the growing ice slab: h = √(2·k_ice·ΔT·t / (ρ_ice·L_f)). Ice thickens fastest on the first cold nights and slows as thickness and snow cover insulate the pond.",
    caption: "The cyan gauge post beside the pond tracks Stefan ice thickness in real time.",
    defaultSpeed: 14400,
  },
  steep: {
    title: "Steep roof shedding its snow — 60° Alpine shed vs 28° cottage",
    blurb: "Snow holds on the gentle 28° cottage roof but slides off the 60° shed roof above snow's 50° critical angle of repose, piling into a snowdrift along the shed eaves.",
    caption: "Compare the snow-blanketed 28° cottage roof (left) against the bare 60° shed roof and its eave drift (right).",
    defaultSpeed: 3600,
  },
  warm: {
    title: "A warm winter day (+6 °C) — no snow, rain instead",
    blurb: "Above the +1 °C rain–snow threshold, precipitation falls as liquid rain instead of snow: zero snow accumulates on roofs or fence tops, surfaces darken wet, and the garden pond stays open unfrozen water.",
    caption: "Lower the temperature slider below +1 °C to switch the rainfall over to settling snow.",
    defaultSpeed: 3600,
  },
});

const VALID_SCENES = new Set(Object.keys(SCENE_INFO));

export function stateFromHash(hash) {
  const params = new URLSearchParams((hash || "").replace(/^#/, ""));
  const rawScene = params.get("scene") || "overnight";
  const scene = VALID_SCENES.has(rawScene) ? rawScene : "overnight";
  const info = SCENE_INFO[scene];
  const speed = Number(params.get("speed")) || info.defaultSpeed;
  const extraHours = Math.max(0, Number(params.get("h")) || 0);
  const still = params.get("still") === "1";
  return { scene, speed, extraHours, still };
}

export function hashFromState(state) {
  const p = new URLSearchParams();
  if (state.scene && state.scene !== "overnight") p.set("scene", state.scene);
  if (state.extraHours > 0) p.set("h", String(state.extraHours));
  if (state.still) p.set("still", "1");
  const s = p.toString();
  return s ? `#${s}` : "";
}
