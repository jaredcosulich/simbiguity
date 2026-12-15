// state.js — URL hash parsing, serialization, and preset copy for the Avalanche showcase.

export const PRESET_INFO = Object.freeze({
  dry: {
    code: 0,
    title: "Dry-Snow Slab & Powder Cloud — 38° alpine crown release",
    blurb:
      "A brittle winter slab fractures on a sunlit 38° alpine bowl (low Coulomb friction μ = 0.155, high Voellmy turbulence ξ = 2000 m/s²), accelerating down the couloir, entraining loose basal snow, and lofting a billowing backlit powder-snow suspension cloud.",
    caption:
      "Drag to orbit, scroll to zoom. Click on the upper snowpack to trigger a fresh slab fracture, or switch click mode to place an earth deflection berm.",
    defaultMu: 0.155,
    defaultXi: 2000,
    defaultSlab: 2.6,
    defaultEntrainment: true,
    defaultWarmup: 11.5,
    defaultClickMode: "slab",
  },
  wet: {
    code: 1,
    title: "Wet-Snow Gully Flow — dense slow lobate tongues & short runout",
    blurb:
      "Warm, heavy wet snow carries high basal Coulomb friction (μ = 0.38) and strong collisional drag (ξ = 550 m/s²). With no suspended powder cloud, the thick slushy lobe creeps down the gully and arrests cleanly high on the transition fan.",
    caption:
      "Compare the shorter runout and zero powder cloud against the dry-snow preset. Raise μ further to watch Coulomb stick-stop arrest halt the tongue even earlier.",
    defaultMu: 0.38,
    defaultXi: 550,
    defaultSlab: 2.8,
    defaultEntrainment: true,
    defaultWarmup: 16.5,
    defaultClickMode: "slab",
  },
  berm: {
    code: 2,
    title: "Village Deflection Dam — V-shaped earth wedge splitting the lobe",
    blurb:
      "A 19 m compacted-earth V-wedge placed on the upper runout fan redirects oncoming avalanche momentum laterally around a cluster of five alpine chalets, keeping the village clear while twin deflected arms race past on both flanks.",
    caption:
      "Click anywhere on the runout fan to place additional V-shaped deflection berms, or release another slab from the upper bowl to test your defenses.",
    defaultMu: 0.15,
    defaultXi: 2050,
    defaultSlab: 2.9,
    defaultEntrainment: true,
    defaultWarmup: 15.5,
    defaultClickMode: "berm",
  },
  rock: {
    code: 3,
    title: "Rocky Landslide Runout — high internal friction & steep levees",
    blurb:
      "A dense 1850 kg/m³ granite rockslide (μ = 0.48, φ = 38° Rankine internal friction) surges down a bare alpine chute, builds steep lateral debris levees under passive earth pressure, and locks abruptly at the mouth of the couloir.",
    caption:
      "Notice how high basal friction and steep Rankine earth pressure produce thick, steep-fronted rocky deposits with high impact pressure despite lower speed.",
    defaultMu: 0.48,
    defaultXi: 340,
    defaultSlab: 3.4,
    defaultEntrainment: false,
    defaultWarmup: 14.0,
    defaultClickMode: "slab",
  },
});

const VALID_PRESETS = Object.keys(PRESET_INFO);

function parseNum(v, fallback, min, max) {
  if (v === null || v === undefined || v === "") return fallback;
  const n = Number(v);
  if (!Number.isFinite(n)) return fallback;
  return Math.max(min, Math.min(max, n));
}

function parseCam(raw) {
  if (!raw) return null;
  const parts = raw.split(",").map(Number);
  if (parts.length !== 3 || parts.some((n) => !Number.isFinite(n))) return null;
  return parts;
}

/** Parses URL hash `#preset=dry&mu=0.155&xi=2000&slab=2.6&t=11.5&still=1&cam=yaw,pitch,dist`. */
export function stateFromHash(hash) {
  const clean = (hash || "").replace(/^#/, "");
  const params = new URLSearchParams(clean);
  const rawPreset = params.get("preset") || params.get("scene") || "dry";
  const preset = VALID_PRESETS.includes(rawPreset) ? rawPreset : "dry";
  const info = PRESET_INFO[preset];
  const mu = parseNum(params.get("mu"), info.defaultMu, 0.08, 0.70);
  const xi = parseNum(params.get("xi"), info.defaultXi, 150, 3500);
  const slab = parseNum(params.get("slab"), info.defaultSlab, 0.8, 5.0);
  const t = parseNum(params.get("t"), info.defaultWarmup, 0.0, 40.0);
  const entParam = params.get("entrainment");
  const entrainment = entParam === null ? info.defaultEntrainment : entParam !== "0" && entParam !== "false";
  const still = params.get("still") === "1" || params.get("play") === "0";
  const rawClick = params.get("click");
  const clickMode = rawClick === "berm" || rawClick === "slab" ? rawClick : info.defaultClickMode;
  const cam = parseCam(params.get("cam"));
  return { preset, mu, xi, slab, t, entrainment, still, clickMode, cam };
}

/** Serializes interactive state back into a compact URL hash. */
export function hashFromState(state) {
  const parts = [`preset=${state.preset}`];
  const info = PRESET_INFO[state.preset] || PRESET_INFO.dry;
  if (Math.abs(state.mu - info.defaultMu) > 0.005) parts.push(`mu=${state.mu.toFixed(3)}`);
  if (Math.abs(state.xi - info.defaultXi) > 20) parts.push(`xi=${Math.round(state.xi)}`);
  if (Math.abs(state.slab - info.defaultSlab) > 0.05) parts.push(`slab=${state.slab.toFixed(1)}`);
  if (state.entrainment !== info.defaultEntrainment) parts.push(`entrainment=${state.entrainment ? 1 : 0}`);
  if (state.still) parts.push("still=1");
  return `#${parts.join("&")}`;
}
