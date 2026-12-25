// latency-math.js — pure deterministic schedule generation, pixel-change
// detection, screencast clock alignment, and report assembly for the
// input-to-screen latency benchmark (`scripts/browser-bench/latency.js`).

/** Default target p95 input-to-present budgets (ms) per walkable demo. */
export const LATENCY_TARGETS = Object.freeze({
  walk: Object.freeze({ p95Ms: 33.4 }),
  "flagship-room": Object.freeze({ p95Ms: 50.0 }),
});

/** Default deterministic seed for the input-latency schedule. */
export const DEFAULT_LATENCY_SEED = 0x51a7e1c3;

/** Nominal 60 Hz refresh interval (ms) used for vsync phase bucketing. */
export const NOMINAL_VSYNC_MS = 16.7;

/** Rounds a finite number to `decimals` decimal places, or returns `null`. */
export function roundLatency(value, decimals = 2) {
  if (typeof value !== "number" || !Number.isFinite(value)) return null;
  const factor = 10 ** decimals;
  return Math.round(value * factor) / factor;
}

/** One step of Marsaglia's 32-bit xorshift PRNG (returns unsigned 32-bit int). */
export function nextXorshift32(state) {
  let x = (state >>> 0) || DEFAULT_LATENCY_SEED;
  x ^= (x << 13) >>> 0;
  x ^= x >>> 17;
  x ^= (x << 5) >>> 0;
  return x >>> 0;
}

/**
 * Generates a deterministic, seeded-jitter schedule of discrete key taps and
 * short pointer drags spaced ~250 ms apart so inputs land across every phase
 * of the display vsync interval. Pure — never calls `Math.random`.
 */
export function createLatencySchedule({
  count = 40,
  baseIntervalMs = 250,
  jitterMs = NOMINAL_VSYNC_MS,
  vsyncMs = NOMINAL_VSYNC_MS,
  seed = DEFAULT_LATENCY_SEED,
} = {}) {
  const total = Math.max(1, Math.floor(count));
  let state = (seed >>> 0) || DEFAULT_LATENCY_SEED;
  let offsetMs = 0;
  const schedule = [];
  for (let i = 0; i < total; i += 1) {
    state = nextXorshift32(state);
    const u = state / 0x100000000;
    const delayMs = baseIntervalMs + u * jitterMs;
    offsetMs += delayMs;
    const isKey = i % 2 === 0;
    const vsyncPhaseMs = vsyncMs > 0 ? offsetMs % vsyncMs : 0;
    if (isKey) {
      schedule.push({
        index: i,
        kind: "key",
        code: "KeyW",
        key: "w",
        holdMs: 45,
        delayMs,
        offsetMs,
        vsyncPhaseMs,
      });
    } else {
      const sign = i % 4 === 1 ? 1 : -1;
      schedule.push({
        index: i,
        kind: "drag",
        dx: 24 * sign,
        dy: -4 * sign,
        steps: 2,
        delayMs,
        offsetMs,
        vsyncPhaseMs,
      });
    }
  }
  return schedule;
}

/** Aligns a CDP screencast epoch timestamp (seconds) onto the page `performance.now` clock (ms). */
export function alignScreencastTimestampMs(epochSec, timeOriginMs) {
  if (!Number.isFinite(epochSec) || !Number.isFinite(timeOriginMs)) return NaN;
  return epochSec * 1000 - timeOriginMs;
}

/**
 * Computes the normalized `[0, 1]` mean absolute RGB difference over the centre
 * crop (`cropFraction` of width and height) of two equal-sized RGBA buffers.
 */
export function centerCropDiff(rgbaA, rgbaB, width, height, { cropFraction = 0.25 } = {}) {
  const w = Math.floor(width);
  const h = Math.floor(height);
  if (
    !rgbaA ||
    !rgbaB ||
    w <= 0 ||
    h <= 0 ||
    rgbaA.length < w * h * 4 ||
    rgbaB.length < w * h * 4
  ) {
    return Number.POSITIVE_INFINITY;
  }
  const frac = Math.min(1, Math.max(0.05, Number(cropFraction) || 0.25));
  const cropW = Math.max(1, Math.round(w * frac));
  const cropH = Math.max(1, Math.round(h * frac));
  const x0 = Math.floor((w - cropW) / 2);
  const y0 = Math.floor((h - cropH) / 2);
  let sum = 0;
  let pixels = 0;
  for (let y = y0; y < y0 + cropH; y += 1) {
    const rowStart = y * w;
    for (let x = x0; x < x0 + cropW; x += 1) {
      const p = (rowStart + x) * 4;
      sum +=
        Math.abs(rgbaA[p] - rgbaB[p]) +
        Math.abs(rgbaA[p + 1] - rgbaB[p + 1]) +
        Math.abs(rgbaA[p + 2] - rgbaB[p + 2]);
      pixels += 1;
    }
  }
  return pixels > 0 ? sum / (pixels * 3 * 255) : 0;
}

/**
 * Finds the first screencast frame after `inputPageMs` whose centre crop
 * differs from the pre-input baseline frame by more than `threshold`.
 */
export function detectFirstChangedFrame(
  frames,
  inputPageMs,
  timeOriginMs,
  { threshold = 0.01, cropFraction = 0.25, maxWindowMs = 240 } = {},
) {
  if (!Array.isArray(frames) || frames.length < 2 || !Number.isFinite(inputPageMs)) {
    return null;
  }
  let baseline = null;
  for (const frame of frames) {
    const pageMs = alignScreencastTimestampMs(frame.timestampSec, timeOriginMs);
    if (!Number.isFinite(pageMs)) continue;
    if (pageMs <= inputPageMs) {
      baseline = { ...frame, pageMs };
    } else if (baseline && pageMs <= inputPageMs + maxWindowMs) {
      const diff = centerCropDiff(
        baseline.rgba,
        frame.rgba,
        Math.min(baseline.width, frame.width),
        Math.min(baseline.height, frame.height),
        { cropFraction },
      );
      if (Number.isFinite(diff) && diff > threshold) {
        return {
          detectedAtMs: pageMs,
          latencyMs: Math.max(0, pageMs - inputPageMs),
          diff,
        };
      }
    }
  }
  return null;
}

/** Builds a canonical `site/status/input-latency.json` payload. */
export function buildInputLatencyReport({
  commit = null,
  recordedAt = new Date().toISOString(),
  refreshMs = 1000 / 60,
  adapter = null,
  demos = {},
}) {
  return {
    schemaVersion: 1,
    commit,
    recordedAt,
    refreshMs: roundLatency(refreshMs, 2) ?? 16.67,
    adapter: {
      renderer: adapter?.renderer ?? "unknown",
      description: adapter?.description ?? "unknown",
      software: Boolean(adapter?.software),
      machine: adapter?.machine ?? "",
      browser: adapter?.browser ?? "",
    },
    demos,
  };
}
