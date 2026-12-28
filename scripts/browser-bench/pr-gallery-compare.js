// Pure before/after health comparison and row status classification for PR real-GPU checks.

import {
  DEFAULT_PIXEL_LUMINANCE_DELTA,
  buildDiffThumbnailRgba,
  pixelDiffFraction,
} from "./pr-gallery-diff.js";
import {
  collectDemoIssues,
  isDemoFailing,
  isDemoSkipped,
} from "./pr-gallery-issues.js";

export { buildDiffThumbnailRgba, pixelDiffFraction };

/** Thresholds governing `slower` / `faster` / `stutter` comparisons and pixel diffs. */
export const GALLERY_THRESHOLDS = Object.freeze({
  slowerRatio: 1.5,
  slowerDeltaMs: 4.0,
  fasterRatio: 1 / 1.5,
  fasterDeltaMs: -4.0,
  stutterHitchRatioFactor: 2.0,
  stutterMinLongFrameDelta: 1,
  pixelLuminanceDelta: DEFAULT_PIXEL_LUMINANCE_DELTA,
});

const STATUS_SORT_ORDER = Object.freeze({
  "new-failure": 0,
  slower: 1,
  stutter: 2,
  fixed: 3,
  faster: 4,
  "new-demo": 5,
  unchanged: 6,
  skipped: 7,
});

function roundOrNull(val, decimals = 2) {
  if (typeof val !== "number" || !Number.isFinite(val)) return null;
  const f = 10 ** decimals;
  return Math.round(val * f) / f;
}

/** Extracts the array of demo entries from a health report document or array. */
export function extractDemoList(report) {
  if (!report) return [];
  if (Array.isArray(report)) return report;
  if (Array.isArray(report.demos)) return report.demos;
  return [];
}

function extractHitchRatio(entry) {
  if (!entry) return null;
  if (typeof entry.hitchRatio === "number" && Number.isFinite(entry.hitchRatio) && entry.hitchRatio > 0) {
    return roundOrNull(entry.hitchRatio, 2);
  }
  const p50 = entry.interactionP50Ms;
  const p99 = entry.interactionP99Ms;
  if (
    typeof p50 === "number" &&
    Number.isFinite(p50) &&
    p50 > 0 &&
    typeof p99 === "number" &&
    Number.isFinite(p99) &&
    p99 >= 0
  ) {
    return roundOrNull(p99 / p50, 2);
  }
  return null;
}

function extractLongFrameCount(entry) {
  if (!entry) return null;
  if (
    typeof entry.longFrameCount === "number" &&
    Number.isFinite(entry.longFrameCount) &&
    entry.longFrameCount >= 0
  ) {
    return Math.round(entry.longFrameCount);
  }
  return null;
}

function classifyRowStatus({
  afterSkipped,
  afterFailed,
  beforeDemo,
  beforeFailed,
  diagnosticTiming,
  p95Ratio,
  p95DeltaMs,
  hitchRatioFactor,
  longFrameDelta,
  thresholds,
}) {
  if (afterSkipped) return "skipped";
  if (!beforeDemo) return afterFailed ? "new-failure" : "new-demo";
  if (afterFailed && !beforeFailed) return "new-failure";
  if (!afterFailed && beforeFailed) return "fixed";
  if (afterFailed && beforeFailed) return "unchanged";
  if (!diagnosticTiming) {
    if (
      p95Ratio !== null &&
      p95DeltaMs !== null &&
      p95Ratio >= thresholds.slowerRatio &&
      p95DeltaMs >= thresholds.slowerDeltaMs
    ) {
      return "slower";
    }
    if (
      hitchRatioFactor !== null &&
      longFrameDelta !== null &&
      hitchRatioFactor >= thresholds.stutterHitchRatioFactor &&
      longFrameDelta >= thresholds.stutterMinLongFrameDelta
    ) {
      return "stutter";
    }
    if (
      p95Ratio !== null &&
      p95DeltaMs !== null &&
      p95Ratio <= thresholds.fasterRatio &&
      p95DeltaMs <= thresholds.fasterDeltaMs
    ) {
      return "faster";
    }
  }
  return "unchanged";
}

