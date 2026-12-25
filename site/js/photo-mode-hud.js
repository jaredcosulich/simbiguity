// photo-mode-hud.js — Pure Photo Mode constants, adaptive slice-budget math,
// URL flag parsing, and HUD readout formatting/DOM writing.

/** Maximum photo width in CSS pixels (keeps 1440x900 at 1.30 M px, not 5.2 M px DPR). */
export const PHOTO_MAX_CSS_WIDTH = 1600;
/** Maximum photo height in CSS pixels. */
export const PHOTO_MAX_CSS_HEIGHT = 1000;
/** Overlay opacity crossfade duration in milliseconds. */
export const PHOTO_CROSSFADE_MS = 150;
/** Adaptive pass-count lower slice threshold (double passes when faster). */
export const PHOTO_SLICE_LOW_MS = 6;
/** Adaptive pass-count upper slice threshold (halve passes when slower). */
export const PHOTO_SLICE_HIGH_MS = 12;
/** Minimum power-of-two sample count at which doubling snapshots begin. */
export const PHOTO_NOISE_MIN_SPP = 8;

/** Returns `true` when `n` is a power of two >= `min`. */
export function isPowerOfTwoAtLeast(n, min = PHOTO_NOISE_MIN_SPP) {
  const k = n | 0;
  return k >= min && (k & (k - 1)) === 0;
}

/**
 * Clamps CSS canvas dimensions to `maxWidth × maxHeight` while preserving
 * aspect ratio. Pure.
 */
export function capPhotoDimensions(
  cssWidth,
  cssHeight,
  maxWidth = PHOTO_MAX_CSS_WIDTH,
  maxHeight = PHOTO_MAX_CSS_HEIGHT,
) {
  const rawW = Math.max(1, Math.round(Number(cssWidth) || 0));
  const rawH = Math.max(1, Math.round(Number(cssHeight) || 0));
  const scale = Math.min(1, maxWidth / rawW, maxHeight / rawH);
  return [
    Math.max(1, Math.round(rawW * scale)),
    Math.max(1, Math.round(rawH * scale)),
  ];
}

/**
 * Adapts compute passes per animation frame to hold each trace slice within
 * `[PHOTO_SLICE_LOW_MS, PHOTO_SLICE_HIGH_MS]`. Pure.
 */
export function adaptPassesPerFrame(currentPasses, sliceMs, maxPasses = 16) {
  const cur = Math.max(1, Math.min(maxPasses, currentPasses | 0));
  if (!Number.isFinite(sliceMs) || sliceMs <= 0) return cur;
  if (sliceMs < PHOTO_SLICE_LOW_MS) return Math.min(maxPasses, cur * 2);
  if (sliceMs > PHOTO_SLICE_HIGH_MS) return Math.max(1, Math.floor(cur / 2));
  return cur;
}

/**
 * Computes how many passes to dispatch next so we never skip a power-of-two
 * doubling noise checkpoint (`8, 16, 32, ...`) or overshoot `maxSpp`. Pure.
 */
export function clampPassesToCheckpoint(completedSpp, requestedPasses, maxSpp) {
  const done = Math.max(0, completedSpp | 0);
  const cap = Math.max(1, maxSpp | 0);
  const remaining = cap - done;
  if (remaining <= 0) return 0;
  let nextPow = PHOTO_NOISE_MIN_SPP;
  while (nextPow <= done && nextPow < cap) nextPow *= 2;
  const distToCheckpoint = nextPow > done ? nextPow - done : remaining;
  return Math.max(1, Math.min(requestedPasses | 0, remaining, distToCheckpoint));
}

/**
 * Reads explicit URL override flags (`?photoAllowFallback=1`, `?photoForceUnavailable=1`)
 * for headless test scenarios while preserving the strict hardware-only default.
 */
export function readPhotoUrlFlags(loc = globalThis.location) {
  const merged = new URLSearchParams(String(loc?.search || "").replace(/^\?/, ""));
  for (const [k, v] of new URLSearchParams(String(loc?.hash || "").replace(/^#/, ""))) {
    merged.set(k, v);
  }
  const truthy = (v) => v === "1" || v === "true";
  return {
    allowFallback: truthy(merged.get("photoAllowFallback")),
    forceUnavailable: truthy(merged.get("photoForceUnavailable")),
  };
}

/**
 * Formats the Photo Mode HUD readout string from the current controller state.
 * Pure.
 */
export function formatPhotoHud(state) {
  if (!state) return "Photo: Live";
  switch (state.status) {
    case "unavailable":
      return "Photo: unavailable (no hardware WebGPU)";
    case "waiting":
      return "Photo: waiting for a still scene";
    case "refining": {
      const spp = Math.max(0, Math.round(state.spp || 0));
      if (typeof state.noise === "number" && Number.isFinite(state.noise)) {
        return `Photo: refining, ${spp} spp, noise ${(state.noise * 100).toFixed(1)} %`;
      }
      return `Photo: refining, ${spp} spp`;
    }
    case "done": {
      const sec = Number.isFinite(state.elapsedSec) ? state.elapsedSec.toFixed(1) : "0.0";
      if (typeof state.noise === "number" && Number.isFinite(state.noise)) {
        return `Photo: done, noise ${(state.noise * 100).toFixed(1)} % in ${sec} s`;
      }
      const spp = Math.max(0, Math.round(state.spp || 0));
      return `Photo: done, ${spp} spp in ${sec} s`;
    }
    case "live":
    default:
      return "Photo: Live";
  }
}

/** Writes the formatted HUD label and `data-photo-*` dataset attributes. */
export function writePhotoHud(doc, hudId, state) {
  const text = formatPhotoHud(state);
  if (doc && hudId) {
    const el = doc.getElementById?.(hudId);
    if (el) el.textContent = text;
  }
  if (doc?.body?.dataset) {
    doc.body.dataset.photoStatus = state.status;
    doc.body.dataset.photoSpp = String(Math.round(state.spp || 0));
    if (typeof state.noise === "number" && Number.isFinite(state.noise)) {
      doc.body.dataset.photoNoise = state.noise.toFixed(4);
    } else {
      delete doc.body.dataset.photoNoise;
    }
    if (typeof state.elapsedSec === "number" && Number.isFinite(state.elapsedSec)) {
      doc.body.dataset.photoElapsedSec = state.elapsedSec.toFixed(3);
    } else {
      delete doc.body.dataset.photoElapsedSec;
    }
    if (typeof state.lastPassMs === "number" && Number.isFinite(state.lastPassMs)) {
      doc.body.dataset.photoPassMs = state.lastPassMs.toFixed(2);
    }
  }
  return text;
}

/** Measures the CSS pixel dimensions of the live or overlay canvas, capped. */
export function measureCanvasCssSize(
  liveCanvas,
  photoCanvas,
  maxWidth = PHOTO_MAX_CSS_WIDTH,
  maxHeight = PHOTO_MAX_CSS_HEIGHT,
) {
  const src = liveCanvas || photoCanvas;
  if (!src) return capPhotoDimensions(640, 400, maxWidth, maxHeight);
  const w = src.clientWidth || src.width || 640;
  const h = src.clientHeight || src.height || 400;
  return capPhotoDimensions(w, h, maxWidth, maxHeight);
}
