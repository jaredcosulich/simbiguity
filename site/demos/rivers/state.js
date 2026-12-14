// URL hash parsing and serialization for the Rivers demo state.

import { SCENES, copyForScene } from "./copy.js";

export const OVERLAYS = Object.freeze(["depth", "froude"]);

function clampNumber(value, lo, hi, fallback) {
  const n = Number(value);
  if (!Number.isFinite(n)) return fallback;
  return Math.max(lo, Math.min(hi, n));
}

function parseBool(raw, fallback) {
  if (raw === undefined || raw === null || raw === "") return fallback;
  if (raw === "1" || raw === "true" || raw === "yes") return true;
  if (raw === "0" || raw === "false" || raw === "no") return false;
  return fallback;
}

/**
 * Parses `location.hash` (e.g. `#scene=dam-break&damBreak=1&overlay=froude`)
 * into a normalized RiversDemoState object.
 */
export function stateFromHash(hash = "") {
  const cleaned = String(hash).replace(/^#/, "");
  const params = new URLSearchParams(cleaned);

  const rawScene = params.get("scene");
  const scene = SCENES.includes(rawScene) ? rawScene : "valley";
  const defaults = copyForScene(scene).defaults;

  const rawOverlay = params.get("overlay");
  const overlay = OVERLAYS.includes(rawOverlay)
    ? rawOverlay
    : scene === "weir"
      ? "froude"
      : "depth";

  const manningN = params.has("manningN")
    ? clampNumber(params.get("manningN"), 0.0, 0.25, defaults.manningN)
    : defaults.manningN;
  const rain = params.has("rain")
    ? clampNumber(params.get("rain"), 0, 400, defaults.rain)
    : defaults.rain;
  const damBreak = parseBool(params.get("damBreak"), defaults.damBreak);
  const weirHeight = params.has("weirHeight")
    ? clampNumber(params.get("weirHeight"), 0, 2.0, defaults.weirHeight)
    : defaults.weirHeight;
  const arrows = parseBool(params.get("arrows"), true);
  const warm = params.has("warm")
    ? clampNumber(params.get("warm"), 0, 60, 0)
    : 0;

  return {
    scene,
    manningN,
    rain,
    damBreak,
    weirHeight,
    overlay,
    arrows,
    warm,
  };
}

/** Serializes a RiversDemoState into a compact canonical URL hash string. */
export function hashFromState(state) {
  const scene = SCENES.includes(state?.scene) ? state.scene : "valley";
  const defaults = copyForScene(scene).defaults;
  const params = new URLSearchParams();
  params.set("scene", scene);

  if (state.manningN !== undefined && Math.abs(state.manningN - defaults.manningN) > 1e-6) {
    params.set("manningN", String(Number(state.manningN.toFixed(3))));
  }
  if (state.rain !== undefined && Math.abs(state.rain - defaults.rain) > 1e-6) {
    params.set("rain", String(Math.round(state.rain)));
  }
  if (state.damBreak) {
    params.set("damBreak", "1");
  }
  if (state.weirHeight !== undefined && Math.abs(state.weirHeight - defaults.weirHeight) > 1e-6) {
    params.set("weirHeight", String(Number(state.weirHeight.toFixed(2))));
  }
  const defaultOverlay = scene === "weir" ? "froude" : "depth";
  if (state.overlay && state.overlay !== defaultOverlay && OVERLAYS.includes(state.overlay)) {
    params.set("overlay", state.overlay);
  }
  if (state.arrows === false) {
    params.set("arrows", "0");
  }
  if (state.warm && state.warm > 0) {
    params.set("warm", String(Number(state.warm.toFixed(1))));
  }
  return `#${params.toString()}`;
}
