// Pressure-solver CG vs SparseLu comparison table component for the status page.

import { el } from "./dom.js";

const CG_BENCH_NAME = "poisson_cg_mic0_10_cubed";
const SPARSELU_FACTOR_BENCH_NAME = "poisson_sparselu_10_cubed";
const SPARSELU_SOLVE_BENCH_NAME = "poisson_sparselu_solve_10_cubed";

/** Formats a timing in microseconds to two decimals, or an em-dash when absent. */
function formatUs(value) {
  return typeof value === "number" && Number.isFinite(value) ? value.toFixed(2) : "—";
}

/** Returns `true` when `native` contains both required 10³ pressure-solver rows. */
export function hasPressureSolverComparison(native) {
  if (!Array.isArray(native)) return false;
  return (
    native.some((r) => r && r.name === CG_BENCH_NAME)
    && native.some((r) => r && r.name === SPARSELU_FACTOR_BENCH_NAME)
  );
}

/**
 * Formats a solver's median time relative to the MIC(0) CG baseline:
 * `"N.NN× slower"` when `entryUs >= cgUs`, `"N.NN× faster"` when faster,
 * or `"—"` when either timing is missing or non-positive.
 */
export function formatPressureSolverDelta(entryUs, cgUs) {
  if (
    typeof entryUs !== "number"
    || typeof cgUs !== "number"
    || !Number.isFinite(entryUs)
    || !Number.isFinite(cgUs)
    || entryUs <= 0
    || cgUs <= 0
  ) {
    return "—";
  }
  const ratio = entryUs / cgUs;
  return ratio >= 1 ? `${ratio.toFixed(2)}× slower` : `${(1 / ratio).toFixed(2)}× faster`;
}

/**
 * Renders the 10×10×10 open-top 3D MAC grid pressure-solver comparison lede
 * and table, or `[]` when either baseline row is absent.
 */
export function renderPressureSolverTable(native, withSpacing = false) {
  if (!hasPressureSolverComparison(native)) return [];
  const cg = native.find((r) => r && r.name === CG_BENCH_NAME);
  const sparseLu = native.find((r) => r && r.name === SPARSELU_FACTOR_BENCH_NAME);
  const sparseLuSolve = native.find((r) => r && r.name === SPARSELU_SOLVE_BENCH_NAME);
  const rows = [
    { label: "Conjugate gradient (MIC(0))", entry: cg, baseline: true },
    { label: "SparseLu (factor + solve)", entry: sparseLu, baseline: false },
  ];
  if (sparseLuSolve) {
    rows.push({
      label: "SparseLu (cached solve only)",
      entry: sparseLuSolve,
      baseline: false,
    });
  }
  const speedup =
    Number.isFinite(sparseLu.medianUs)
    && Number.isFinite(cg.medianUs)
    && sparseLu.medianUs > 0
    && cg.medianUs > 0
      ? `${(sparseLu.medianUs / cg.medianUs).toFixed(2)}×`
      : "—";
  const attrs = withSpacing
    ? { class: "bench bench-pressure-solver", style: "margin-top: 1rem" }
    : { class: "bench bench-pressure-solver" };
  return [
    el(
      "p",
      { class: "section-lede" },
      `Pressure solve comparison (10×10×10 open-top 3D MAC grid): preconditioned conjugate gradient (MIC(0)) is ${speedup} faster than SparseLu factor + solve.`,
    ),
    el(
      "table",
      attrs,
      el(
        "thead",
        {},
        el(
          "tr",
          {},
          el("th", {}, "Pressure solver"),
          el("th", { class: "num" }, "Median (µs)"),
          el("th", { class: "num" }, "95th Percentile (µs)"),
          el("th", { class: "num" }, "vs CG"),
        ),
      ),
      el(
        "tbody",
        {},
        rows.map(({ label, entry, baseline }) =>
          el(
            "tr",
            {},
            el("td", {}, label),
            el("td", { class: "num" }, formatUs(entry.medianUs)),
            el("td", { class: "num" }, formatUs(entry.p95Us)),
            el(
              "td",
              { class: "num" },
              baseline ? "1.00× (baseline)" : formatPressureSolverDelta(entry.medianUs, cg.medianUs),
            ),
          ),
        ),
      ),
    ),
  ];
}