function buildComparisonRow(afterDemo, ctx) {
  const slug = afterDemo.slug;
  const beforeDemo = ctx.hasBaseline ? (ctx.beforeMap.get(slug) ?? null) : null;
  const afterSkipped = isDemoSkipped(afterDemo);
  const afterFailed = isDemoFailing(afterDemo);
  const beforeFailed = beforeDemo ? isDemoFailing(beforeDemo) : false;

  const beforeLoadMs = roundOrNull(beforeDemo?.loadMs, 1);
  const afterLoadMs = roundOrNull(afterDemo?.loadMs, 1);
  const loadDeltaMs =
    beforeLoadMs !== null && afterLoadMs !== null
      ? roundOrNull(afterLoadMs - beforeLoadMs, 1)
      : null;

  const beforeP95Ms = roundOrNull(beforeDemo?.interactionP95Ms, 2);
  const afterP95Ms = roundOrNull(afterDemo?.interactionP95Ms, 2);
  const p95DeltaMs =
    beforeP95Ms !== null && afterP95Ms !== null
      ? roundOrNull(afterP95Ms - beforeP95Ms, 2)
      : null;
  const p95Ratio =
    beforeP95Ms !== null && beforeP95Ms > 0 && afterP95Ms !== null
      ? roundOrNull(afterP95Ms / beforeP95Ms, 2)
      : null;

  const beforeHitchRatio = extractHitchRatio(beforeDemo);
  const afterHitchRatio = extractHitchRatio(afterDemo);
  const hitchRatioFactor =
    beforeHitchRatio !== null && beforeHitchRatio > 0 && afterHitchRatio !== null
      ? roundOrNull(afterHitchRatio / beforeHitchRatio, 2)
      : null;
  const beforeLongFrameCount = extractLongFrameCount(beforeDemo);
  const afterLongFrameCount = extractLongFrameCount(afterDemo);
  const longFrameDelta =
    afterLongFrameCount !== null
      ? afterLongFrameCount - (beforeLongFrameCount ?? 0)
      : null;

  const status = classifyRowStatus({
    afterSkipped,
    afterFailed,
    beforeDemo,
    beforeFailed,
    diagnosticTiming: ctx.diagnosticTiming,
    p95Ratio,
    p95DeltaMs,
    hitchRatioFactor,
    longFrameDelta,
    thresholds: ctx.thresholds,
  });

  const diffEntry = ctx.pixelDiffs.get(slug) ?? null;
  return {
    slug,
    title: afterDemo.title || beforeDemo?.title || slug,
    status,
    failing: afterFailed,
    beforeFailed,
    skipped: afterSkipped,
    skipReason: afterSkipped ? (afterDemo.skipReason || "skipped: no adapter") : null,
    issues: collectDemoIssues(afterDemo),
    beforeIssues: beforeDemo ? collectDemoIssues(beforeDemo) : [],
    brokenReadouts: Array.isArray(afterDemo.brokenReadouts) ? afterDemo.brokenReadouts : [],
    beforeLoadMs,
    afterLoadMs,
    loadDeltaMs,
    beforeP95Ms,
    afterP95Ms,
    p95DeltaMs,
    p95Ratio,
    beforeHitchRatio,
    afterHitchRatio,
    hitchRatioFactor,
    beforeLongFrameCount,
    afterLongFrameCount,
    longFrameDelta,
    diagnosticTiming: ctx.diagnosticTiming,
    diagnosticStutter: ctx.diagnosticStutter,
    beforeImage: beforeDemo ? ctx.resolveBeforeImage(slug, beforeDemo) : null,
    afterImage: afterSkipped ? null : ctx.resolveAfterImage(slug, afterDemo),
    diffImage: diffEntry?.diffImage ?? null,
    pixelDiffFraction:
      typeof diffEntry?.fraction === "number" ? roundOrNull(diffEntry.fraction, 4) : null,
  };
}

