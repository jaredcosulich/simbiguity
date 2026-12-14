// state.js — URL hash state parsing and defaults for the Forest Succession demo.

export const PRESET_DEFAULTS = Object.freeze({
  succession: Object.freeze({
    preset: "succession",
    year: 300,
    maxYear: 500,
    seed: 42,
    view: "iso",
    title: "Bare clearing to beech climax — 500 years of light competition",
    blurb:
      "Fast, wind-dispersed birch and pine flood the sunlit clearing in decade one. Their canopy dims the floor enough to halt pioneer recruitment while shade-tolerant beech and maple grow up beneath them and take over basal area for centuries.",
  }),
  "storm-gap": Object.freeze({
    preset: "storm-gap",
    year: 236,
    maxYear: 500,
    seed: 42,
    view: "iso",
    title: "Storm windthrow gap & pioneer recovery inside an old-growth stand",
    blurb:
      "At year 220 a storm fells a 29 m patch of mature beech in the stand centre. Sunlight floods the gap floor (Beer–Lambert I/I₀ jumps above 70%), sparking a local thicket of pioneer birch before shade-tolerant crowns close overhead again.",
  }),
  plantation: Object.freeze({
    preset: "plantation",
    year: 90,
    maxYear: 160,
    seed: 42,
    view: "iso",
    title: "Overcrowded plantation — self-thinning along Yoda's −3/2 rule",
    blurb:
      "900 Scots pine seedlings planted on 40 × 40 m with recruitment turned off. Once crowns touch, taller trees shade slightly shorter neighbours; suppressed stems die so surviving stand density scales with mean tree mass as M ∝ N^(−3/2).",
  }),
});

export const VALID_PRESETS = Object.freeze(["succession", "storm-gap", "plantation"]);
export const VALID_VIEWS = Object.freeze(["iso", "top"]);

/** Parses `location.hash` into a normalized forest demo state object. */
export function stateFromHash(hash) {
  const raw = String(hash || "").replace(/^#/, "");
  const params = new URLSearchParams(raw);
  const reqPreset = params.get("preset");
  const preset = VALID_PRESETS.includes(reqPreset) ? reqPreset : "succession";
  const def = PRESET_DEFAULTS[preset];

  const rawYear = params.get("year");
  const parsedYear = rawYear !== null ? Number(rawYear) : Number.NaN;
  const year = Number.isFinite(parsedYear)
    ? Math.max(0, Math.min(500, Math.round(parsedYear)))
    : def.year;

  const rawSeed = params.get("seed");
  const parsedSeed = rawSeed !== null ? Number(rawSeed) : Number.NaN;
  const seed = Number.isFinite(parsedSeed) && parsedSeed >= 0
    ? Math.floor(parsedSeed) >>> 0
    : def.seed;

  const reqView = params.get("view");
  const view = VALID_VIEWS.includes(reqView) ? reqView : def.view;

  return { preset, year, seed, view };
}

/** Serializes normalized demo state back to a URL hash string. */
export function hashFromState(state) {
  const p = new URLSearchParams();
  p.set("preset", state.preset);
  p.set("year", String(Math.round(state.year)));
  if (state.view && state.view !== "iso") p.set("view", state.view);
  if (state.seed !== 42) p.set("seed", String(state.seed));
  return `#${p.toString()}`;
}
