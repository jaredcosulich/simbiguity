// Pure state, presets and URL-hash parsing for the open sea and lakes demo.

/** Named ocean and lake presets covering calm sunset, storm gale, backlit crests, and coastal shore. */
export const PRESETS = Object.freeze({
  buoy: Object.freeze({
    preset: "buoy",
    label: "Sunset buoy",
    wind: 9.0,
    depth: 80,
    fetch: 250000,
    hour: 18.85,
    yaw: 1.18,
    pitch: 0.14,
    dist: 12.5,
    targetY: 1.0,
    weatherWind: false,
    shoreSlope: 0.0,
    shoreZ: -12.0,
  }),
  "sunset-calm": Object.freeze({
    preset: "sunset-calm",
    label: "Calm sunset",
    wind: 2.8,
    depth: 100,
    fetch: 300000,
    hour: 19.05,
    yaw: 1.35,
    pitch: 0.09,
    dist: 20.0,
    targetY: 0.8,
    weatherWind: false,
    shoreSlope: 0.0,
    shoreZ: -12.0,
  }),
  dawn: Object.freeze({
    preset: "dawn",
    label: "Calm dawn",
    wind: 3.2,
    depth: 100,
    fetch: 300000,
    hour: 5.35,
    yaw: -1.15,
    pitch: 0.15,
    dist: 18.0,
    targetY: 0.8,
    weatherWind: false,
    shoreSlope: 0.0,
    shoreZ: -12.0,
  }),
  gale: Object.freeze({
    preset: "gale",
    label: "Force-7 gale",
    wind: 15.8,
    depth: 100,
    fetch: 300000,
    hour: 14.5,
    yaw: 0.55,
    pitch: 0.22,
    dist: 18.5,
    targetY: 1.1,
    weatherWind: false,
    shoreSlope: 0.0,
    shoreZ: -12.0,
  }),
  crests: Object.freeze({
    preset: "crests",
    label: "Backlit crests",
    wind: 13.0,
    depth: 90,
    fetch: 280000,
    hour: 18.86,
    yaw: 1.38,
    pitch: 0.11,
    dist: 14.0,
    targetY: 1.0,
    weatherWind: false,
    shoreSlope: 0.0,
    shoreZ: -12.0,
  }),
  shore: Object.freeze({
    preset: "shore",
    label: "Turquoise shore",
    wind: 5.2,
    depth: 2.0,
    fetch: 15000,
    hour: 10.4,
    yaw: 0.85,
    pitch: 0.20,
    dist: 20.5,
    targetY: 0.5,
    weatherWind: false,
    shoreSlope: 0.068,
    shoreZ: -9.5,
  }),
  lake: Object.freeze({
    preset: "lake",
    label: "Shallow lake",
    wind: 7.0,
    depth: 2.0,
    fetch: 2500,
    hour: 11.5,
    yaw: 0.35,
    pitch: 0.32,
    dist: 15.5,
    targetY: 0.6,
    weatherWind: false,
    shoreSlope: 0.0,
    shoreZ: -12.0,
  }),
});

/** Beaufort wind scale descriptor for a 10 m wind speed in m/s. */
export function beaufortLabel(windMs) {
  if (windMs < 1.6) return "Force 1 (Light air)";
  if (windMs < 3.4) return "Force 2 (Light breeze)";
  if (windMs < 5.5) return "Force 3 (Gentle breeze)";
  if (windMs < 8.0) return "Force 4 (Moderate breeze)";
  if (windMs < 10.8) return "Force 5 (Fresh breeze)";
  if (windMs < 13.9) return "Force 6 (Strong breeze)";
  if (windMs < 17.2) return "Force 7 (Near gale)";
  return "Force 8 (Gale)";
}

/** Formats decimal solar hours as `HH:MM`. */
export function formatHour(hour) {
  const clamped = Math.max(0, Math.min(23.99, hour));
  const h = Math.floor(clamped);
  const m = Math.floor((clamped - h) * 60);
  return `${String(h).padStart(2, "0")}:${String(m).padStart(2, "0")}`;
}

function finiteOr(raw, fallback, min, max) {
  if (raw === null || raw === undefined || raw === "") return fallback;
  const n = Number(raw);
  if (!Number.isFinite(n)) return fallback;
  return Math.max(min, Math.min(max, n));
}

/**
 * Parses URL hash parameters (`#preset=gale&wind=16&depth=2&t=6.0`) into a
 * complete demo state object.
 */
export function stateFromHash(hash) {
  const params = new URLSearchParams((hash || "").replace(/^#/, ""));
  const presetKey = params.get("preset");
  const base = PRESETS[presetKey] ?? PRESETS.buoy;
  const fixedTimeRaw = params.get("t");
  const fixedTime = fixedTimeRaw !== null && Number.isFinite(Number(fixedTimeRaw))
    ? Math.max(0, Number(fixedTimeRaw))
    : null;
  const rawSim = (params.get("sim") || "").trim().toLowerCase();
  const simMode = rawSim === "gpu" || rawSim === "cpu" ? rawSim : "auto";
  const rawRes = Number.parseInt(params.get("res") || "", 10);
  const gpuRes = rawRes === 256 || rawRes === 512 || rawRes === 1024 ? rawRes : 1024;
  const compare = params.get("compare") === "1" || params.get("compare") === "true";
  return {
    preset: PRESETS[presetKey] ? presetKey : base.preset,
    wind: finiteOr(params.get("wind"), base.wind, 1.0, 20.0),
    depth: finiteOr(params.get("depth"), base.depth, 1.0, 150.0),
    fetch: finiteOr(params.get("fetch"), base.fetch, 500, 350000),
    hour: finiteOr(params.get("hour"), base.hour, 5.0, 19.5),
    yaw: finiteOr(params.get("yaw"), base.yaw, -6.2832, 6.2832),
    pitch: finiteOr(params.get("pitch"), base.pitch, 0.04, 1.3),
    dist: finiteOr(params.get("dist"), base.dist, 5.0, 80.0),
    targetY: finiteOr(params.get("ty"), base.targetY, -1.0, 10.0),
    weatherWind: params.get("weather") === "1" ? true : base.weatherWind,
    shoreSlope: finiteOr(params.get("shore"), base.shoreSlope ?? 0.0, 0.0, 0.4),
    shoreZ: finiteOr(params.get("shorez"), base.shoreZ ?? -12.0, -80.0, 40.0),
    fixedTime,
    noFloat: params.get("nofloat") === "1",
    simMode,
    gpuRes,
    compare,
  };
}