function compareGalleryRows(a, b) {
  const rankDiff =
    (STATUS_SORT_ORDER[a.status] ?? 99) - (STATUS_SORT_ORDER[b.status] ?? 99);
  if (rankDiff !== 0) return rankDiff;
  if (a.slug === "flagship-room" && b.slug !== "flagship-room") return -1;
  if (b.slug === "flagship-room" && a.slug !== "flagship-room") return 1;
  if (a.status === "slower" && b.status === "slower") {
    return (b.p95Ratio ?? 0) - (a.p95Ratio ?? 0);
  }
  if (a.status === "stutter" && b.status === "stutter") {
    return (b.hitchRatioFactor ?? 0) - (a.hitchRatioFactor ?? 0);
  }
  return a.slug.localeCompare(b.slug);
}

/**
 * Compares `before` (`main`) and `after` (PR) demo health reports into sorted
 * per-demo rows with status `new-failure | fixed | slower | stutter | faster | unchanged | skipped | new-demo`.
 */
export function compareHealth(before, after, options = {}) {
  const afterDemos = extractDemoList(after);
  const beforeDemos = extractDemoList(before);
  const gpuMode =
    options.gpuMode ||
    after?.gpuMode ||
    (after?.adapter?.software ? "software" : "hardware");
  const imagePrefix = options.imagePrefix ?? "";
  const ctx = {
    hasBaseline: before !== null && before !== undefined && beforeDemos.length > 0,
    beforeMap: new Map(beforeDemos.map((d) => [d.slug, d])),
    diagnosticTiming: gpuMode === "software",
    diagnosticStutter: gpuMode !== "hardware",
    thresholds: {
      slowerRatio: options.slowerRatio ?? GALLERY_THRESHOLDS.slowerRatio,
      slowerDeltaMs: options.slowerDeltaMs ?? GALLERY_THRESHOLDS.slowerDeltaMs,
      fasterRatio: options.fasterRatio ?? GALLERY_THRESHOLDS.fasterRatio,
      fasterDeltaMs: options.fasterDeltaMs ?? GALLERY_THRESHOLDS.fasterDeltaMs,
      stutterHitchRatioFactor:
        options.stutterHitchRatioFactor ?? GALLERY_THRESHOLDS.stutterHitchRatioFactor,
      stutterMinLongFrameDelta:
        options.stutterMinLongFrameDelta ?? GALLERY_THRESHOLDS.stutterMinLongFrameDelta,
    },
    resolveBeforeImage:
      typeof options.resolveBeforeImage === "function"
        ? options.resolveBeforeImage
        : (slug) => `${imagePrefix}before/${slug}.jpg`,
    resolveAfterImage:
      typeof options.resolveAfterImage === "function"
        ? options.resolveAfterImage
        : (slug) => `${imagePrefix}after/${slug}.jpg`,
    pixelDiffs: options.pixelDiffs instanceof Map ? options.pixelDiffs : new Map(),
  };

  return afterDemos.map((afterDemo) => buildComparisonRow(afterDemo, ctx)).sort(compareGalleryRows);
}

/** Summarizes row counts by gallery comparison status. */
export function summarizeGalleryCounts(rows) {
  const counts = {
    total: rows.length,
    healthy: 0,
    newFailures: 0,
    slower: 0,
    stutter: 0,
    fixed: 0,
    faster: 0,
    skipped: 0,
    newDemos: 0,
    unchanged: 0,
  };
  for (const row of rows) {
    if (row.status === "new-failure") counts.newFailures += 1;
    else if (row.status === "slower") counts.slower += 1;
    else if (row.status === "stutter") counts.stutter += 1;
    else if (row.status === "fixed") counts.fixed += 1;
    else if (row.status === "faster") counts.faster += 1;
    else if (row.status === "skipped") counts.skipped += 1;
    else if (row.status === "new-demo") counts.newDemos += 1;
    else counts.unchanged += 1;

    if (!row.failing && !row.skipped) counts.healthy += 1;
  }
  return counts;
}
