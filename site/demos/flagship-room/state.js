// state.js — URL hash/query state parsing and pure readout formatting for the
// Flagship Period Room demo.

import { formatLuminance } from "../../js/exposure-format.js";

export { formatLuminance };

export const PRESET_LABELS = Object.freeze({
  noon: "Noon daylight",
  golden: "Golden hour",
  lamplight: "Evening lamplight",
  moonlight: "Moonlight (lamps off)",
});

export const VALID_PRESETS = new Set(Object.keys(PRESET_LABELS));
export const VALID_MODES = new Set(["room", "seeds", "open", "studio", "reflections"]);
export const MODE_LABELS = Object.freeze({
  room: "Period room",
  seeds: "3-seed chair",
  open: "Open parts",
  studio: "3-seed easel & box",
  reflections: "Brass & chrome reflections",
});
export const DEFAULT_SEED = 101;
export const DEFAULT_AGE_YEARS = 40;
export const DEFAULT_USE_LEVEL = 0.5;

export const WALK_KEYS = new Set([
  "KeyW",
  "KeyA",
  "KeyS",
  "KeyD",
  "ArrowUp",
  "ArrowDown",
  "ArrowLeft",
  "ArrowRight",
]);

/** Parses lighting preset, showcase mode, variation seed, time offset and optional adaptation transition from URL hash/search. */
export function stateFromHash(hash, search = "") {
  const merged = new URLSearchParams((search || "").replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams((hash || "").replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const presetRaw = merged.get("preset") || "noon";
  const toRaw = merged.get("to") || "";
  const modeRaw = merged.get("view") || merged.get("mode") || "room";
  const seedRaw = Number(merged.get("seed"));
  const tRaw = Number(merged.get("t"));
  const adaptRaw = Number(merged.get("adapt"));
  const compare = merged.has("compare") && merged.get("compare") !== "0";
  const airRaw = merged.get("air");
  const air = airRaw !== "0" && airRaw !== "false" && airRaw !== "off";
  const baked = merged.has("baked") && merged.get("baked") !== "0";
  const lampOnly = merged.has("lampOnly") && merged.get("lampOnly") !== "0";
  const lampRaw = merged.get("lamp");
  const lampNum = lampRaw != null && lampRaw !== "" ? Number(lampRaw) : 1;
  const lamp = Number.isFinite(lampNum) ? Math.max(0, Math.min(1, lampNum)) : 1;
  const carryRaw = merged.get("carry");
  const carryNum = carryRaw != null && carryRaw !== "" ? Number(carryRaw) : 0;
  const carry = Number.isFinite(carryNum) ? Math.max(0, Math.min(1, carryNum)) : 0;
  const wearOff = merged.get("wear") === "0" || merged.get("wear") === "false";
  const ageRaw = merged.get("age");
  const ageNum = ageRaw != null && ageRaw !== "" ? Number(ageRaw) : (wearOff ? 0 : DEFAULT_AGE_YEARS);
  const age = Number.isFinite(ageNum) ? Math.max(0, Math.min(100, Math.round(ageNum))) : DEFAULT_AGE_YEARS;
  const useRaw = merged.get("use");
  const useNum = useRaw != null && useRaw !== "" ? Number(useRaw) : (wearOff ? 0 : DEFAULT_USE_LEVEL);
  const use = Number.isFinite(useNum) ? Math.max(0, Math.min(1, useNum)) : DEFAULT_USE_LEVEL;
  return {
    preset: VALID_PRESETS.has(presetRaw) ? presetRaw : "noon",
    to: VALID_PRESETS.has(toRaw) ? toRaw : null,
    mode: VALID_MODES.has(modeRaw) ? modeRaw : "room",
    seed: Number.isFinite(seedRaw) && seedRaw >= 1 ? Math.round(seedRaw) : DEFAULT_SEED,
    t: Number.isFinite(tRaw) && tRaw > 0 ? Math.min(tRaw, 10) : 0,
    adapt: Number.isFinite(adaptRaw) && adaptRaw >= 0 ? Math.min(adaptRaw, 600) : 0,
    compare,
    air,
    baked,
    lampOnly,
    lamp,
    carry,
    age,
    use,
  };
}

/** Encodes non-default flagship demo state back into a shareable URL hash. */
export function hashFromState(state) {
  const params = new URLSearchParams();
  if (state.preset && state.preset !== "noon") params.set("preset", state.preset);
  if (state.mode && state.mode !== "room") params.set("view", state.mode);
  if (state.seed != null && state.seed !== DEFAULT_SEED) params.set("seed", String(state.seed));
  if (state.baked) params.set("baked", "1");
  if (state.lampOnly) params.set("lampOnly", "1");
  if (state.lamp != null && Math.abs(state.lamp - 1) > 1e-3) params.set("lamp", state.lamp.toFixed(2));
  if (state.carry != null && state.carry > 1e-3) params.set("carry", state.carry.toFixed(2));
  if (state.age != null && Math.abs(state.age - DEFAULT_AGE_YEARS) >= 0.5) {
    params.set("age", String(Math.round(state.age)));
  }
  if (state.use != null && Math.abs(state.use - DEFAULT_USE_LEVEL) > 1e-2) {
    params.set("use", state.use.toFixed(2));
  }
  if (state.compare) params.set("compare", "1");
  if (state.air === false) params.set("air", "0");
  const str = params.toString();
  return str ? `#${str}` : "";
}

/** Parses optional camera walk/look offsets (`fwd`, `str`, `yaw`, `pitch` in metres/degrees) from URL hash/search. */
export function cameraPoseFromHash(hash, search = "") {
  const merged = new URLSearchParams((search || "").replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams((hash || "").replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const num = (key, limit) => {
    const raw = merged.get(key);
    if (raw == null || raw === "") return 0;
    const v = Number(raw);
    return Number.isFinite(v) ? Math.max(-limit, Math.min(limit, v)) : 0;
  };
  return {
    fwd: num("fwd", 6),
    str: num("str", 6),
    yaw: num("yaw", 180),
    pitch: num("pitch", 75),
  };
}

export const QUALITY_RUNG_LABELS = Object.freeze({
  full: "Full (RT GI)",
  "gi-scale": "GI scale 50%",
  "gi-samples": "GI samples 50%",
  "render-scale": "Render scale",
  shadows: "Shadows 1024px",
  "probe-gi": "Probe GI",
});

export const LOAD_STAGE_LABELS = Object.freeze({
  downloading: "Downloading engine…",
  building: "Building room…",
  compiling: "Compiling shaders…",
  "first-frame": "First frame…",
  "settling-gi": "Settling GI…",
  ready: "Ready",
});

/** Formats a human-readable load-stage status line for `#load-status`. */
export function formatLoadStage(stage, detail = null) {
  if (stage === "settling-gi" && detail && Number.isFinite(detail.completed) && Number.isFinite(detail.total)) {
    return `Settling GI (${detail.completed}/${detail.total})…`;
  }
  return LOAD_STAGE_LABELS[stage] ?? String(stage || "");
}

/** Formats the active adaptive quality-ladder rung for the HUD readout. */
export function formatQualityRung(r) {
  const rung = r?.qualityRung ?? "full";
  const base = QUALITY_RUNG_LABELS[rung] || rung;
  if (rung === "render-scale" && Number.isFinite(r?.renderScale)) {
    return `${base} (${Math.round(r.renderScale * 100)}%)`;
  }
  return base;
}

/** Formats the active indirect-lighting path label for `#r-indirect`. */
export function indirectLightLabel(state, exec = null, readouts = null) {
  if (state?.baked) return "Baked lightmaps";
  if (readouts?.useProbeGi) return "Live probes (governor)";
  return exec?.isRtGiFrameActive?.() ? "WebGPU ReSTIR GI" : "Live probes";
}

/** Converts live flagship readouts and frame time into display strings keyed by element id. */
export function formatReadouts(r, frameMs = 0) {
  return {
    "r-preset": PRESET_LABELS[r.preset] || r.preset,
    "r-mode": MODE_LABELS[r.mode] || "Period room",
    "r-props": String(r.propCount),
    "r-tris": r.triangleCount.toLocaleString("en-US"),
    "r-ev": `EV ${r.ev100.toFixed(1)}`,
    "r-adapt": formatLuminance(r.adaptationLuminance),
    "r-quality": formatQualityRung(r),
    "r-scale": `${Math.round(r.renderScale * 100)}%`,
    "r-frame": frameMs > 0 ? `${frameMs.toFixed(1)} ms` : "–",
    "r-seed": String(r.seed),
  };
}

/** Computes `(forward, strafe)` movement intent in `[-1, 1]` from currently pressed key codes. */
export function walkAxes(keys) {
  const has = (code) => (typeof keys.has === "function" ? keys.has(code) : keys.includes(code));
  const fwd = (has("KeyW") || has("ArrowUp") ? 1 : 0) - (has("KeyS") || has("ArrowDown") ? 1 : 0);
  const str = (has("KeyD") || has("ArrowRight") ? 1 : 0) - (has("KeyA") || has("ArrowLeft") ? 1 : 0);
  return [fwd, str];
}

/** Parses an optional `#scale=<0.5..1.0>` temporal-upscaler override (`null` when unset). */
export function renderScaleFromHash(hash, search = "") {
  const merged = new URLSearchParams((search || "").replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams((hash || "").replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const raw = merged.get("scale");
  if (raw == null || raw === "" || raw === "auto") return null;
  const n = Number(raw);
  return Number.isFinite(n) ? Math.max(0.5, Math.min(1, n)) : null;
}

function parseReplayPair(raw) {
  if (!raw || typeof raw !== "string") return null;
  const parts = raw.split(",").map((s) => Number(s.trim()));
  if (parts.length !== 2 || !Number.isFinite(parts[0]) || !Number.isFinite(parts[1])) return null;
  const ms = Math.max(1, Math.min(500, parts[0]));
  const frames = Math.max(0, Math.min(120, Math.round(parts[1])));
  return frames > 0 ? { ms, frames } : null;
}

/**
 * Parses optional deterministic quality-governor replay parameters
 * (`#govWalk=<ms>,<frames>&govCalm=<ms>,<frames>&govStill=<ms>,<frames>`) used by scenarios to
 * reproduce walking transitions, overload, calm climbing, and still-camera recovery.
 */
export function governorReplayFromHash(hash, search = "") {
  const merged = new URLSearchParams((search || "").replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams((hash || "").replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const walk = parseReplayPair(merged.get("govWalk"));
  const calm = parseReplayPair(merged.get("govCalm"));
  const still = parseReplayPair(merged.get("govStill"));
  if (!walk && !calm && !still) return null;
  return calm ? { walk, calm, still } : { walk, still };
}

/**
 * Parses optional deterministic in-motion TAA replay parameters
 * (`#motionFrames=N&motionFwd=F&motionStr=S&motionYaw=Deg&motionDt=Sec`)
 * so scenarios can capture real mid-walk or fast-turn frames with live TAA history.
 */
export function motionReplayFromHash(hash, search = "") {
  const merged = new URLSearchParams((search || "").replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams((hash || "").replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const framesRaw = merged.get("motionFrames");
  if (framesRaw == null || framesRaw === "") return null;
  const frames = Math.round(Number(framesRaw));
  if (!Number.isFinite(frames) || frames <= 0) return null;
  const clampNum = (key, fallback, lo, hi) => {
    const raw = merged.get(key);
    if (raw == null || raw === "") return fallback;
    const n = Number(raw);
    return Number.isFinite(n) ? Math.max(lo, Math.min(hi, n)) : fallback;
  };
  return {
    frames: Math.min(30, frames),
    fwd: clampNum("motionFwd", 0, -1, 1),
    str: clampNum("motionStr", 0, -1, 1),
    yawDeg: clampNum("motionYaw", 0, -30, 30),
    dt: clampNum("motionDt", 1 / 60, 0.005, 0.05),
  };
}

/** Formats the lived-in Age slider value (`0..=100` years) for the HUD label. Pure. */
export function formatWearAgeLabel(ageYears) {
  const n = Number(ageYears);
  const ageYrs = Number.isFinite(n) ? Math.max(0, Math.min(100, Math.round(n))) : 40;
  return ageYrs === 0 ? "New" : ageYrs === 1 ? "1 yr" : `${ageYrs} yrs`;
}

/** Formats the lived-in Use slider value (`0..=1`) for the HUD label. Pure. */
export function formatWearUseLabel(useLevel) {
  const n = Number(useLevel);
  const clamped = Number.isFinite(n) ? Math.max(0, Math.min(1, n)) : 0.5;
  const label = clamped <= 0.15 ? "Shut up" : clamped >= 0.85 ? "Family home" : "Lived in";
  return `${label} (${clamped.toFixed(2)})`;
}
