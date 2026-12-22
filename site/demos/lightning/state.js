import { copyForScene } from "./copy.js";

const VALID_SCENES = new Set(["storm", "rod", "eta", "lichtenberg"]);

function parseBool(v, fallback) {
  if (v === "1" || v === "true") return true;
  if (v === "0" || v === "false") return false;
  return fallback;
}

function parseNum(v, fallback, min, max) {
  if (v === null || v === undefined || v === "") return fallback;
  const n = Number(v);
  if (!Number.isFinite(n)) return fallback;
  return Math.max(min, Math.min(max, n));
}

/** Builds a clean default `LightningDemoState` for `nextScene`. */
export function sceneDefaultsState(nextScene) {
  const scene = VALID_SCENES.has(nextScene) ? nextScene : "storm";
  const d = copyForScene(scene).defaults;
  return {
    scene,
    eta: d.eta,
    seed: d.seed,
    rodHeight: d.rodHeight,
    sphereRadius: d.sphereRadius,
    showSphere: d.showSphere,
    listenerDist: d.listenerDist,
    showField: d.showField,
    batch: 0,
    grow: false,
  };
}

/** Parses URL hash parameters into a validated `LightningDemoState`. */
export function stateFromHash(hash) {
  const raw = String(hash || "").replace(/^#/, "");
  const params = new URLSearchParams(raw);
  const sceneArg = params.get("scene");
  const scene = VALID_SCENES.has(sceneArg) ? sceneArg : "storm";
  const d = copyForScene(scene).defaults;

  return {
    scene,
    eta: parseNum(params.get("eta"), d.eta, 0, 4.0),
    seed: Math.round(parseNum(params.get("seed"), d.seed, 1, 999999)),
    rodHeight: parseNum(params.get("rodHeight"), d.rodHeight, 6, 30),
    sphereRadius: parseNum(params.get("sphereRadius"), d.sphereRadius, 20, 60),
    showSphere: parseBool(params.get("showSphere"), d.showSphere),
    listenerDist: parseNum(params.get("listenerDist"), d.listenerDist, 0, 5000),
    showField: parseBool(params.get("showField"), d.showField),
    batch: Math.round(parseNum(params.get("batch"), d.batch || 0, 0, 40)),
    grow: parseBool(params.get("grow"), false),
  };
}

/** Serialises `LightningDemoState` into a concise URL hash string. */
export function hashFromState(state) {
  const params = new URLSearchParams();
  params.set("scene", state.scene);
  params.set("eta", String(Number(state.eta.toFixed(1))));
  params.set("seed", String(Math.round(state.seed)));
  if (state.scene === "rod") {
    params.set("rodHeight", String(Math.round(state.rodHeight)));
    params.set("sphereRadius", String(Math.round(state.sphereRadius)));
    params.set("showSphere", state.showSphere ? "1" : "0");
  } else if (state.scene === "storm") {
    params.set("listenerDist", String(Math.round(state.listenerDist)));
    if (state.showSphere) params.set("showSphere", "1");
  }
  if (state.showField) params.set("showField", "1");
  return `#${params.toString()}`;
}
