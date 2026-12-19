// Shared Node-side helpers for P0 shader-vs-Rust parity runners:
// loading exact Rust references via `xtask shader-parity-ref` and summarizing
// GPU-vs-Rust RGB errors without duplicating math across runners.

import { execFileSync } from "node:child_process";

/** Loads exact `f64` Rust reference JSON via `cargo run -q -p xtask -- shader-parity-ref <target>`. */
export function loadRustParityRef(repoRoot, target, extraArgs = []) {
  const stdout = execFileSync(
    "cargo",
    ["run", "-q", "-p", "xtask", "--", "shader-parity-ref", target, ...extraArgs],
    {
      cwd: repoRoot,
      encoding: "utf8",
      maxBuffer: 64 * 1024 * 1024,
    },
  );
  return JSON.parse(stdout);
}

/** Computes max abs and relative RGB error between a GPU `[r, g, b]` and Rust `[r, g, b]`. */
export function rgbError(gpu, expected) {
  let maxAbs = 0;
  let maxRel = 0;
  for (let k = 0; k < 3; k++) {
    const a = Math.abs(gpu[k] - expected[k]);
    const denom = Math.max(Math.abs(expected[k]), 1e-3);
    if (a > maxAbs) maxAbs = a;
    if (a / denom > maxRel) maxRel = a / denom;
  }
  return { maxAbs, maxRel };
}

/** Measures max abs and max rel error across an array of `[r, g, b]` pixels. */
export function gridRgbError(gpuPixels, expectedPixels) {
  let maxAbs = 0;
  let maxRel = 0;
  for (let i = 0; i < expectedPixels.length; i++) {
    const err = rgbError(gpuPixels[i], expectedPixels[i]);
    if (err.maxAbs > maxAbs) maxAbs = err.maxAbs;
    if (err.maxRel > maxRel) maxRel = err.maxRel;
  }
  return { maxAbs, maxRel, count: expectedPixels.length };
}

/** Summarizes worst abs/rel RGB error across a list of named single-point parity cases. */
export function scanNamedRgbCases(cases, renderedMap, expectedKey = "expected") {
  let maxAbs = 0;
  let maxRel = 0;
  let worstCase = null;
  const perCase = {};
  for (const c of cases) {
    if (!renderedMap || !renderedMap[c.name]) continue;
    const err = rgbError(renderedMap[c.name], c[expectedKey]);
    perCase[c.name] = { ...err, gpu: renderedMap[c.name], expected: c[expectedKey] };
    if (err.maxAbs > maxAbs) {
      maxAbs = err.maxAbs;
      worstCase = c.name;
    }
    if (err.maxRel > maxRel) maxRel = err.maxRel;
  }
  return { maxAbs, maxRel, worstCase, perCase };
}

/** Summarizes worst abs/rel RGB error across a list of named pixel-grid cases. */
export function summarizeNamedGrids(cases, renderedMap, keyFn = (c) => c.name) {
  const entries = {};
  let maxAbs = 0;
  let maxRel = 0;
  for (const c of cases) {
    const key = keyFn(c);
    if (!renderedMap || !renderedMap[key]) continue;
    const err = gridRgbError(renderedMap[key], c.expected);
    entries[key] = err;
    if (err.maxAbs > maxAbs) maxAbs = err.maxAbs;
    if (err.maxRel > maxRel) maxRel = err.maxRel;
  }
  return { maxAbs, maxRel, entries };
}

/** Computes max abs and relative error across an arbitrary-length vector `[...values]`. */
export function vecError(actual, expected) {
  let maxAbs = 0;
  let maxRel = 0;
  for (let i = 0; i < expected.length; i++) {
    const a = Math.abs(actual[i] - expected[i]);
    const denom = Math.max(Math.abs(expected[i]), 1e-3);
    if (a > maxAbs) maxAbs = a;
    if (a / denom > maxRel) maxRel = a / denom;
  }
  return { maxAbs, maxRel };
}

/** Merges two `{ maxAbs, maxRel }` error summaries by taking component-wise maxima. */
export function mergeError(a, b) {
  return { maxAbs: Math.max(a.maxAbs, b.maxAbs), maxRel: Math.max(a.maxRel, b.maxRel) };
}

/** Partitions an array of objects into a plain map keyed by `item[key]`. */
export function groupByKey(list, key) {
  const groups = {};
  for (const item of list) {
    const g = item[key];
    if (!groups[g]) groups[g] = [];
    groups[g].push(item);
  }
  return groups;
}
