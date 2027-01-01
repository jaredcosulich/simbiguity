// Pure statistical summaries, interleaved ratio calculation, repeatability
// spread, and canonical bench.json entry builders for browser benchmarks.

/** Nearest-rank p-quantile (`p` clamped to 0..1), matching Rust `timing::quantile`. */
export function nearestRankQuantile(values, p) {
  if (!Array.isArray(values) || values.length === 0 || !Number.isFinite(p)) return 0;
  const finite = values.filter((v) => typeof v === "number" && Number.isFinite(v) && v >= 0);
  if (finite.length === 0) return 0;
  const sorted = [...finite].sort((a, b) => a - b);
  const clamped = Math.min(1, Math.max(0, p));
  const rank = Math.min(sorted.length, Math.max(1, Math.ceil(clamped * sorted.length)));
  return sorted[rank - 1];
}

/** Exact arithmetic median of finite non-negative numbers (0 when empty). */
export function median(values) {
  if (!Array.isArray(values) || values.length === 0) return 0;
  const finite = values.filter((v) => typeof v === "number" && Number.isFinite(v) && v >= 0);
  if (finite.length === 0) return 0;
  const sorted = [...finite].sort((a, b) => a - b);
  const mid = Math.floor(sorted.length / 2);
  return sorted.length % 2 === 1 ? sorted[mid] : 0.5 * (sorted[mid - 1] + sorted[mid]);
}

/** Summarises raw millisecond samples into `{ count, p50, p95, p99, max }`. */
export function summarizeSamples(values) {
  const finite = Array.isArray(values)
    ? values.filter((v) => typeof v === "number" && Number.isFinite(v) && v >= 0)
    : [];
  if (finite.length === 0) {
    return { count: 0, p50: 0, p95: 0, p99: 0, max: 0 };
  }
  const sorted = [...finite].sort((a, b) => a - b);
  return {
    count: sorted.length,
    p50: median(sorted),
    p95: nearestRankQuantile(sorted, 0.95),
    p99: nearestRankQuantile(sorted, 0.99),
    max: sorted[sorted.length - 1],
  };
}

/**
 * Computes sorted per-round `subject_ms / reference_ms` ratios across paired
 * interleaved rounds, flooring each duration at 1 microsecond (0.001 ms) so
 * coarse browser timers never divide by zero.
 */
export function computeInterleavedRatio(subjectMsSamples, referenceMsSamples) {
  const len = Math.min(
    Array.isArray(subjectMsSamples) ? subjectMsSamples.length : 0,
    Array.isArray(referenceMsSamples) ? referenceMsSamples.length : 0,
  );
  if (len === 0) {
    throw new Error("interleaved ratio requires at least one paired sample");
  }
  const ratios = [];
  const subjects = [];
  const refs = [];
  for (let i = 0; i < len; i++) {
    const s = subjectMsSamples[i];
    const r = referenceMsSamples[i];
    if (!Number.isFinite(s) || s < 0 || !Number.isFinite(r) || r < 0) {
      throw new Error(`non-finite or negative sample at round ${i}: subject=${s}, ref=${r}`);
    }
    const safeS = Math.max(s, 0.001);
    const safeR = Math.max(r, 0.001);
    ratios.push(safeS / safeR);
    subjects.push(s);
    refs.push(r);
  }
  ratios.sort((a, b) => a - b);
  return {
    ratios,
    medianRatio: median(ratios),
    minRatio: ratios[0],
    maxRatio: ratios[ratios.length - 1],
    medianSubjectMs: median(subjects),
    medianReferenceMs: median(refs),
  };
}

/** Computes `(max - min) / median * 100` percentage spread across repeated p50 runs. */
export function computeRepeatabilitySpreadPct(p50Runs) {
  if (!Array.isArray(p50Runs) || p50Runs.length < 2) {
    throw new Error("repeatability requires at least 2 runs");
  }
  for (const v of p50Runs) {
    if (typeof v !== "number" || !Number.isFinite(v) || v <= 0) {
      throw new Error(`repeatability runs must be finite positive numbers, got ${v}`);
    }
  }
  const sorted = [...p50Runs].sort((a, b) => a - b);
  const med = median(sorted);
  return ((sorted[sorted.length - 1] - sorted[0]) / med) * 100;
}

function round(n, decimals = 4) {
  if (typeof n !== "number" || !Number.isFinite(n)) return 0;
  const factor = 10 ** decimals;
  return Math.round(n * factor) / factor;
}

/**
 * Chooses the best available per-frame duration samples from a browser probe
 * snapshot: measured rAF frame costs, falling back to rAF intervals, or
 * synthesized `step + encode` totals for static/settled demos without an rAF loop.
 */
export function deriveFrameSamples(snapshot) {
  if (!snapshot || typeof snapshot !== "object") return [];
  if (Array.isArray(snapshot.frameCosts) && snapshot.frameCosts.length > 0) {
    return snapshot.frameCosts;
  }
  if (Array.isArray(snapshot.frameIntervals) && snapshot.frameIntervals.length > 0) {
    return snapshot.frameIntervals;
  }
  const steps = Array.isArray(snapshot.stepSamples) ? snapshot.stepSamples : [];
  const encodes = Array.isArray(snapshot.encodeSamples) ? snapshot.encodeSamples : [];
  const n = Math.max(steps.length, encodes.length);
  const combined = [];
  for (let i = 0; i < n; i++) {
    combined.push((steps[i] ?? 0) + (encodes[i] ?? 0));
  }
  return combined;
}

/**
 * Extracts total frame-to-frame interval samples from a browser probe snapshot,
 * preserving `frameIntervals` independently of `frameCosts` and falling back
 * to `deriveFrameSamples` only for static demos that schedule no rAF loop.
 */
