// Pure before/after health comparison, pixel-diff calculation, and diff
// thumbnail RGBA synthesis for PR real-GPU checks.

/** Thresholds governing `slower` / `faster` timing comparisons and pixel diffs. */
export const GALLERY_THRESHOLDS = Object.freeze({
  slowerRatio: 1.5,
  slowerDeltaMs: 4.0,
  fasterRatio: 1 / 1.5,
  fasterDeltaMs: -4.0,
  pixelLuminanceDelta: 8 / 255,
});

const STATUS_SORT_ORDER = Object.freeze({
  "new-failure": 0,
  slower: 1,
  fixed: 2,
  faster: 3,
  "new-demo": 4,
  unchanged: 5,
  skipped: 6,
});

/**
 * Returns the fraction of pixels whose Rec.709 luminance differs by strictly
 * more than `threshold` (default `8 / 255`) between two equal-sized RGBA buffers.
 */
export function pixelDiffFraction(
  rgbaA,
  rgbaB,
  threshold = GALLERY_THRESHOLDS.pixelLuminanceDelta,
) {
  if (!rgbaA || !rgbaB) return 1;
  if (rgbaA.length !== rgbaB.length) return 1;
  const pixelCount = Math.floor(rgbaA.length / 4);
  if (pixelCount === 0) return 0;

  const inv255 = 1 / 255;
  let changed = 0;
  for (let p = 0; p < pixelCount * 4; p += 4) {
    const lumA = (0.2126 * rgbaA[p] + 0.7152 * rgbaA[p + 1] + 0.0722 * rgbaA[p + 2]) * inv255;
    const lumB = (0.2126 * rgbaB[p] + 0.7152 * rgbaB[p + 1] + 0.0722 * rgbaB[p + 2]) * inv255;
    if (Math.abs(lumA - lumB) > threshold) {
      changed += 1;
    }
  }
  return changed / pixelCount;
}

/**
 * Builds an RGBA diff visualization thumbnail from two equal-sized RGBA frames:
 * unchanged pixels render as dimmed grayscale while changed pixels glow red/magenta.
 */
export function buildDiffThumbnailRgba(
  rgbaA,
  rgbaB,
  width,
  height,
  threshold = GALLERY_THRESHOLDS.pixelLuminanceDelta,
) {
  const pixelCount = Math.max(0, Math.floor(width) * Math.floor(height));
  const out = new Uint8Array(pixelCount * 4);
  const inv255 = 1 / 255;
  for (let i = 0, p = 0; i < pixelCount; i++, p += 4) {
    const lumA = (0.2126 * rgbaA[p] + 0.7152 * rgbaA[p + 1] + 0.0722 * rgbaA[p + 2]) * inv255;
    const lumB = (0.2126 * rgbaB[p] + 0.7152 * rgbaB[p + 1] + 0.0722 * rgbaB[p + 2]) * inv255;
    const diff = Math.abs(lumA - lumB);
    if (diff > threshold) {
      const amp = Math.min(1, 0.35 + diff * 3.0);
      out[p] = Math.round(235 * amp + 20);
      out[p + 1] = Math.round(35 * (1 - amp * 0.6));
      out[p + 2] = Math.round(90 * amp + 25);
      out[p + 3] = 255;
    } else {
      const gray = Math.round(lumB * 92 + 18);
      out[p] = gray;
      out[p + 1] = gray;
      out[p + 2] = gray;
      out[p + 3] = 255;
    }
  }
  return out;
}

function isDemoSkipped(entry) {
  return Boolean(entry && (entry.status === "skipped" || entry.skipped === true));
}

function collectDemoIssues(entry) {
  if (!entry) return [];
  if (isDemoSkipped(entry)) {
    return [entry.skipReason || "skipped: no adapter"];
  }
  const issues = Array.isArray(entry.issues) ? [...entry.issues] : [];
  const hasToken = (re) => issues.some((s) => re.test(s));

  if (entry.ready === false && !hasToken(/ready/i)) {
    issues.push("never signaled document.body.dataset.ready");
  }
  if (entry.error && !issues.includes(entry.error)) {
    issues.push(String(entry.error));
  }
  const pic = entry.picture;
  if (pic) {
    if ((pic.blankFrameCount ?? 0) > 0 && !hasToken(/blank/i)) {
      issues.push(`${pic.blankFrameCount} blank frame(s)`);
    }
    if ((pic.blackFrameCount ?? 0) > 0 && !hasToken(/black/i)) {
      issues.push(`${pic.blackFrameCount} black frame(s)`);
    }
    if ((pic.frozenFrameCount ?? 0) > 0 && !hasToken(/frozen/i)) {
      issues.push(`${pic.frozenFrameCount} frozen frame(s)`);
    }
    if ((pic.uncapturedErrorCount ?? 0) > 0 && !hasToken(/uncaptured/i)) {
      issues.push(`${pic.uncapturedErrorCount} WebGPU uncapturederror(s)`);
    }
    if (pic.ok === false && issues.length === 0) {
      issues.push("picture check failed");
    }
  }
  if (Array.isArray(entry.brokenReadouts) && entry.brokenReadouts.length > 0) {
    for (const br of entry.brokenReadouts) {
      const snippet = br?.snippet || br?.text || br?.token || "";
      const selector = br?.selector ? `${br.selector}: ` : "";
      const msg = `broken readout (${selector}${snippet})`;
      if (!issues.includes(msg)) issues.push(msg);
    }
  }
  return issues;
}

