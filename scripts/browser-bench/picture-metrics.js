// Pure canvas picture quality metrics for the Flagship Period Room walk runner.
// Computes luminance/black-frame detection, frozen-frame detection during camera
// movement, Laplacian-variance sharpness ratio (walking ÷ still), and 3×3
// local-median speckle fraction over captured RGBA frames.

import { decodePngRgba } from "./png-decode.js";

export { decodePngRgba };

/** Default picture quality metric thresholds. */
export const PICTURE_THRESHOLDS = Object.freeze({
  blackMeanLuminance: 0.05,
  frozenMaxMeanAbsDiff: 0.001,
  speckleMedianMultiplier: 4.0,
  speckleMinMedianFloor: 0.02,
});

/** Converts an 8-bit RGBA pixel buffer into a Rec.709 normalized `[0, 1]` luminance plane. */
export function computeLuminancePlane(rgba, width, height) {
  const count = Math.max(0, Math.floor(width) * Math.floor(height));
  const lum = new Float32Array(count);
  if (!rgba || rgba.length < count * 4 || count === 0) return lum;
  const inv255 = 1 / 255;
  for (let i = 0, p = 0; i < count; i++, p += 4) {
    lum[i] = (0.2126 * rgba[p] + 0.7152 * rgba[p + 1] + 0.0722 * rgba[p + 2]) * inv255;
  }
  return lum;
}

/** Computes mean normalized luminance `[0, 1]` over an RGBA frame. */
export function computeMeanLuminance(rgba, width, height) {
  const count = Math.max(0, Math.floor(width) * Math.floor(height));
  if (!rgba || rgba.length < count * 4 || count === 0) return 0;
  let sum = 0;
  for (let i = 0, p = 0; i < count; i++, p += 4) {
    sum += 0.2126 * rgba[p] + 0.7152 * rgba[p + 1] + 0.0722 * rgba[p + 2];
  }
  return sum / (count * 255);
}

/** Returns `true` when the frame's mean luminance falls below `threshold` (default 5%). */
export function isBlackFrame(rgba, width, height, threshold = PICTURE_THRESHOLDS.blackMeanLuminance) {
  return computeMeanLuminance(rgba, width, height) < threshold;
}

/** Computes normalized mean absolute RGB difference `[0, 1]` between two equal-sized RGBA buffers. */
export function computeFrameMeanAbsDiff(rgbaA, rgbaB) {
  if (!rgbaA || !rgbaB || rgbaA.length !== rgbaB.length || rgbaA.length < 4) {
    return Number.POSITIVE_INFINITY;
  }
  const pixels = Math.floor(rgbaA.length / 4);
  let sum = 0;
  for (let p = 0; p < pixels * 4; p += 4) {
    sum +=
      Math.abs(rgbaA[p] - rgbaB[p]) +
      Math.abs(rgbaA[p + 1] - rgbaB[p + 1]) +
      Math.abs(rgbaA[p + 2] - rgbaB[p + 2]);
  }
  return sum / (pixels * 3 * 255);
}

/** Reports whether two RGBA frames are identical within `maxMeanAbsDiff`. */
export function framesAreIdentical(rgbaA, rgbaB, maxMeanAbsDiff = PICTURE_THRESHOLDS.frozenMaxMeanAbsDiff) {
  return computeFrameMeanAbsDiff(rgbaA, rgbaB) <= maxMeanAbsDiff;
}

/**
 * Counts frames marked `cameraMoved: true` whose pixels are identical to the
 * immediately preceding frame in the capture sequence.
 */
export function countFrozenFrames(frames, maxMeanAbsDiff = PICTURE_THRESHOLDS.frozenMaxMeanAbsDiff) {
  if (!Array.isArray(frames) || frames.length < 2) return 0;
  let frozen = 0;
  for (let i = 1; i < frames.length; i++) {
    const cur = frames[i];
    const prev = frames[i - 1];
    if (cur?.cameraMoved && cur.rgba && prev?.rgba) {
      if (framesAreIdentical(prev.rgba, cur.rgba, maxMeanAbsDiff)) {
        frozen += 1;
      }
    }
  }
  return frozen;
}

function laplacianVarianceFromLum(lum, width, height) {
  if (width < 3 || height < 3) return 0;
  const innerCount = (width - 2) * (height - 2);
  let sum = 0;
  for (let y = 1; y < height - 1; y++) {
    const row = y * width;
    for (let x = 1; x < width - 1; x++) {
      const idx = row + x;
      const lap =
        lum[idx - 1] + lum[idx + 1] + lum[idx - width] + lum[idx + width] - 4 * lum[idx];
      sum += lap;
    }
  }
  const mean = sum / innerCount;
  let varSum = 0;
  for (let y = 1; y < height - 1; y++) {
    const row = y * width;
    for (let x = 1; x < width - 1; x++) {
      const idx = row + x;
      const lap =
        lum[idx - 1] + lum[idx + 1] + lum[idx - width] + lum[idx + width] - 4 * lum[idx];
      const diff = lap - mean;
      varSum += diff * diff;
    }
  }
  return varSum / innerCount;
}

