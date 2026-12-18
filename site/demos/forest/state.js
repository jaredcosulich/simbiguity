// state.js — URL hash state parsing, seasonal presets, and camera viewpoints
// for the photoreal 3D Forest Succession demo.

export const PRESET_DEFAULTS = Object.freeze({
  succession: Object.freeze({
    preset: "succession",
    year: 300,
    maxYear: 500,
    seed: 42,
    doy: 185,
    tempC: 22,
    sunHour: 16.3,
    tool: "orbit",
    cam: "canopy",
    title: "Bare clearing to beech climax — 500 years of light competition",
    blurb:
      "Photoreal 3D stand, sun shafts through gaps, seasonal colour: fast pioneer birch and pine flood the clearing in decade one, then shade-tolerant beech and maple take over basal area for centuries while instanced canopies cast real Beer–Lambert shade and golden-hour light shafts.",
  }),
  "storm-gap": Object.freeze({
    preset: "storm-gap",
    year: 225,
    maxYear: 500,
    seed: 42,
    doy: 185,
    tempC: 21,
    sunHour: 16.5,
    tool: "orbit",
    cam: "canopy",
    title: "Storm windthrow gap & golden-hour shafts inside an old-growth stand",
    blurb:
      "At year 220 a storm fells a 29 m patch of mature beech in the stand centre. Mossy fallen logs lie in a sunlit gap where shafts of golden-hour light and dust motes reach the floor (I/I₀ jumps above 70%), sparking a local thicket of pioneer birch.",
  }),
  plantation: Object.freeze({
    preset: "plantation",
    year: 90,
    maxYear: 160,
    seed: 42,
    doy: 185,
    tempC: 22,
    sunHour: 16.0,
    tool: "orbit",
    cam: "canopy",
    title: "Overcrowded plantation — self-thinning along Yoda's −3/2 rule",
    blurb:
      "900 Scots pine seedlings planted on 40 × 40 m with recruitment turned off. Once crowns touch, taller trees shade slightly shorter neighbours; suppressed stems die so surviving stand density scales with mean tree mass as M ∝ N^(−3/2).",
  }),
});

export const SEASON_PRESETS = Object.freeze({
  spring: Object.freeze({ slug: "spring", label: "Spring", doy: 120, tempC: 14, sunHour: 15.6 }),
  summer: Object.freeze({ slug: "summer", label: "Summer", doy: 185, tempC: 22, sunHour: 16.3 }),
  autumn: Object.freeze({ slug: "autumn", label: "Autumn", doy: 288, tempC: 6, sunHour: 15.8 }),
  winter: Object.freeze({ slug: "winter", label: "Winter", doy: 350, tempC: 1, sunHour: 14.5 }),
});

export const CAMERA_PRESETS = Object.freeze({
  canopy: Object.freeze({ yaw: 0.66, pitch: 0.42, distance: 72.0, targetY: 14.0 }),
  floor: Object.freeze({ yaw: 0.48, pitch: 0.14, distance: 15.5, targetY: 2.2 }),
  backlit: Object.freeze({ yaw: 1.12, pitch: -0.22, distance: 10.5, targetY: 4.0 }),
  meadow: Object.freeze({ yaw: 0.72, pitch: 0.14, distance: 13.5, targetY: 1.4 }),
  hillside: Object.freeze({ yaw: 0.26, pitch: 0.34, distance: 84.0, targetY: 16.5 }),
  overview: Object.freeze({ yaw: 0.80, pitch: 0.72, distance: 92.0, targetY: 12.0 }),
});

export const VALID_PRESETS = Object.freeze(["succession", "storm-gap", "plantation"]);
export const VALID_TOOLS = Object.freeze(["orbit", "fell", "storm"]);
export const VALID_CAMS = Object.freeze(["canopy", "floor", "backlit", "meadow", "hillside", "overview"]);

/** Estimates seasonal air temperature (°C) from day of year for free slider scrubbing. */
export function temperatureForDoy(doy) {
  const rad = ((Number(doy) - 105) / 365) * Math.PI * 2;
  return Math.round((11.5 + 10.5 * Math.sin(rad)) * 10) / 10;
}

/** Returns the nearest named season key for `doy` (or `"custom"`). */
export function seasonSlugForDoy(doy) {
  const d = Number(doy) || 185;
  if (Math.abs(d - 120) <= 15) return "spring";
  if (Math.abs(d - 185) <= 25) return "summer";
  if (Math.abs(d - 288) <= 18) return "autumn";
  if (d >= 330 || d <= 60) return "winter";
  return "custom";
}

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

  const reqSeason = params.get("season");
  const seasonDef = reqSeason && SEASON_PRESETS[reqSeason] ? SEASON_PRESETS[reqSeason] : null;
  const rawDoy = params.get("doy");
  const parsedDoy = rawDoy !== null ? Number(rawDoy) : Number.NaN;
  const doy = Number.isFinite(parsedDoy)
    ? Math.max(1, Math.min(365, Math.round(parsedDoy)))
    : (seasonDef ? seasonDef.doy : def.doy);

  const rawTemp = params.get("temp");
  const parsedTemp = rawTemp !== null ? Number(rawTemp) : Number.NaN;
  const tempC = Number.isFinite(parsedTemp)
    ? Math.max(-20, Math.min(40, parsedTemp))
    : (seasonDef ? seasonDef.tempC : (Number.isFinite(parsedDoy) ? temperatureForDoy(doy) : def.tempC));

  const rawSun = params.get("sun");
  const parsedSun = rawSun !== null ? Number(rawSun) : Number.NaN;
  const sunHour = Number.isFinite(parsedSun)
    ? Math.max(6, Math.min(20, parsedSun))
    : (seasonDef ? seasonDef.sunHour : def.sunHour);

  const reqTool = params.get("tool");
  const tool = VALID_TOOLS.includes(reqTool) ? reqTool : def.tool;

  const reqCam = params.get("cam");
  const cam = VALID_CAMS.includes(reqCam) ? reqCam : def.cam;

  const rawHill = params.get("hillside");
  const hillside = rawHill === "1" || rawHill === "true" || (rawHill === null && cam === "hillside");

  return { preset, year, seed, doy, tempC, sunHour, tool, cam, hillside };
}

/** Serializes normalized demo state back to a URL hash string. */
export function hashFromState(state) {
  const p = new URLSearchParams();
  p.set("preset", state.preset);
  p.set("year", String(Math.round(state.year)));
  if (state.doy && state.doy !== 185) p.set("doy", String(Math.round(state.doy)));
  if (state.sunHour && Math.abs(state.sunHour - 16.3) > 0.05) p.set("sun", String(state.sunHour));
  if (state.cam && state.cam !== "canopy") p.set("cam", state.cam);
  if (state.hillside) p.set("hillside", "1");
  if (state.tool && state.tool !== "orbit") p.set("tool", state.tool);
  if (state.seed !== 42) p.set("seed", String(state.seed));
  return `#${p.toString()}`;
}
