// Per-demo entry normalization, stutter metrics (`hitchRatio`, `longFrameCount`),
// and pass/advisory/fail/skipped classification for `demo-health-metrics.js`.

/** Default thresholds for the per-demo health sweep. */
export const DEMO_HEALTH_THRESHOLDS = Object.freeze({
  blankMinLuminanceVariance: 1e-4,
  blackMeanLuminance: 0.05,
  frozenMaxMeanAbsDiff: 0.0005,
  speckleMaxFraction: 0.02,
  interactionP95AdvisoryMs: 33,
  interactionSeconds: 3,
  longFrameMedianFactor: 2,
  loadAdvisoryMsBySlug: Object.freeze({
    air: 1500,
    aurora: 700,
    avalanche: 800,
    clouds: 1500,
    breakage: 900,
    dunes: 700,
    glaciers: 700,
    house: 2000,
    moisture: 800,
    lava: 800,
    surf: 800,
    weather: 1555,
    wind: 800,
  }),
});

/** Rounds a finite numeric metric to `decimals` places, or returns `null`. */
export function round(n, decimals = 2) {
  if (typeof n !== "number" || !Number.isFinite(n)) return null;
  const f = 10 ** decimals;
  return Math.round(n * f) / f;
}

/** Counts finite interval samples strictly exceeding `factor × medianMs` (default 2×). */
export function countLongFrames(
  intervals,
  medianMs,
  factor = DEMO_HEALTH_THRESHOLDS.longFrameMedianFactor,
) {
  if (
    !Array.isArray(intervals) ||
    intervals.length === 0 ||
    typeof medianMs !== "number" ||
    !Number.isFinite(medianMs) ||
    medianMs <= 0
  ) {
    return 0;
  }
  const cutoff = medianMs * factor;
  let count = 0;
  for (const v of intervals) {
    if (typeof v === "number" && Number.isFinite(v) && v > cutoff) {
      count += 1;
    }
  }
  return count;
}

/** Computes a demo's `p99 / p50` hitch ratio, honoring an explicit positive `raw.hitchRatio`. */
export function computeHitchRatio(raw, fallbackP50Ms = null, fallbackP99Ms = null) {
  if (typeof raw?.hitchRatio === "number" && Number.isFinite(raw.hitchRatio) && raw.hitchRatio > 0) {
    return round(raw.hitchRatio, 2);
  }
  const p50 =
    typeof raw?.interactionP50Ms === "number" && Number.isFinite(raw.interactionP50Ms)
      ? raw.interactionP50Ms
      : fallbackP50Ms;
  const p99 =
    typeof raw?.interactionP99Ms === "number" && Number.isFinite(raw.interactionP99Ms)
      ? raw.interactionP99Ms
      : fallbackP99Ms;
  if (typeof p50 === "number" && p50 > 0 && typeof p99 === "number" && p99 >= 0) {
    return round(p99 / p50, 2);
  }
  return null;
}

/** Resolves a demo's long-frame count from an explicit count or its raw interval samples. */
export function resolveLongFrameCount(raw, medianMs) {
  if (
    typeof raw?.longFrameCount === "number" &&
    Number.isFinite(raw.longFrameCount) &&
    raw.longFrameCount >= 0
  ) {
    return Math.round(raw.longFrameCount);
  }
  if (Array.isArray(raw?.intervals) && typeof medianMs === "number" && medianMs > 0) {
    return countLongFrames(raw.intervals, medianMs);
  }
  return 0;
}

function collectAdvisoryIssues(entry, thresholds) {
  const advisoryIssues = [];
  const p95Target =
    thresholds.interactionP95AdvisoryMs ?? DEMO_HEALTH_THRESHOLDS.interactionP95AdvisoryMs;
  if (
    typeof entry.interactionP95Ms === "number" &&
    Number.isFinite(entry.interactionP95Ms) &&
    entry.interactionP95Ms > p95Target
  ) {
    advisoryIssues.push(
      `interaction p95 ${entry.interactionP95Ms.toFixed(1)} ms > ${p95Target} ms advisory`,
    );
  }
  const loadAdvisoryBySlug =
    thresholds.loadAdvisoryMsBySlug ?? DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug;
  const loadTarget = loadAdvisoryBySlug?.[entry.slug];
  if (
    typeof loadTarget === "number" &&
    Number.isFinite(loadTarget) &&
    typeof entry.loadMs === "number" &&
    Number.isFinite(entry.loadMs) &&
    entry.loadMs > loadTarget
  ) {
    advisoryIssues.push(`load ${entry.loadMs.toFixed(0)} ms > ${loadTarget} ms advisory`);
  }
  return advisoryIssues;
}

