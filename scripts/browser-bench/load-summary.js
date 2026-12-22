// Pure summarisation, comparison, ASCII table formatting, and RGBA pixel-diff
// helpers for the `--mode load` cold-load critical-path benchmark.

export const DEFAULT_LATENCY_MS = 40;
export const DEFAULT_DOWNLOAD_BYTES_PER_SEC = Math.round(2.5 * 1024 * 1024);
export const NAMED_LOAD_DEMOS = Object.freeze([
  "glaciers",
  "dunes",
  "walk",
  "flagship-room",
  "landscape",
]);
export const STILL_PARITY_DEMOS = Object.freeze(["glaciers", "dunes"]);

export function round2(n) {
  return Number.isFinite(n) ? Math.round(n * 100) / 100 : null;
}

function median(values) {
  const nums = values.filter((v) => typeof v === "number" && Number.isFinite(v)).sort((a, b) => a - b);
  if (nums.length === 0) return null;
  const mid = Math.floor(nums.length / 2);
  return nums.length % 2 === 1 ? nums[mid] : (nums[mid - 1] + nums[mid]) / 2;
}

function overlapSpan(aStart, aEnd, bStart, bEnd) {
  if (
    !Number.isFinite(aStart) || !Number.isFinite(aEnd)
    || !Number.isFinite(bStart) || !Number.isFinite(bEnd)
  ) {
    return 0;
  }
  return Math.max(0, Math.min(aEnd, bEnd) - Math.max(aStart, bStart));
}

function estimateWaveCount(resources, htmlEnd, gapMs) {
  const starts = resources
    .map((r) => r.startTime)
    .filter((t) => typeof t === "number" && Number.isFinite(t))
    .sort((a, b) => a - b);
  if (starts.length === 0) return Number.isFinite(htmlEnd) ? 1 : 0;
  const threshold = Math.max(10, gapMs);
  let waves = Number.isFinite(htmlEnd) ? 1 : 0;
  let lastWaveStart = starts[0] - threshold - 1;
  for (const t of starts) {
    if (t - lastWaveStart >= threshold) {
      waves += 1;
      lastWaveStart = t;
    }
  }
  return waves;
}

/**
 * Pure summariser over recorded navigation/resource timing entries, performance
 * marks, ready timestamp, and console warning count.
 */
