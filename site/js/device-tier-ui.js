// device-tier-ui.js — HUD readout formatting, dataset publishing, DPR cap
// clamping, touch-overlay visibility, and "Re-check device" button wiring.

import { isSoftwareExecutor } from "./renderer-select.js";

/** Versioned localStorage key storing `{ tier, probeMs, adapterKey }`. */
export const DEVICE_TIER_STORAGE_KEY = "simbiguity.deviceTier.v1";

/** Human-readable HUD labels for each tier slug. */
export const DEVICE_TIER_LABELS = Object.freeze({
  phone: "Phone",
  laptop: "Laptop",
  desktop: "Desktop",
});

const TIER_DPR_CAPS = Object.freeze({
  desktop: null,
  laptop: 2.0,
  phone: 1.5,
});

/** Clears the cached tier record so the next visit re-runs the GPU probe. */
export function clearStoredDeviceTier(storage = globalThis.localStorage) {
  if (!storage || typeof storage.removeItem !== "function") return false;
  try {
    storage.removeItem(DEVICE_TIER_STORAGE_KEY);
    return true;
  } catch {
    return false;
  }
}

/** Formats the concise HUD line value for `#r-tier`. */
export function formatTierReadout(result) {
  const label = DEVICE_TIER_LABELS[result?.tier] ?? "Laptop";
  const source = result?.source;
  if (source === "override") return `${label} (override)`;
  if (source === "stored") return `${label} (stored)`;
  const ms = result?.probeMs;
  if (source === "injected") {
    return Number.isFinite(ms) ? `${label} (probe ${ms.toFixed(1)} ms)` : `${label} (probe)`;
  }
  return Number.isFinite(ms) ? `${label} (probed ${ms.toFixed(1)} ms)` : `${label} (probed)`;
}

/** Writes `doc.body.dataset.deviceTier` and `#r-tier` for HUD readouts and scenarios. */
export function exposeDeviceTier(doc, result, { elementId = "r-tier" } = {}) {
  const text = formatTierReadout(result);
  if (doc?.body?.dataset) {
    doc.body.dataset.deviceTier = result.tier;
    doc.body.dataset.deviceTierSource = result.source;
    if (Number.isFinite(result.probeMs)) {
      doc.body.dataset.deviceTierProbeMs = result.probeMs.toFixed(2);
    } else {
      delete doc.body.dataset.deviceTierProbeMs;
    }
  }
  if (elementId && typeof doc?.getElementById === "function") {
    const el = doc.getElementById(elementId);
    if (el) el.textContent = text;
  }
  return text;
}

/** Clamps backing-store DPR to 1 on software rasterisers and to the tier's `dprCap`. */
export function effectiveDprForTier(execOrGl, rawDpr = 1, tierOrSettings = null) {
  let dpr = Number(rawDpr) > 0 ? Number(rawDpr) : 1;
  if (execOrGl && dpr > 1 && isSoftwareExecutor(execOrGl)) {
    dpr = 1;
  }
  const key = typeof tierOrSettings === "string" ? tierOrSettings.trim().toLowerCase() : null;
  const cap = typeof tierOrSettings === "number"
    ? tierOrSettings
    : (tierOrSettings?.dprCap ?? (key ? (TIER_DPR_CAPS[key] ?? null) : null));
  if (typeof cap === "number" && Number.isFinite(cap) && cap > 0) {
    dpr = Math.min(dpr, cap);
  }
  return dpr;
}

/** Returns `true` when the touch thumb-stick overlay should be visible by default. */
export function shouldShowTouchControls(tierResult, win = globalThis.window) {
  return Boolean(win?.matchMedia?.("(pointer: coarse)")?.matches || tierResult?.tier === "phone");
}

/** Wires a "Re-check device" button to clear cached tier storage and reload. */
export function bindRecheckTierButton(
  doc,
  {
    storage = undefined,
    win = globalThis.window,
    buttonId = "recheck-tier",
  } = {},
) {
  const btn = doc?.getElementById?.(buttonId);
  if (!btn) return null;
  const handler = () => {
    const store = storage !== undefined ? storage : globalThis.localStorage;
    clearStoredDeviceTier(store);
    const loc = win?.location;
    if (!loc) return;
    if (loc.search) {
      const params = new URLSearchParams(loc.search.replace(/^\?/, ""));
      if (params.has("tier")) {
        params.delete("tier");
        const nextSearch = params.toString();
        const nextUrl = `${loc.pathname}${nextSearch ? `?${nextSearch}` : ""}${loc.hash || ""}`;
        if (typeof loc.assign === "function") {
          loc.assign(nextUrl);
          return;
        }
      }
    }
    loc.reload?.();
  };
  btn.addEventListener("click", handler);
  return () => btn.removeEventListener("click", handler);
}