function isDemoFailing(entry) {
  if (!entry || isDemoSkipped(entry)) return false;
  if (entry.status === "fail") return true;
  if (entry.ready === false) return true;
  if (entry.error) return true;
  const pic = entry.picture;
  if (pic) {
    if ((pic.blankFrameCount ?? 0) > 0) return true;
    if ((pic.blackFrameCount ?? 0) > 0) return true;
    if ((pic.frozenFrameCount ?? 0) > 0) return true;
    if ((pic.uncapturedErrorCount ?? 0) > 0) return true;
    if (pic.ok === false) return true;
  }
  if (Array.isArray(entry.brokenReadouts) && entry.brokenReadouts.length > 0) {
    return true;
  }
  return false;
}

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

function classifyRowStatus({
  afterSkipped,
  afterFailed,
  beforeDemo,
  beforeFailed,
  diagnosticTiming,
  p95Ratio,
  p95DeltaMs,
  thresholds,
}) {
  if (afterSkipped) return "skipped";
  if (!beforeDemo) return afterFailed ? "new-failure" : "new-demo";
  if (afterFailed && !beforeFailed) return "new-failure";
  if (!afterFailed && beforeFailed) return "fixed";
  if (afterFailed && beforeFailed) return "unchanged";
  if (!diagnosticTiming && p95Ratio !== null && p95DeltaMs !== null) {
    if (p95Ratio >= thresholds.slowerRatio && p95DeltaMs >= thresholds.slowerDeltaMs) {
      return "slower";
    }
    if (p95Ratio <= thresholds.fasterRatio && p95DeltaMs <= thresholds.fasterDeltaMs) {
      return "faster";
    }
  }
  return "unchanged";
}

/**
 * Compares `before` (`main`) and `after` (PR) demo health reports into sorted
 * per-demo rows with status `new-failure | fixed | slower | faster | unchanged | skipped | new-demo`.
 */
export function compareHealth(before, after, options = {}) {
  const afterDemos = extractDemoList(after);
  const beforeDemos = extractDemoList(before);
  const hasBaseline = before !== null && before !== undefined && beforeDemos.length > 0;
  const beforeMap = new Map(beforeDemos.map((d) => [d.slug, d]));
  const gpuMode =
    options.gpuMode ||
    after?.gpuMode ||
    (after?.adapter?.software ? "software" : "hardware");
  const diagnosticTiming = gpuMode === "software";
  const thresholds = {
    slowerRatio: options.slowerRatio ?? GALLERY_THRESHOLDS.slowerRatio,
    slowerDeltaMs: options.slowerDeltaMs ?? GALLERY_THRESHOLDS.slowerDeltaMs,
    fasterRatio: options.fasterRatio ?? GALLERY_THRESHOLDS.fasterRatio,
    fasterDeltaMs: options.fasterDeltaMs ?? GALLERY_THRESHOLDS.fasterDeltaMs,
  };
  const imagePrefix = options.imagePrefix ?? "";
  const resolveBeforeImage =
    typeof options.resolveBeforeImage === "function"
      ? options.resolveBeforeImage
      : (slug) => `${imagePrefix}before/${slug}.jpg`;
  const resolveAfterImage =
    typeof options.resolveAfterImage === "function"
      ? options.resolveAfterImage
      : (slug) => `${imagePrefix}after/${slug}.jpg`;
  const pixelDiffs = options.pixelDiffs instanceof Map ? options.pixelDiffs : new Map();

  const rows = afterDemos.map((afterDemo) => {
    const slug = afterDemo.slug;
    const beforeDemo = hasBaseline ? (beforeMap.get(slug) ?? null) : null;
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

    const status = classifyRowStatus({
      afterSkipped,
      afterFailed,
      beforeDemo,
      beforeFailed,
      diagnosticTiming,
      p95Ratio,
      p95DeltaMs,
      thresholds,
    });

    const diffEntry = pixelDiffs.get(slug) ?? null;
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
      diagnosticTiming,
      beforeImage: beforeDemo ? resolveBeforeImage(slug, beforeDemo) : null,
      afterImage: afterSkipped ? null : resolveAfterImage(slug, afterDemo),
      diffImage: diffEntry?.diffImage ?? null,
      pixelDiffFraction:
        typeof diffEntry?.fraction === "number" ? roundOrNull(diffEntry.fraction, 4) : null,
    };
  });

  rows.sort((a, b) => {
    const rankDiff =
      (STATUS_SORT_ORDER[a.status] ?? 99) - (STATUS_SORT_ORDER[b.status] ?? 99);
    if (rankDiff !== 0) return rankDiff;
    if (a.slug === "flagship-room" && b.slug !== "flagship-room") return -1;
    if (b.slug === "flagship-room" && a.slug !== "flagship-room") return 1;
    if (a.status === "slower" && b.status === "slower") {
      return (b.p95Ratio ?? 0) - (a.p95Ratio ?? 0);
    }
    return a.slug.localeCompare(b.slug);
  });

  return rows;
}

/** Summarizes row counts by gallery comparison status. */
export function summarizeGalleryCounts(rows) {
  const counts = {
    total: rows.length,
    healthy: 0,
    newFailures: 0,
    slower: 0,
    fixed: 0,
    faster: 0,
    skipped: 0,
    newDemos: 0,
    unchanged: 0,
  };
  for (const row of rows) {
    if (row.status === "new-failure") counts.newFailures += 1;
    else if (row.status === "slower") counts.slower += 1;
    else if (row.status === "fixed") counts.fixed += 1;
    else if (row.status === "faster") counts.faster += 1;
    else if (row.status === "skipped") counts.skipped += 1;
    else if (row.status === "new-demo") counts.newDemos += 1;
    else counts.unchanged += 1;

    if (!row.failing && !row.skipped) counts.healthy += 1;
  }
  return counts;
}