export function summarizeLoadEntries({
  nav = null,
  resources = [],
  marks = {},
  readyMs = null,
  unusedPreloadWarnings = 0,
  cdpBytes = null,
  latencyMs = DEFAULT_LATENCY_MS,
} = {}) {
  const htmlEnd = Number.isFinite(nav?.responseEnd) ? nav.responseEnd : null;
  const jsEntries = resources.filter((r) => /\.m?js(?:[?#]|$)/i.test(String(r.name ?? "")));
  const wasmEntries = resources.filter((r) => /\.wasm(?:[?#]|$)/i.test(String(r.name ?? "")));
  const shaderEntries = resources.filter((r) =>
    /\/shaders\/.*\.(?:vert|frag)(?:[?#]|$)/i.test(String(r.name ?? ""))
    || /\.(?:vert|frag)(?:[?#]|$)/i.test(String(r.name ?? "")),
  );

  const graphEnd = jsEntries.length > 0
    ? Math.max(...jsEntries.map((r) => Number(r.responseEnd ?? 0)))
    : null;
  const wasmStart = wasmEntries.length > 0
    ? Math.min(...wasmEntries.map((r) => Number(r.startTime ?? Infinity)))
    : null;
  const wasmEnd = wasmEntries.length > 0
    ? Math.max(...wasmEntries.map((r) => Number(r.responseEnd ?? 0)))
    : null;
  const shaderStart = shaderEntries.length > 0
    ? Math.min(...shaderEntries.map((r) => Number(r.startTime ?? Infinity)))
    : null;
  const shaderEnd = shaderEntries.length > 0
    ? Math.max(...shaderEntries.map((r) => Number(r.responseEnd ?? 0)))
    : null;

  const mainMark = Number.isFinite(marks["simbiguity:main"]) ? marks["simbiguity:main"] : null;
  const earlyStartMark = Number.isFinite(marks["simbiguity:early-start"])
    ? marks["simbiguity:early-start"]
    : null;
  const flagshipFirst = Number.isFinite(marks["flagship:first-picture"])
    ? marks["flagship:first-picture"]
    : null;
  const firstPicture = flagshipFirst ?? (Number.isFinite(readyMs) ? readyMs : null);

  let timingBytes = 0;
  if (nav) {
    timingBytes += nav.transferSize > 0 ? nav.transferSize : (nav.encodedBodySize || 0);
  }
  for (const r of resources) {
    timingBytes += r.transferSize > 0 ? r.transferSize : (r.encodedBodySize || 0);
  }
  const bytes = Number.isFinite(cdpBytes) && cdpBytes > 0 ? Math.round(cdpBytes) : Math.round(timingBytes);

  const wasmStartAfterHtmlMs =
    wasmStart !== null && htmlEnd !== null ? Math.max(0, wasmStart - htmlEnd) : null;
  const wasmOverlapMs = overlapSpan(wasmStart, wasmEnd, htmlEnd, graphEnd);
  const shaderRefEnd = Math.max(graphEnd ?? 0, wasmEnd ?? 0);
  const shaderOverlapMs =
    shaderStart !== null && shaderEnd !== null && htmlEnd !== null && shaderRefEnd > htmlEnd
      ? overlapSpan(shaderStart, shaderEnd, htmlEnd, shaderRefEnd)
      : 0;
  const waveGap = latencyMs > 0 ? latencyMs * 0.5 : 15;
  const estimatedRoundTrips = estimateWaveCount(resources, htmlEnd, waveGap);

  const warnings = Math.max(0, Number(unusedPreloadWarnings || 0));
  const flags = [];
  if (warnings > 0) flags.push("unused-preload");
  if (firstPicture === null) flags.push("no-ready-signal");

  return {
    htmlEnd: round2(htmlEnd),
    graphEnd: round2(graphEnd),
    mainMark: round2(mainMark),
    earlyStartMark: round2(earlyStartMark),
    wasmStart: round2(wasmStart),
    wasmEnd: round2(wasmEnd),
    wasmCount: wasmEntries.length,
    shaderStart: round2(shaderStart),
    shaderEnd: round2(shaderEnd),
    shaderCount: shaderEntries.length,
    firstPicture: round2(firstPicture),
    bytes,
    unusedPreloadWarnings: warnings,
    wasmStartAfterHtmlMs: round2(wasmStartAfterHtmlMs),
    wasmOverlapMs: round2(wasmOverlapMs),
    shaderOverlapMs: round2(shaderOverlapMs),
    estimatedRoundTrips,
    flags,
  };
}

/** Computes aggregate medians, reduction percentages, and flags across demo results. */
export function summarizeLoadComparison(demos, { latencyMs = DEFAULT_LATENCY_MS } = {}) {
  const withReady = demos.filter(
    (d) => Number.isFinite(d.before?.firstPicture) && Number.isFinite(d.after?.firstPicture),
  );
  const medianBeforeMs = median(withReady.map((d) => d.before.firstPicture));
  const medianAfterMs = median(withReady.map((d) => d.after.firstPicture));
  const medianReductionPct =
    medianBeforeMs && medianBeforeMs > 0 && medianAfterMs !== null
      ? ((medianBeforeMs - medianAfterMs) / medianBeforeMs) * 100
      : null;

  const perDemoReductions = withReady
    .filter((d) => d.before.firstPicture > 0)
    .map((d) => ((d.before.firstPicture - d.after.firstPicture) / d.before.firstPicture) * 100);
  const medianPerDemoReductionPct = median(perDemoReductions);

  const totalUnusedPreloadWarnings = demos.reduce(
    (sum, d) => sum + Number(d.after?.unusedPreloadWarnings ?? 0),
    0,
  );
  const bytesGrowths = demos
    .filter((d) => Number.isFinite(d.before?.bytes) && d.before.bytes > 0 && Number.isFinite(d.after?.bytes))
    .map((d) => ((d.after.bytes - d.before.bytes) / d.before.bytes) * 100);
  const maxBytesGrowthPct = bytesGrowths.length > 0 ? Math.max(...bytesGrowths) : 0;

  const bySlug = new Map(demos.map((d) => [d.slug, d]));
  const named = {};
  for (const slug of NAMED_LOAD_DEMOS) {
    const row = bySlug.get(slug);
    if (row) {
      named[slug] = {
        beforeMs: row.before?.firstPicture ?? null,
        afterMs: row.after?.firstPicture ?? null,
        wasmStartAfterHtmlMs: row.after?.wasmStartAfterHtmlMs ?? null,
        bytesGrowthPct: row.bytesGrowthPct ?? null,
        unusedPreloadWarnings: row.after?.unusedPreloadWarnings ?? 0,
      };
    }
  }

  return {
    latencyMs,
    demosMeasured: demos.length,
    demosWithReadySignal: withReady.length,
    medianBeforeMs: round2(medianBeforeMs),
    medianAfterMs: round2(medianAfterMs),
    medianReductionPct: round2(medianReductionPct),
    medianPerDemoReductionPct: round2(medianPerDemoReductionPct),
    totalUnusedPreloadWarnings,
    maxBytesGrowthPct: round2(maxBytesGrowthPct),
    named,
  };
}

/** Formats a compact ASCII before/after summary table for stdout. */
export function formatLoadTable(report) {
  const lines = [];
  lines.push(
    `Cold-load critical path (latency=${report.config.latencyMs}ms, download=${Math.round(report.config.downloadBytesPerSec / 1024)}KB/s)`,
  );
  lines.push(
    `${"demo".padEnd(22)} ${"before".padStart(8)} ${"after".padStart(8)} ${"delta".padStart(8)} ${"wasm@".padStart(7)} ${"bytes%".padStart(7)} ${"warn".padStart(5)}`,
  );
  lines.push("-".repeat(71));
  for (const d of report.demos) {
    const b = d.before?.firstPicture != null ? `${d.before.firstPicture.toFixed(0)}ms` : "n/a";
    const a = d.after?.firstPicture != null ? `${d.after.firstPicture.toFixed(0)}ms` : "n/a";
    const delta = d.deltaMs != null ? `${d.deltaMs >= 0 ? "-" : "+"}${Math.abs(d.deltaMs).toFixed(0)}ms` : "n/a";
    const wasm = d.after?.wasmStartAfterHtmlMs != null ? `${d.after.wasmStartAfterHtmlMs.toFixed(0)}ms` : "n/a";
    const bg = d.bytesGrowthPct != null ? `${d.bytesGrowthPct >= 0 ? "+" : ""}${d.bytesGrowthPct.toFixed(1)}%` : "n/a";
    const warn = String(d.after?.unusedPreloadWarnings ?? 0);
    lines.push(
      `${d.slug.padEnd(22)} ${b.padStart(8)} ${a.padStart(8)} ${delta.padStart(8)} ${wasm.padStart(7)} ${bg.padStart(7)} ${warn.padStart(5)}`,
    );
  }
  const s = report.summary;
  lines.push("-".repeat(71));
  lines.push(
    `Median (${s.demosWithReadySignal}/${s.demosMeasured} ready): before=${s.medianBeforeMs ?? "n/a"}ms after=${s.medianAfterMs ?? "n/a"}ms reduction=${s.medianReductionPct ?? "n/a"}% unusedWarnings=${s.totalUnusedPreloadWarnings} maxBytesGrowth=${s.maxBytesGrowthPct ?? 0}%`,
  );
  return lines.join("\n");
}

/** Counts differing RGBA pixels between two captured still frames, or compares hashes. */
export function diffRgbaPixels(a, b) {
  if (!a || !b) return a?.hash === b?.hash ? 0 : -1;
  if (a.buf && b.buf) {
    if (a.buf.length !== b.buf.length) return -1;
    let diff = 0;
    for (let i = 0; i < a.buf.length; i += 4) {
      if (
        a.buf[i] !== b.buf[i]
        || a.buf[i + 1] !== b.buf[i + 1]
        || a.buf[i + 2] !== b.buf[i + 2]
        || a.buf[i + 3] !== b.buf[i + 3]
      ) {
        diff += 1;
      }
    }
    return diff;
  }
  return a.hash === b.hash ? 0 : 1;
}
