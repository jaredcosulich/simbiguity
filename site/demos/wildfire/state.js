import { copyForPreset } from "./copy.js";

const VALID_PRESETS = new Set([
  "landscape",
  "flat-grass",
  "wind-ellipse",
  "hillside",
  "firebreak-hold",
  "firebreak-breach",
]);

function parseFinite(raw, fallback) {
  if (raw === null || raw === undefined || raw === "") return fallback;
  const n = Number(raw);
  return Number.isFinite(n) ? n : fallback;
}

/** Parses URL hash parameters into a normalized demo state object. */
export function stateFromHash(hash) {
  const clean = (hash || "").replace(/^#/, "");
  const params = new URLSearchParams(clean);
  const rawPreset = params.get("preset") || "landscape";
  const preset = VALID_PRESETS.has(rawPreset) ? rawPreset : "landscape";
  const defaults = copyForPreset(preset).defaults;

  const windSpeed = Math.max(0, Math.min(25, parseFinite(params.get("windSpeed"), defaults.windSpeed)));
  const windDir = ((parseFinite(params.get("windDir"), defaults.windDir) % 360) + 360) % 360;
  const moisture = Math.max(0.01, Math.min(0.4, parseFinite(params.get("moisture"), defaults.moisture)));
  const fuel = Math.max(0, Math.round(parseFinite(params.get("fuel"), defaults.fuel)));
  const t = Math.max(0, parseFinite(params.get("t"), defaults.t));
  const playParam = params.get("play");
  const play = playParam === null ? (params.has("t") ? false : defaults.play) : playParam !== "0" && playParam !== "false";
  const showWind = params.get("wind") !== "0";

  return { preset, windSpeed, windDir, moisture, fuel, t, play, showWind };
}

/** Serializes demo state into a compact shareable URL hash. */
export function hashFromState(state) {
  const params = new URLSearchParams();
  params.set("preset", state.preset);
  params.set("windSpeed", String(Number(state.windSpeed.toFixed(1))));
  params.set("windDir", String(Math.round(state.windDir)));
  params.set("moisture", String(Number(state.moisture.toFixed(3))));
  if (state.fuel > 0) params.set("fuel", String(state.fuel));
  if (state.t > 0) params.set("t", String(Math.round(state.t)));
  if (!state.play) params.set("play", "0");
  if (!state.showWind) params.set("wind", "0");
  return `#${params.toString()}`;
}
