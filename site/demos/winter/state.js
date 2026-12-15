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
  crystal: {
    title: "Grow a snowflake — six-fold crystal growth on the Nakaya diagram",
    blurb: "Drag a falling path through temperature and supersaturation on the Nakaya–Libbrecht morphology diagram: plates grow near −2 °C, needles near −5 °C, and branched stellar dendrites near −15 °C in humid air. Multi-layer paths record every cloud layer in the snowflake's shape.",
    caption: "Drag points on the Nakaya diagram or click a preset to grow a crystal layer by layer with bit-exact 60° symmetry.",
    defaultSpeed: 3600,
  },
});

export const CRYSTAL_PRESETS = Object.freeze({
  dendrite: {
    label: "Stellar dendrite (−15 °C)",
    title: "Stellar dendrite at −15 °C (humid air)",
    blurb: "Near −15 °C in humid cloud air (high supersaturation), diffusion starves the flat faces while the six corners race outward and sprout side branches — the classic six-armed stellar dendrite.",
    layers: [{ tempC: -15, supersat: 0.24, steps: 360 }],
  },
  plate: {
    label: "Hexagonal plate (−2 °C)",
    title: "Hexagonal plate at −2 °C",
    blurb: "Just below freezing near −2 °C, basal facets advance steadily across all six faces, building a compact, crisp hexagonal plate with high fill ratio and exact 60° symmetry.",
    layers: [{ tempC: -2, supersat: 0.12, steps: 24 }],
  },
  "two-layer": {
    label: "Two-layer: plate + dendritic arms",
    title: "Two-layer flake — plate centre (−2 °C) with dendritic arms (−15 °C)",
    blurb: "A falling crystal records its atmospheric journey: it starts as a solid hexagonal plate near −2 °C, then falls into a cold humid −15 °C layer where six delicate dendritic arms sprout from the plate's corners.",
    layers: [
      { tempC: -2, supersat: 0.12, steps: 14 },
      { tempC: -15, supersat: 0.25, steps: 220 },
    ],
  },
  needle: {
    label: "Needle (−5 °C)",
    title: "Slender needle at −5 °C (humid air)",
    blurb: "Near −5 °C in humid air, prismatic c-axis growth outpaces basal spreading by more than 4:1, stretching the hexagonal prism into a slender ice needle (side-profile inset bottom-right).",
    layers: [{ tempC: -5, supersat: 0.20, steps: 26 }],
  },
});

const VALID_SCENES = new Set(Object.keys(SCENE_INFO));
const VALID_CRYSTAL_PRESETS = new Set(Object.keys(CRYSTAL_PRESETS));
const VALID_CRYSTAL_MODELS = new Set(["reiter", "gravner-griffeath"]);

export function stateFromHash(hash) {
  const params = new URLSearchParams((hash || "").replace(/^#/, ""));
  const rawScene = params.get("scene") || "overnight";
  const scene = VALID_SCENES.has(rawScene) ? rawScene : "overnight";
  const info = SCENE_INFO[scene];
  const speed = Number(params.get("speed")) || info.defaultSpeed;
  const extraHours = Math.max(0, Number(params.get("h")) || 0);
  const still = params.get("still") === "1";
  const rawPreset = params.get("preset") || "dendrite";
  const preset = VALID_CRYSTAL_PRESETS.has(rawPreset) ? rawPreset : "dendrite";
  const rawModel = params.get("model") || "reiter";
  const model = VALID_CRYSTAL_MODELS.has(rawModel) ? rawModel : "reiter";
  return { scene, speed, extraHours, still, preset, model };
}

export function hashFromState(state) {
  const p = new URLSearchParams();
  if (state.scene && state.scene !== "overnight") p.set("scene", state.scene);
  if (state.scene === "crystal") {
    if (state.preset && state.preset !== "dendrite") p.set("preset", state.preset);
    if (state.model && state.model !== "reiter") p.set("model", state.model);
  }
  if (state.extraHours > 0) p.set("h", String(state.extraHours));
  if (state.still) p.set("still", "1");
  const s = p.toString();
  return s ? `#${s}` : "";
}
