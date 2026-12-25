// device-tier.js — Device quality tier presets, URL override parsing,
// hardware capability signal reading, versioned localStorage caching, and
// Rust classifier bridge for walkable 3D demos (Flagship Room, Walk, House).
//
// JavaScript only measures signals and caches the result; the Rust
// `simbiguity_render::device_tier::classify` function (exposed as
// `render_tier_classify`) makes the classification decision.

import { buildProbeCommands, buildProbeCubeMesh, median, runDefaultGpuProbe } from "./device-tier-probe.js";
import {
  DEVICE_TIER_LABELS,
  DEVICE_TIER_STORAGE_KEY,
  bindRecheckTierButton,
  clearStoredDeviceTier,
  effectiveDprForTier,
  exposeDeviceTier,
  formatTierReadout,
  shouldShowTouchControls,
} from "./device-tier-ui.js";
import { describeRendererBackend, isSoftwareExecutor } from "./renderer-select.js";

export {
  DEVICE_TIER_LABELS,
  DEVICE_TIER_STORAGE_KEY,
  bindRecheckTierButton,
  buildProbeCommands,
  buildProbeCubeMesh,
  clearStoredDeviceTier,
  effectiveDprForTier,
  exposeDeviceTier,
  formatTierReadout,
  median,
  runDefaultGpuProbe,
  shouldShowTouchControls,
};

/** Ordered device quality tier slugs matching `DeviceTier::code` (`0..=2`). */
export const DEVICE_TIERS = Object.freeze(["phone", "laptop", "desktop"]);

/** Stable integer codes matching `simbiguity_render::DeviceTier`. */
export const DEVICE_TIER_CODES = Object.freeze({
  phone: 0,
  laptop: 1,
  desktop: 2,
});

/** Fixed per-tier render budgets matching `simbiguity_render::device_tier::settings`. */
export const TIER_SETTINGS = Object.freeze({
  desktop: Object.freeze({
    tier: "desktop",
    code: 2,
    maxScale: 1.0,
    minScale: 0.5,
    shadowCascadeSize: 2048,
    maxTextureMip: 1024,
    dprCap: null,
    ladderCeiling: 0,
  }),
  laptop: Object.freeze({
    tier: "laptop",
    code: 1,
    maxScale: 0.85,
    minScale: 0.5,
    shadowCascadeSize: 2048,
    maxTextureMip: 1024,
    dprCap: 2.0,
    ladderCeiling: 1,
  }),
  phone: Object.freeze({
    tier: "phone",
    code: 0,
    maxScale: 0.75,
    minScale: 0.5,
    shadowCascadeSize: 1024,
    maxTextureMip: 512,
    dprCap: 1.5,
    ladderCeiling: 5,
  }),
});

/** Thresholds mirroring `crates/simbiguity-render/src/device_tier.rs` for callers without render-wasm. */
const PROBE_DESKTOP_MAX_MS = 4.0;
const PROBE_LAPTOP_MAX_MS = 14.0;
const MIN_DESKTOP_TEXTURE_DIM = 8192;
const COARSE_SMALL_SCREEN_PIXELS = 2_500_000;

/** Returns the frozen settings table entry for `tier` (slug or code). */
export function tierSettingsFor(tier) {
  if (typeof tier === "number") {
    const slug = DEVICE_TIERS[Math.round(tier)] ?? "laptop";
    return TIER_SETTINGS[slug];
  }
  const key = String(tier || "").trim().toLowerCase();
  return TIER_SETTINGS[key] ?? TIER_SETTINGS.laptop;
}

function readLocationPart(kind) {
  try {
    if (typeof globalThis.location === "object" && globalThis.location) {
      return String(globalThis.location[kind] ?? "");
    }
  } catch {
    // Ignore restricted location access.
  }
  return "";
}

/**
 * Parses an explicit `?tier=phone|laptop|desktop` (or `#tier=`) override.
 * Returns `null` when absent or invalid.
 */
