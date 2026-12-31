// "Benchmarks": execution times for critical engine paths, degrading to an
// inline note when bench.json cannot be fetched or parsed.

import { isColdLoadEntry, renderColdLoadTable } from "./cold-load-table.js";
import { el } from "./dom.js";
import {
  hasPressureSolverComparison,
  renderPressureSolverTable,
} from "./pressure-solver-table.js";
import { renderSectionIntro } from "./section-intro.js";

export { isColdLoadEntry };

/** Returns `true` when the status page URL focuses the Benchmarks section first. */
export function shouldFocusBenchmarks(search = "", hash = "") {
  const params = new URLSearchParams(typeof search === "string" ? search : "");
  const view = (params.get("view") ?? "").trim().toLowerCase();
  if (view === "benchmarks") return true;
  return String(hash ?? "").trim().toLowerCase() === "#benchmarks";
}

/** Returns `true` when `entry` is a browser-measured demo timing row. */
export function isBrowserDemoEntry(entry) {
  if (entry === null || typeof entry !== "object") return false;
  if (entry.kind === "cold-load") return false;
  return (
    entry.kind === "browser-demo"
    || (typeof entry.slug === "string" && entry.slug.length > 0 && Number.isFinite(entry.stepP50))
    || (typeof entry.stepP50 === "number" && Number.isFinite(entry.stepP50))
  );
}

/** Validates a native microbenchmark entry shape. */
function isNativeBenchEntry(entry) {
  return (
    entry !== null
    && typeof entry === "object"
    && typeof entry.name === "string"
    && Number.isFinite(entry.medianUs)
    && Number.isFinite(entry.p95Us)
  );
}

/** Validates either a native benchmark entry, a browser-demo timing entry, or a cold-load row. */
export function isBenchEntry(entry) {
  if (isColdLoadEntry(entry)) return true;
  if (!isNativeBenchEntry(entry)) return false;
  if (!isBrowserDemoEntry(entry)) return true;
  return (
    Number.isFinite(entry.stepP50)
    && Number.isFinite(entry.stepP99)
    && Number.isFinite(entry.encodeP50)
    && Number.isFinite(entry.encodeP99)
  );
}

/**
 * Fetch and parse `bench.json`. Returns the benchmark array on success,
 * or `null` when the request, status, JSON parse, or payload shape fails.
 */
export async function loadBench(url = "bench.json", fetchFn = fetch) {
  try {
    const res = await fetchFn(url, { cache: "no-store" });
    if (!res || !res.ok) return null;
    const data = await res.json();
    if (!Array.isArray(data) || !data.every(isBenchEntry)) return null;
    return data;
  } catch {
    return null;
  }
}

function renderBenchRow(result) {
  return el(
    "tr",
    {},
    el("td", {}, result.name),
    el("td", { class: "num" }, result.medianUs),
    el("td", { class: "num" }, result.p95Us),
  );
}

/** Splits benchmark entries into native microbenchmarks, browser demo rows, and cold-load rows. */
export function partitionBenchEntries(bench) {
  const native = [];
  const demos = [];
  const coldLoad = [];
  for (const entry of bench) {
    if (isColdLoadEntry(entry)) {
      coldLoad.push(entry);
    } else if (isBrowserDemoEntry(entry)) {
      demos.push(entry);
    } else {
      native.push(entry);
    }
  }
  return { native, demos, coldLoad };
}

/** Extracts the base demo slug and variant (`"scalar"` or `"simd"`) for a demo row. */
function demoIdentity(entry) {
  if (typeof entry.slug === "string" && entry.slug.length > 0) {
    const variant = entry.variant === "simd" ? "simd" : "scalar";
    return { slug: entry.slug, variant };
  }
  const simdSuffix = " (SIMD)";
  if (entry.name.endsWith(simdSuffix)) {
    return { slug: entry.name.slice(0, -simdSuffix.length), variant: "simd" };
  }
  return { slug: entry.name, variant: "scalar" };
}

/**
 * Pairs scalar and SIMD browser rows per demo slug so each demo renders as one
 * row with side-by-side SIMD vs scalar columns.
 */
export function groupDemoVariants(demos) {
  const bySlug = new Map();
  for (const entry of demos) {
    const { slug, variant } = demoIdentity(entry);
    if (!bySlug.has(slug)) {
      bySlug.set(slug, { slug, scalar: null, simd: null });
    }
    bySlug.get(slug)[variant] = entry;
  }
  return [...bySlug.values()];
}

/** Formats a millisecond timing to 2 decimal places, or `—` when absent. */
export function formatMs(value) {
  return typeof value === "number" && Number.isFinite(value) ? value.toFixed(2) : "—";
}

/** Formats a subject-to-reference ratio, or `—` when absent. */
export function formatRatio(value) {
  return typeof value === "number" && Number.isFinite(value) ? `${value.toFixed(2)}×` : "—";
}

/** Formats scalar-over-SIMD speedup, or `—` when either side is missing/zero. */
export function formatSpeedup(scalarMs, simdMs) {
  if (
    typeof scalarMs !== "number"
    || typeof simdMs !== "number"
    || !Number.isFinite(scalarMs)
    || !Number.isFinite(simdMs)
    || scalarMs <= 0
    || simdMs <= 0
  ) {
    return "—";
  }
  return `${(scalarMs / simdMs).toFixed(2)}×`;
}