export function deriveIntervalSamples(snapshot) {
  if (!snapshot || typeof snapshot !== "object") return [];
  if (Array.isArray(snapshot.frameIntervals) && snapshot.frameIntervals.length > 0) {
    return snapshot.frameIntervals;
  }
  return deriveFrameSamples(snapshot);
}

/** Builds one canonical browser-demo entry for `site/status/bench.json`. */
export function buildDemoEntry({
  slug,
  variant,
  step,
  encode,
  frame,
  interval = null,
  gpu = null,
  giGpu = null,
  giStageMs = null,
  giRefit = null,
  ratio,
  referenceMs,
  browser,
  machine,
  partial = false,
  recordedAt = new Date().toISOString(),
}) {
  const isSimd = variant === "simd";
  const name = isSimd ? `${slug} (SIMD)` : slug;
  const frameStats = frame ?? { count: 0, p50: 0, p95: 0, p99: 0, max: 0 };
  const intervalStats = interval && interval.count > 0 ? interval : frameStats;
  const stepStats = step ?? { count: 0, p50: 0, p95: 0, p99: 0, max: 0 };
  const encodeStats = encode ?? { count: 0, p50: 0, p95: 0, p99: 0, max: 0 };
  const gpuStats = gpu && gpu.count > 0 ? gpu : null;
  const giGpuStats = giGpu && giGpu.count > 0 ? giGpu : null;
  const giRefitStats = giRefit && giRefit.count > 0 ? giRefit : null;
  const stageBreakdown =
    giStageMs && typeof giStageMs === "object"
      ? {
          probesMs: round(giStageMs.probesMs, 4),
          restirMs: round(giStageMs.restirMs, 4),
          denoiseMs: round(giStageMs.denoiseMs, 4),
          upsampleMs: round(giStageMs.upsampleMs ?? 0, 4),
          totalMs: round(giStageMs.totalMs, 4),
        }
      : null;
  return {
    kind: "browser-demo",
    ...(partial ? { partial: true } : {}),
    slug,
    variant: isSimd ? "simd" : "scalar",
    name,
    medianUs: round(frameStats.p50 * 1000, 3),
    p95Us: round(frameStats.p95 * 1000, 3),
    stepP50: round(stepStats.p50, 4),
    stepP95: round(stepStats.p95, 4),
    stepP99: round(stepStats.p99, 4),
    stepMax: round(stepStats.max, 4),
    encodeP50: round(encodeStats.p50, 4),
    encodeP95: round(encodeStats.p95, 4),
    encodeP99: round(encodeStats.p99, 4),
    encodeMax: round(encodeStats.max, 4),
    frameP50: round(frameStats.p50, 4),
    frameP95: round(frameStats.p95, 4),
    frameP99: round(frameStats.p99, 4),
    frameMax: round(frameStats.max, 4),
    intervalP50: round(intervalStats.p50, 4),
    intervalP95: round(intervalStats.p95, 4),
    intervalP99: round(intervalStats.p99, 4),
    intervalMax: round(intervalStats.max, 4),
    gpuP50: gpuStats ? round(gpuStats.p50, 4) : null,
    gpuP95: gpuStats ? round(gpuStats.p95, 4) : null,
    gpuP99: gpuStats ? round(gpuStats.p99, 4) : null,
    gpuMax: gpuStats ? round(gpuStats.max, 4) : null,
    giGpuP50: giGpuStats ? round(giGpuStats.p50, 4) : null,
    giGpuP95: giGpuStats ? round(giGpuStats.p95, 4) : null,
    giGpuMax: giGpuStats ? round(giGpuStats.max, 4) : null,
    giStageMs: stageBreakdown,
    giRefitP50: giRefitStats ? round(giRefitStats.p50, 4) : null,
    p50: round(frameStats.p50, 4),
    p95: round(frameStats.p95, 4),
    p99: round(frameStats.p99, 4),
    max: round(frameStats.max, 4),
    ratio: round(ratio, 4),
    referenceMs: round(referenceMs, 4),
    browser,
    machine,
    recordedAt,
  };
}

/** Formats per-variant step/encode timing rows and scalar-vs-SIMD ratios. */
export function formatVariantSplitTable(entries) {
  if (!Array.isArray(entries) || entries.length === 0) return "";
  const lines = [];
  const bySlug = new Map();
  for (const row of entries) {
    if (!row || typeof row !== "object") continue;
    lines.push(
      `${row.slug} [${row.variant}]: step=${Number(row.stepP50 ?? 0).toFixed(2)}ms encode=${Number(row.encodeP50 ?? 0).toFixed(2)}ms frame=${Number(row.frameP50 ?? 0).toFixed(2)}ms ratio=${Number(row.ratio ?? 0).toFixed(2)} ref=${Number(row.referenceMs ?? 0).toFixed(2)}ms`,
    );
    if (!bySlug.has(row.slug)) bySlug.set(row.slug, {});
    bySlug.get(row.slug)[row.variant] = row;
  }
  for (const [slug, pair] of bySlug.entries()) {
    const scalarStep = pair.scalar?.stepP50;
    const simdStep = pair.simd?.stepP50;
    if (Number.isFinite(scalarStep) && scalarStep > 0 && Number.isFinite(simdStep)) {
      const simdOverScalar = simdStep / scalarStep;
      lines.push(
        `${slug} [simd/scalar step]: ${simdOverScalar.toFixed(3)}x (${simdStep.toFixed(2)}ms / ${scalarStep.toFixed(2)}ms)`,
      );
    }
  }
  return lines.join("\n");
}