/** Computes variance of the discrete 4-neighbor Laplacian on the frame's luminance plane. */
export function computeLaplacianVariance(rgba, width, height) {
  if (!rgba || width < 3 || height < 3) return 0;
  const lum = computeLuminancePlane(rgba, width, height);
  return laplacianVarianceFromLum(lum, width, height);
}

/** Computes `walkingVariance / stillVariance`, or `null` when `stillVariance` is degenerate. */
export function computeSharpnessRatio(walkingVariance, stillVariance) {
  if (
    typeof walkingVariance !== "number" ||
    !Number.isFinite(walkingVariance) ||
    typeof stillVariance !== "number" ||
    !Number.isFinite(stillVariance) ||
    stillVariance <= 1e-12
  ) {
    return null;
  }
  return Math.max(0, walkingVariance) / stillVariance;
}

function median9(a0, a1, a2, a3, a4, a5, a6, a7, a8) {
  let t;
  if (a1 > a2) { t = a1; a1 = a2; a2 = t; }
  if (a4 > a5) { t = a4; a4 = a5; a5 = t; }
  if (a7 > a8) { t = a7; a7 = a8; a8 = t; }
  if (a0 > a1) { t = a0; a0 = a1; a1 = t; }
  if (a3 > a4) { t = a3; a3 = a4; a4 = t; }
  if (a6 > a7) { t = a6; a6 = a7; a7 = t; }
  if (a1 > a2) { t = a1; a1 = a2; a2 = t; }
  if (a4 > a5) { t = a4; a4 = a5; a5 = t; }
  if (a7 > a8) { t = a7; a7 = a8; a8 = t; }
  if (a0 > a3) { t = a0; a0 = a3; a3 = t; }
  if (a5 > a8) { t = a5; a5 = a8; a8 = t; }
  if (a4 > a7) { t = a4; a4 = a7; a7 = t; }
  if (a3 > a6) { t = a3; a3 = a6; a6 = t; }
  if (a1 > a4) { t = a1; a1 = a4; a4 = t; }
  if (a2 > a5) { t = a2; a2 = a5; a5 = t; }
  if (a4 > a7) { t = a4; a4 = a7; a7 = t; }
  if (a4 > a2) { t = a4; a4 = a2; a2 = t; }
  if (a6 > a4) { t = a6; a6 = a4; a4 = t; }
  if (a4 > a2) { t = a4; a4 = a2; a2 = t; }
  return a4;
}

function speckleFractionFromLum(lum, width, height, ratioThreshold, minMedianFloor) {
  if (width < 3 || height < 3) return 0;
  const innerCount = (width - 2) * (height - 2);
  let speckles = 0;
  for (let y = 1; y < height - 1; y++) {
    const prev = (y - 1) * width;
    const row = y * width;
    const next = (y + 1) * width;
    for (let x = 1; x < width - 1; x++) {
      const med = median9(
        lum[prev + x - 1], lum[prev + x], lum[prev + x + 1],
        lum[row + x - 1], lum[row + x], lum[row + x + 1],
        lum[next + x - 1], lum[next + x], lum[next + x + 1],
      );
      const ref = med > minMedianFloor ? med : minMedianFloor;
      if (lum[row + x] > ratioThreshold * ref) {
        speckles += 1;
      }
    }
  }
  return speckles / innerCount;
}

/**
 * Computes the fraction of interior pixels whose luminance exceeds `ratioThreshold`
 * (default 4×) their 3×3 local median (floored at `minMedianFloor` to ignore dark noise).
 */
export function computeSpeckleFraction(
  rgba,
  width,
  height,
  {
    ratioThreshold = PICTURE_THRESHOLDS.speckleMedianMultiplier,
    minMedianFloor = PICTURE_THRESHOLDS.speckleMinMedianFloor,
  } = {},
) {
  if (!rgba || width < 3 || height < 3) return 0;
  const lum = computeLuminancePlane(rgba, width, height);
  return speckleFractionFromLum(lum, width, height, ratioThreshold, minMedianFloor);
}

function medianOfFinite(values) {
  const finite = values.filter((v) => typeof v === "number" && Number.isFinite(v));
  if (finite.length === 0) return null;
  finite.sort((a, b) => a - b);
  const mid = Math.floor(finite.length / 2);
  return finite.length % 2 === 1 ? finite[mid] : 0.5 * (finite[mid - 1] + finite[mid]);
}

