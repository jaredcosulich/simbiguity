// Pure walk-mode readout parsers and quality/render-scale aggregators for
// the Flagship Period Room browser benchmark (zero Playwright dependency).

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