export function parseTierOverride(search = undefined, hash = undefined) {
  const s = search !== undefined ? String(search || "") : readLocationPart("search");
  const h = hash !== undefined ? String(hash || "") : readLocationPart("hash");
  const searchParams = new URLSearchParams(s.replace(/^\?/, ""));
  const hashParams = new URLSearchParams(h.replace(/^#/, ""));
  const raw = (searchParams.get("tier") ?? hashParams.get("tier") ?? "").trim().toLowerCase();
  return Object.prototype.hasOwnProperty.call(DEVICE_TIER_CODES, raw) ? raw : null;
}

/**
 * Parses a deterministic `#tierProbeMs=<ms>` (or `?tierProbeMs=`) injection
 * for reproducible scenario captures. Returns `null` when absent or non-finite.
 */
export function parseInjectedProbeMs(hash = undefined, search = undefined) {
  const s = search !== undefined ? String(search || "") : readLocationPart("search");
  const h = hash !== undefined ? String(hash || "") : readLocationPart("hash");
  const merged = new URLSearchParams(s.replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams(h.replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const raw = merged.get("tierProbeMs");
  if (raw == null || raw === "") return null;
  const n = Number(raw);
  return Number.isFinite(n) ? n : null;
}

/** Reads hardware capability signals from `exec` and the browser environment. */
export function readDeviceSignals(exec, { win = globalThis.window, screen = globalThis.screen } = {}) {
  const desc = describeRendererBackend(exec);
  let maxTextureDimension2D = 8192;
  if (exec?.backend === "webgpu") {
    const lim = exec.adapter?.limits?.maxTextureDimension2D ?? exec.device?.limits?.maxTextureDimension2D;
    if (typeof lim === "number" && Number.isFinite(lim) && lim > 0) {
      maxTextureDimension2D = Math.round(lim);
    }
  } else if (exec?.gl && typeof exec.gl.getParameter === "function") {
    const lim = exec.gl.getParameter(exec.gl.MAX_TEXTURE_SIZE);
    if (typeof lim === "number" && Number.isFinite(lim) && lim > 0) {
      maxTextureDimension2D = Math.round(lim);
    }
  }
  const coarsePointer = Boolean(win?.matchMedia?.("(pointer: coarse)")?.matches);
  const dpr = Number(win?.devicePixelRatio) > 0 ? Number(win.devicePixelRatio) : 1;
  const w = Number(win?.innerWidth) > 0
    ? Number(win.innerWidth)
    : (Number(screen?.width) > 0 ? Number(screen.width) : 1280);
  const h = Number(win?.innerHeight) > 0
    ? Number(win.innerHeight)
    : (Number(screen?.height) > 0 ? Number(screen.height) : 800);
  const physicalPixels = Math.min(0xffffffff, Math.max(1, Math.round(w * dpr * h * dpr)));
  return {
    software: Boolean(desc.software || isSoftwareExecutor(exec)),
    adapterKey: desc.detail || desc.label || "unknown",
    maxTextureDimension2D,
    coarsePointer,
    physicalPixels,
  };
}

function classifyFallback(probeMs, signals) {
  if (signals.software || signals.maxTextureDimension2D < MIN_DESKTOP_TEXTURE_DIM) return 0;
  let code = 1;
  if (!Number.isFinite(probeMs) || probeMs <= 0) code = 1;
  else if (probeMs <= PROBE_DESKTOP_MAX_MS) code = 2;
  else if (probeMs <= PROBE_LAPTOP_MAX_MS) code = 1;
  else code = 0;
  if (signals.coarsePointer && signals.physicalPixels < COARSE_SMALL_SCREEN_PIXELS && code === 2) {
    return 1;
  }
  return code;
}

async function classifySignals(probeMs, signals, wasm, classifyFn) {
  const sw = signals.software ? 1 : 0;
  const coarse = signals.coarsePointer ? 1 : 0;
  if (typeof classifyFn === "function") {
    const code = await classifyFn(probeMs, sw, signals.maxTextureDimension2D, coarse, signals.physicalPixels);
    return DEVICE_TIERS[Math.round(code)] ?? "laptop";
  }
  const fn =
    wasm?.render_tier_classify
    ?? wasm?.bridge?.exports?.render_tier_classify
    ?? (typeof wasm?.tierClassify === "function" ? wasm.tierClassify : null);
  if (typeof fn === "function") {
    const code = fn(probeMs, sw, signals.maxTextureDimension2D, coarse, signals.physicalPixels);
    return DEVICE_TIERS[Math.round(code)] ?? "laptop";
  }
  const code = classifyFallback(probeMs, signals);
  return DEVICE_TIERS[code] ?? "laptop";
}

/** Reads a cached tier record from `storage` if its `adapterKey` matches. */
export function readStoredDeviceTier(storage, adapterKey) {
  if (!storage || typeof storage.getItem !== "function") return null;
  try {
    const raw = storage.getItem(DEVICE_TIER_STORAGE_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return null;
    const tier = String(parsed.tier || "").toLowerCase();
    if (!Object.prototype.hasOwnProperty.call(DEVICE_TIER_CODES, tier)) return null;
    if (String(parsed.adapterKey || "") !== String(adapterKey || "")) return null;
    const probeMs = typeof parsed.probeMs === "number" && Number.isFinite(parsed.probeMs)
      ? parsed.probeMs
      : null;
    return { tier, probeMs, adapterKey: parsed.adapterKey };
  } catch {
    return null;
  }
}

/** Writes `{ tier, probeMs, adapterKey }` to `storage` (best-effort). */
export function writeStoredDeviceTier(storage, { tier, probeMs, adapterKey }) {
  if (!storage || typeof storage.setItem !== "function") return false;
  try {
    storage.setItem(
      DEVICE_TIER_STORAGE_KEY,
      JSON.stringify({
        tier,
        probeMs: Number.isFinite(probeMs) ? Number(probeMs.toFixed(2)) : null,
        adapterKey,
      }),
    );
    return true;
  } catch {
    return false;
  }
}

/**
 * Resolves the active device quality tier in deterministic precedence order:
 * 1. `?tier=<phone|laptop|desktop>` override (skips probe & storage)
 * 2. `#tierProbeMs=<ms>` injected probe timing (classified through Rust)
 * 3. Cached record in `simbiguity.deviceTier.v1` whose `adapterKey` matches
 * 4. One-time fixed 512×512 GPU probe (`runProbe(exec)`), classified & cached
 */
export async function resolveDeviceTier({
  exec = null,
  wasm = null,
  classifyFn = null,
  storage = undefined,
  search = undefined,
  hash = undefined,
  runProbe = runDefaultGpuProbe,
  now = () => performance.now(),
  doc = globalThis.document,
  win = globalThis.window,
  screen = globalThis.screen,
} = {}) {
  let store = storage;
  if (store === undefined) {
    try {
      store = globalThis.localStorage ?? null;
    } catch {
      store = null;
    }
  }
  const signals = readDeviceSignals(exec, { win, screen });

  const finalize = (tier, probeMs, source) => {
    const settings = tierSettingsFor(tier);
    const result = {
      tier: settings.tier,
      code: settings.code,
      probeMs: Number.isFinite(probeMs) ? probeMs : null,
      source,
      adapterKey: signals.adapterKey,
      settings,
    };
    if (doc) exposeDeviceTier(doc, result);
    return result;
  };

  // 1. Explicit URL override (?tier=phone|laptop|desktop)
  const override = parseTierOverride(search, hash);
  if (override) {
    return finalize(override, null, "override");
  }

  // 2. Deterministic injected probe timing (#tierProbeMs=<ms>)
  const injectedMs = parseInjectedProbeMs(hash, search);
  if (injectedMs !== null) {
    // Allow deterministic `#tierProbeMs=` scenarios to test Laptop/Desktop even on software CI browsers.
    const evalSignals = { ...signals, software: false };
    const tier = await classifySignals(injectedMs, evalSignals, wasm, classifyFn);
    return finalize(tier, injectedMs, "injected");
  }

  // 3. Cached record matching the active adapter
  const cached = readStoredDeviceTier(store, signals.adapterKey);
  if (cached) {
    return finalize(cached.tier, cached.probeMs, "stored");
  }

  // 4. First-visit GPU probe (or hard-signal short-circuit)
  const probeMs = await Promise.resolve(runProbe(exec, { now }));
  const tier = await classifySignals(probeMs, signals, wasm, classifyFn);
  writeStoredDeviceTier(store, { tier, probeMs, adapterKey: signals.adapterKey });
  return finalize(tier, probeMs, "probed");
}