function normalizeCaptureFrame(item) {
  if (!item) return null;
  let { width, height, rgba } = item;
  if (!rgba && item.png) {
    ({ width, height, rgba } = decodePngRgba(item.png));
  }
  if (!rgba || !width || !height) return null;
  return { phase: item.phase || "unknown", cameraMoved: Boolean(item.cameraMoved), width, height, rgba };
}

function evaluateSingleCaptureFrame(frame, prevFrame, cfg) {
  const lum = computeLuminancePlane(frame.rgba, frame.width, frame.height);
  let lumSum = 0;
  for (let k = 0; k < lum.length; k++) lumSum += lum[k];
  const meanLuminance = lum.length > 0 ? lumSum / lum.length : 0;
  const isBlack = meanLuminance < cfg.blackThreshold;
  const laplacianVariance = laplacianVarianceFromLum(lum, frame.width, frame.height);
  const speckleFraction = speckleFractionFromLum(
    lum, frame.width, frame.height, cfg.speckleMult, cfg.speckleFloor,
  );
  const frozen = Boolean(
    prevFrame && frame.cameraMoved && framesAreIdentical(prevFrame.rgba, frame.rgba, cfg.frozenDiff),
  );
  return {
    phase: frame.phase,
    cameraMoved: frame.cameraMoved,
    meanLuminance,
    isBlack,
    laplacianVariance,
    speckleFraction,
    frozen,
  };
}

const STILL_PHASES = new Set(["still", "stop", "toggle-stop"]);
const WALK_PHASES = new Set(["walk", "look", "toggle-walk"]);

/**
 * Evaluates a scripted sequence of captured canvas frames (`load`, `still`, `walk`,
 * `stop`, `look`, `toggle-walk`, `toggle-stop`) plus WebGPU `uncapturederror` counts
 * into a single picture-axis measurement summary.
 */
export function evaluatePictureCaptures(
  rawFrames,
  { uncapturedErrorCount = 0, uncapturedErrorMessages = [], thresholds = PICTURE_THRESHOLDS } = {},
) {
  const frames = (Array.isArray(rawFrames) ? rawFrames : [])
    .map(normalizeCaptureFrame)
    .filter(Boolean);
  const cfg = {
    blackThreshold: thresholds.blackMeanLuminance ?? PICTURE_THRESHOLDS.blackMeanLuminance,
    frozenDiff: thresholds.frozenMaxMeanAbsDiff ?? PICTURE_THRESHOLDS.frozenMaxMeanAbsDiff,
    speckleMult: thresholds.speckleMedianMultiplier ?? PICTURE_THRESHOLDS.speckleMedianMultiplier,
    speckleFloor: thresholds.speckleMinMedianFloor ?? PICTURE_THRESHOLDS.speckleMinMedianFloor,
  };

  let blackFrameCount = 0;
  let frozenFrameCount = 0;
  let minMeanLuminance = frames.length > 0 ? Number.POSITIVE_INFINITY : null;
  let maxSpeckleFraction = 0;
  const stillVariances = [];
  const walkVariances = [];
  const captures = [];
  const phases = [];

  for (let i = 0; i < frames.length; i++) {
    const cap = evaluateSingleCaptureFrame(frames[i], i > 0 ? frames[i - 1] : null, cfg);
    if (cap.isBlack) blackFrameCount += 1;
    if (cap.frozen) frozenFrameCount += 1;
    if (cap.meanLuminance < minMeanLuminance) minMeanLuminance = cap.meanLuminance;
    if (cap.speckleFraction > maxSpeckleFraction) maxSpeckleFraction = cap.speckleFraction;
    if (STILL_PHASES.has(cap.phase)) stillVariances.push(cap.laplacianVariance);
    else if (WALK_PHASES.has(cap.phase)) walkVariances.push(cap.laplacianVariance);
    if (!phases.includes(cap.phase)) phases.push(cap.phase);
    captures.push(cap);
  }

  const stillSharpness = medianOfFinite(stillVariances);
  const walkSharpness = medianOfFinite(walkVariances);
  const safeErrors = Number.isFinite(uncapturedErrorCount) && uncapturedErrorCount > 0
    ? Math.round(uncapturedErrorCount)
    : 0;

  return {
    frameCount: frames.length,
    blackFrameCount,
    frozenFrameCount,
    minMeanLuminance: frames.length > 0 ? minMeanLuminance : null,
    stillSharpness,
    walkSharpness,
    sharpnessRatio: computeSharpnessRatio(walkSharpness, stillSharpness),
    maxSpeckleFraction: frames.length > 0 ? maxSpeckleFraction : null,
    uncapturedErrorCount: safeErrors,
    uncapturedErrorMessages: Array.isArray(uncapturedErrorMessages)
      ? uncapturedErrorMessages.slice(0, 8)
      : [],
    phases,
    captures,
  };
}