/** Classifies a normalized demo entry as `skipped`, `fail`, `advisory`, or `pass`. */
export function classifyDemoEntry(entry, thresholds) {
  if (entry.skipped) {
    return {
      status: "skipped",
      issues: [entry.skipReason || "skipped: no adapter"],
    };
  }
  const issues = [];

  if (!entry.ready) {
    issues.push("never signaled document.body.dataset.ready");
  }
  if (entry.error) {
    issues.push(entry.error);
  }
  if (entry.picture) {
    if (entry.picture.frameCount === 0) {
      issues.push("no visual canvas captured");
    }
    if (entry.picture.blankFrameCount > 0) {
      issues.push(`${entry.picture.blankFrameCount} blank frame(s) (near-zero variance)`);
    }
    if (entry.picture.blackFrameCount > 0) {
      issues.push(`${entry.picture.blackFrameCount} black frame(s) (luminance < 5%)`);
    }
    if (entry.picture.uncapturedErrorCount > 0) {
      issues.push(`${entry.picture.uncapturedErrorCount} WebGPU uncapturederror(s)`);
    }
  }
  if (Array.isArray(entry.brokenReadouts) && entry.brokenReadouts.length > 0) {
    const tokens = [...new Set(entry.brokenReadouts.map((b) => b.token))].join(", ");
    issues.push(`broken readout (${tokens})`);
  }

  if (issues.length > 0) {
    return { status: "fail", issues };
  }
  const advisoryIssues = collectAdvisoryIssues(entry, thresholds);
  if (advisoryIssues.length > 0) {
    return { status: "advisory", issues: advisoryIssues };
  }
  return { status: "pass", issues: [] };
}

/** Normalizes a raw demo measurement into the canonical report entry shape. */
export function normalizeDemoEntry(raw, thresholds) {
  const picture = raw.picture ?? {
    frameCount: 0,
    blankFrameCount: 0,
    blackFrameCount: 0,
    frozenFrameCount: 0,
    minMeanLuminance: null,
    minLuminanceVariance: null,
    maxSpeckleFraction: null,
    uncapturedErrorCount: 0,
    ok: false,
  };
  const brokenReadouts = Array.isArray(raw.brokenReadouts) ? raw.brokenReadouts : [];
  const loadMs = round(raw.loadMs, 1);
  const interactionP50Ms = round(raw.interactionP50Ms, 2);
  const interactionP95Ms = round(raw.interactionP95Ms, 2);
  const interactionP99Ms = round(raw.interactionP99Ms, 2);
  const interactionMaxMs = round(raw.interactionMaxMs, 2);
  const interactionFps =
    typeof raw.interactionFps === "number" && Number.isFinite(raw.interactionFps)
      ? round(raw.interactionFps, 1)
      : interactionP50Ms && interactionP50Ms > 0
        ? round(1000 / interactionP50Ms, 1)
        : null;
  const rawP50 =
    typeof raw.interactionP50Ms === "number" && Number.isFinite(raw.interactionP50Ms)
      ? raw.interactionP50Ms
      : interactionP50Ms;
  const hitchRatio = computeHitchRatio(raw, interactionP50Ms, interactionP99Ms);
  const longFrameCount = resolveLongFrameCount(raw, rawP50);

  const base = {
    slug: raw.slug,
    title: raw.title || raw.slug,
    interaction: raw.interaction || "orbit",
    skipped: Boolean(raw.skipped),
    skipReason: raw.skipReason ?? null,
    ready: Boolean(raw.ready),
    loadMs,
    loadS: loadMs !== null ? round(loadMs / 1000, 3) : null,
    interactionP50Ms,
    interactionP95Ms,
    interactionP99Ms,
    interactionMaxMs,
    interactionFps,
    hitchRatio,
    longFrameCount,
    sampleCount: Number.isFinite(raw.sampleCount) ? Math.round(raw.sampleCount) : 0,
    pageFrameMs: round(raw.pageFrameMs, 2),
    pageStepMs: round(raw.pageStepMs, 2),
    picture,
    brokenReadouts,
    error: raw.error ?? null,
  };
  const { status, issues } = classifyDemoEntry(base, thresholds);
  return { ...base, status, issues };
}
