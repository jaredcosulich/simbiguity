// Pure pixel-variance, blank-canvas, picture-capture, and DOM readout evaluators
// for the per-demo health sweep (`scripts/browser-bench/demo-health.js`).

import { DEMO_HEALTH_THRESHOLDS } from "./demo-health-entry.js";
import {
  computeLuminancePlane,
  decodePngRgba,
  evaluatePictureCaptures,
} from "./picture-metrics.js";

const BROKEN_READOUT_PATTERNS = Object.freeze([
  { token: "[object Object]", test: (s) => s.includes("[object Object]") },
  { token: "NaN", test: (s) => /\bNaN\b/.test(s) },
  { token: "undefined", test: (s) => /\bundefined\b/.test(s) },
]);

function roundMetric(n, decimals = 4) {
  if (typeof n !== "number" || !Number.isFinite(n)) return null;
  const f = 10 ** decimals;
  return Math.round(n * f) / f;
}

/** Computes population variance of Rec.709 luminance `[0, 1]` over an RGBA frame. */
export function computeLuminanceVariance(rgba, width, height) {
  const count = Math.max(0, Math.floor(width) * Math.floor(height));
  if (!rgba || rgba.length < count * 4 || count === 0) return 0;
  const lum = computeLuminancePlane(rgba, width, height);
  let sum = 0;
  for (let i = 0; i < lum.length; i++) sum += lum[i];
  const mean = sum / lum.length;
  let varSum = 0;
  for (let i = 0; i < lum.length; i++) {
    const d = lum[i] - mean;
    varSum += d * d;
  }
  return varSum / lum.length;
}

/**
 * Returns `true` when an RGBA frame is blank (degenerate or flat luminance
 * variance below `minVariance`). Catches solid white, solid gray, solid black,
 * or unpainted canvases.
 */
export function isBlankFrame(
  rgba,
  width,
  height,
  minVariance = DEMO_HEALTH_THRESHOLDS.blankMinLuminanceVariance,
) {
  if (!rgba || width <= 0 || height <= 0) return true;
  return computeLuminanceVariance(rgba, width, height) < minVariance;
}

function normalizeFrameInput(item) {
  if (!item) return null;
  let { width, height, rgba } = item;
  if (!rgba && item.png) {
    ({ width, height, rgba } = decodePngRgba(item.png));
  }
  if (!rgba || !width || !height) return null;
  return {
    phase: item.phase || "capture",
    cameraMoved: Boolean(item.cameraMoved),
    width,
    height,
    rgba,
  };
}

/**
 * Evaluates captured demo frames with `picture-metrics.js` (black, frozen,
 * speckle, WebGPU uncaptured errors) plus the flat-canvas blank variance check.
 */
export function evaluateDemoPicture(
  rawFrames,
  {
    uncapturedErrorCount = 0,
    uncapturedErrorMessages = [],
    thresholds = DEMO_HEALTH_THRESHOLDS,
  } = {},
) {
  const frames = (Array.isArray(rawFrames) ? rawFrames : [])
    .map(normalizeFrameInput)
    .filter(Boolean);
  const base = evaluatePictureCaptures(frames, {
    uncapturedErrorCount,
    uncapturedErrorMessages,
    thresholds,
  });
  const minVarThreshold =
    thresholds.blankMinLuminanceVariance ?? DEMO_HEALTH_THRESHOLDS.blankMinLuminanceVariance;

  let blankFrameCount = 0;
  let minLuminanceVariance = frames.length > 0 ? Number.POSITIVE_INFINITY : null;
  for (const frame of frames) {
    const variance = computeLuminanceVariance(frame.rgba, frame.width, frame.height);
    if (variance < minLuminanceVariance) minLuminanceVariance = variance;
    if (variance < minVarThreshold) blankFrameCount += 1;
  }

  const ok =
    frames.length > 0 &&
    blankFrameCount === 0 &&
    base.blackFrameCount === 0 &&
    base.uncapturedErrorCount === 0;

  return {
    frameCount: base.frameCount,
    blankFrameCount,
    blackFrameCount: base.blackFrameCount,
    frozenFrameCount: base.frozenFrameCount,
    minMeanLuminance: roundMetric(base.minMeanLuminance, 4),
    minLuminanceVariance: roundMetric(minLuminanceVariance, 6),
    maxSpeckleFraction: roundMetric(base.maxSpeckleFraction, 5),
    uncapturedErrorCount: base.uncapturedErrorCount,
    uncapturedErrorMessages: base.uncapturedErrorMessages,
    ok,
  };
}

/**
 * Scans readout entries (`{ selector, text }` or raw strings) for broken values:
 * `[object Object]`, `NaN`, or `undefined`.
 */
export function findBrokenReadouts(entries) {
  if (!Array.isArray(entries)) return [];
  const findings = [];
  const seen = new Set();
  for (const raw of entries) {
    const selector =
      typeof raw === "string" ? "readout" : String(raw?.selector || "readout");
    const text = typeof raw === "string" ? raw : String(raw?.text ?? "");
    const compact = text.replace(/\s+/g, " ").trim();
    if (!compact) continue;
    for (const pat of BROKEN_READOUT_PATTERNS) {
      if (pat.test(compact)) {
        const key = `${selector}::${pat.token}`;
        if (!seen.has(key)) {
          seen.add(key);
          findings.push({
            selector,
            token: pat.token,
            snippet: compact.slice(0, 120),
          });
        }
      }
    }
  }
  return findings;
}
