// "Benchmarks": execution times for critical engine paths, degrading to an
// inline note when bench.json cannot be fetched or parsed.

import { el } from "./dom.js";
import { renderSectionIntro } from "./section-intro.js";

function isBenchEntry(entry) {
  return (
    entry !== null &&
    typeof entry === "object" &&
    typeof entry.name === "string" &&
    Number.isFinite(entry.medianUs) &&
    Number.isFinite(entry.p95Us)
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

function renderBenchTable(bench) {
  return el(
    "table",
    { class: "bench" },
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
    el("tbody", {}, bench.map(renderBenchRow)),
  );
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
