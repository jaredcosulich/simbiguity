// Pure walk-mode readout parsers, quality/render-scale aggregators, per-pass GI
// summary helpers, and 5×5 neighborhood-median speckle fraction measurement
// for the Flagship Period Room browser benchmark (zero Playwright dependency).

import { summarizeSamples } from "./stats.js";

export const RUNG_RANK = Object.freeze({
  full: 0,
  "gi-scale": 1,
  "gi-samples": 2,
  "render-scale": 3,
  shadows: 4,
  "probe-gi": 5,
});

/** Picks the lowest-quality (highest-rank) governor rung observed during a walk. */
export function selectPeakQualityRung(rungs) {
  if (!Array.isArray(rungs) || rungs.length === 0) return "full";
  let best = "full";
  let bestRank = 0;
  for (const r of rungs) {
    const rank = RUNG_RANK[r] ?? -1;
    if (rank > bestRank) {
      bestRank = rank;
      best = r;
    }
  }
  return best;
}

/** Parses `"85%"` from `#r-scale` into a fractional render scale in `(0, 1]`, or `null`. */
export function parseRenderScaleReadout(text) {
  if (typeof text !== "string") return null;
  const m = text.match(/(\d+(?:\.\d+)?)\s*%/);
  if (!m) return null;
  const val = Number(m[1]) / 100;
  return Number.isFinite(val) && val > 0 ? val : null;
}

/** Parses `"12.4 ms"` from `#r-frame` into a finite millisecond number, or `null`. */
export function parseFrameReadoutMs(text) {
  if (typeof text !== "string") return null;
  const m = text.match(/(\d+(?:\.\d+)?)\s*ms/i);
  if (!m) return null;
  const val = Number(m[1]);
  return Number.isFinite(val) ? val : null;
}

/** Summarizes `#r-scale` readout samples collected during a walk into p50 and minimum scale. */
export function summarizeWalkScales(scaleTexts, fallbackScaleText = "") {
  const samples = (Array.isArray(scaleTexts) ? scaleTexts : [])
    .map(parseRenderScaleReadout)
    .filter((v) => v !== null);
  const fallback = parseRenderScaleReadout(fallbackScaleText);
  if (samples.length === 0 && fallback !== null) samples.push(fallback);
  if (samples.length === 0) {
    return { walkRenderScaleP50: null, walkRenderScaleMin: null };
  }
  const stats = summarizeSamples(samples);
  return {
    walkRenderScaleP50: stats.p50,
    walkRenderScaleMin: Math.min(...samples),
  };
}

/** Summarizes a `passLabel -> ms[]` dictionary into `{ [passLabel]: medianMs }`. */
export function summarizePerPassMs(perPassSamples) {
  if (!perPassSamples || typeof perPassSamples !== "object") return null;
  const out = {};
  let count = 0;
  for (const [label, arr] of Object.entries(perPassSamples)) {
    if (!Array.isArray(arr) || arr.length === 0) continue;
    const stats = summarizeSamples(arr);
    if (stats.count > 0) {
      out[label] = Math.round(stats.p50 * 1000) / 1000;
      count += 1;
    }
  }
  return count > 0 ? out : null;
}

function srgbByteToLinear(u) {
  const c = u / 255;
  return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
}

/**
 * Computes the fraction of interior pixels whose linear luminance exceeds
 * `ratio`× (default `4×`) their 5×5 neighborhood median (firefly speckle metric).
 */
export function computeSpeckleFraction(rgba, width, height, { ratio = 4.0, minLuma = 0.02 } = {}) {
  const w = width | 0;
  const h = height | 0;
  if (!rgba || w < 5 || h < 5 || rgba.length < w * h * 4) return 0;
  const lum = new Float32Array(w * h);
  for (let i = 0; i < w * h; i++) {
    const r = srgbByteToLinear(rgba[i * 4]);
    const g = srgbByteToLinear(rgba[i * 4 + 1]);
    const b = srgbByteToLinear(rgba[i * 4 + 2]);
    lum[i] = 0.2126 * r + 0.7152 * g + 0.0722 * b;
  }
  const win = new Float32Array(25);
  let speckles = 0;
  let total = 0;
  for (let y = 2; y < h - 2; y++) {
    for (let x = 2; x < w - 2; x++) {
      let k = 0;
      for (let dy = -2; dy <= 2; dy++) {
        const row = (y + dy) * w;
        for (let dx = -2; dx <= 2; dx++) {
          win[k++] = lum[row + x + dx];
        }
      }
      win.sort();
      const med = win[12];
      const cur = lum[y * w + x];
      if (cur > ratio * Math.max(med, minLuma)) {
        speckles += 1;
      }
      total += 1;
    }
  }
  return total > 0 ? speckles / total : 0;
}