/** Summarizes a demo's recorded history array into a short label (or em-dash). */
export function formatHistorySummary(history) {
  if (!Array.isArray(history) || history.length === 0) return "—";
  const count = history.length;
  const first = history[0];
  const last = history[count - 1];
  const label = count === 1 ? "1 run" : `${count} runs`;
  if (count >= 2 && Number.isFinite(first?.ratio) && Number.isFinite(last?.ratio)) {
    return `${label} (${formatRatio(first.ratio)} → ${formatRatio(last.ratio)})`;
  }
  return `${label} (${formatRatio(last?.ratio)})`;
}

function renderHistoryCell(history) {
  if (!Array.isArray(history) || history.length === 0) {
    return el("td", { class: "num" }, "—");
  }
  const items = history.map((snap) =>
    el(
      "li",
      {},
      `${snap.recordedAt ?? "run"}: frame ${formatMs(snap.frameP50)} ms, step ${formatMs(snap.stepP50)} ms, ratio ${formatRatio(snap.ratio)}`,
    ),
  );
  return el(
    "td",
    {},
    el(
      "details",
      { class: "bench-history" },
      el("summary", {}, formatHistorySummary(history)),
      el("ul", {}, items),
    ),
  );
}

function renderDemoRow(group) {
  const primary = group.simd ?? group.scalar;
  const frameP50 = primary?.frameP50 ?? primary?.p50 ?? (primary ? primary.medianUs / 1000 : null);
  const frameP99 = primary?.frameP99 ?? primary?.p99 ?? (primary ? primary.p95Us / 1000 : null);
  const scalarFrameP50 = group.scalar ? (group.scalar.frameP50 ?? group.scalar.p50 ?? group.scalar.medianUs / 1000) : null;
  const simdFrameP50 = group.simd ? (group.simd.frameP50 ?? group.simd.p50 ?? group.simd.medianUs / 1000) : null;
  const history = Array.isArray(primary?.history) ? primary.history : [];
  return el(
    "tr",
    {},
    el("td", {}, group.slug),
    el("td", { class: "num" }, formatMs(primary?.stepP50)),
    el("td", { class: "num" }, formatMs(primary?.stepP99)),
    el("td", { class: "num" }, formatMs(primary?.encodeP50)),
    el("td", { class: "num" }, formatMs(primary?.encodeP99)),
    el("td", { class: "num" }, formatMs(frameP50)),
    el("td", { class: "num" }, formatMs(frameP99)),
    el("td", { class: "num" }, formatMs(scalarFrameP50)),
    el("td", { class: "num" }, formatMs(simdFrameP50)),
    el("td", { class: "num" }, formatSpeedup(scalarFrameP50, simdFrameP50)),
    el("td", { class: "num" }, formatRatio(primary?.ratio)),
    renderHistoryCell(history),
  );
}

function renderDemoTable(demos) {
  const groups = groupDemoVariants(demos);
  const envRow = demos.find((d) => d.browser || d.machine);
  const parts = [];
  if (envRow) {
    const meta = [envRow.browser, envRow.machine].filter(Boolean).join(" · ");
    parts.push(el("p", { class: "section-lede" }, `Browser WebAssembly timings (${meta}).`));
  }
  parts.push(
    el(
      "table",
      { class: "bench bench-demos" },
      el(
        "thead",
        {},
        el(
          "tr",
          {},
          el("th", {}, "Demo"),
          el("th", { class: "num" }, "Step p50 (ms)"),
          el("th", { class: "num" }, "Step p99 (ms)"),
          el("th", { class: "num" }, "Encode p50 (ms)"),
          el("th", { class: "num" }, "Encode p99 (ms)"),
          el("th", { class: "num" }, "Frame p50 (ms)"),
          el("th", { class: "num" }, "Frame p99 (ms)"),
          el("th", { class: "num" }, "Scalar p50 (ms)"),
          el("th", { class: "num" }, "SIMD p50 (ms)"),
          el("th", { class: "num" }, "SIMD speedup"),
          el("th", { class: "num" }, "Ref ratio"),
          el("th", {}, "History"),
        ),
      ),
      el("tbody", {}, groups.map(renderDemoRow)),
    ),
  );
  return parts;
}

function renderNativeTable(native, withSpacing) {
  const attrs = withSpacing ? { class: "bench", style: "margin-top: 1rem" } : { class: "bench" };
  return el(
    "table",
    attrs,
    el(
      "thead",
      {},
      el(
        "tr",
        {},
        el("th", {}, "Benchmark"),
        el("th", { class: "num" }, "Median (µs)"),
        el("th", { class: "num" }, "95th Percentile (µs)"),
      ),
    ),
    el("tbody", {}, native.map(renderBenchRow)),
  );
}

function renderBenchTable(bench) {
  const { native, demos, coldLoad } = partitionBenchEntries(bench);
  const hasPressure = hasPressureSolverComparison(native);
  if (demos.length === 0 && coldLoad.length === 0 && !hasPressure) {
    return renderNativeTable(native, false);
  }
  const nodes = [];
  if (coldLoad.length > 0) {
    nodes.push(...renderColdLoadTable(coldLoad, false));
  }
  if (demos.length > 0) {
    nodes.push(...renderDemoTable(demos));
  }
  if (hasPressure) {
    nodes.push(...renderPressureSolverTable(native, nodes.length > 0));
  }
  if (native.length > 0) {
    nodes.push(renderNativeTable(native, nodes.length > 0));
  }
  return el("div", {}, nodes);
}

export function renderBench(bench) {
  const intro = renderSectionIntro(
    "benchmarks",
    "Benchmarks",
    "Execution time for critical engine paths, measured on deploy.",
  );

  if (!Array.isArray(bench)) {
    return [intro, el("p", { class: "empty" }, "Benchmarks unavailable.")];
  }

  if (!bench.length) return [];

  return [intro, renderBenchTable(bench)];
}
