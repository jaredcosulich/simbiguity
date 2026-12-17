---
title: "perf -- Measure every demo's speed in the browser: per-demo step, encode and frame time gated by ratio budgets"
mode: backend
createdAt: "2026-12-17T14:08:15Z"
prefix: "perf"
source: manual
---

## Summary

Measure simulation speed where it matters: in the browser, in WebAssembly, per demo. Every number we have today comes from native builds (`xtask bench` runs on the host CPU at the size-optimised release profile), or from real-time tests that record only pass/fail. `site/status/bench.json` has 28 rows and no per-demo frame timing, and `site/js/frame-pacer.js` measures frame cost in the browser but nothing records or gates it. Without browser numbers the other performance plans cannot show their gains or catch regressions. This plan builds that measurement.

## Key Decisions

- A headless-Chrome harness opens each demo with a fixed seed, camera and duration, and records per frame: simulation step time, scene encode time, GPU frame time (timer queries where available) and total frame interval, as p50/p95/p99/max.
- Run both the `.wasm` and `.simd.wasm` builds, and record the browser and machine, so results compare across runs.
- Gate with ratios, following the project's timing rule: each demo's step cost is timed against a fixed reference WASM loop in the same page, and a regression past the stored ratio fails. Absolute 16.7 ms targets stay advisory.
- Publish per-demo rows on the status page next to the existing bench section, with history.

## Implementation

### 1. In-page probes

**File**: `site/js/frame-pacer.js`

Split timing into step, encode and GPU; expose results for the harness.

### 2. Harness

**New file**: `xtask/src/browser_bench.rs`

Drive headless Chrome across the demo list, collect results into `site/status/bench.json`, compare against ratio budgets.

### 3. Budgets and status page

**File**: `site/status/bench-section.js`

Per-demo table with p50/p99 and SIMD vs scalar.

## Reused existing code

- `site/js/frame-pacer.js` (per-frame histograms)
- `xtask/src/bench.rs`, `xtask/src/bench_fixtures.rs` (bench output format, retry logic)
- `crates/simbiguity-core/src/timing.rs` (`measure_interleaved_ratio`, `check_ratio_budget` approach)
- `site/js/home/featured.js` (demo list)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `browser_bench_covers_every_demo` | 0 | — | target | demos without a timing row |
| `browser_bench_repeatability` | ≤ 10% | — | target | p50 spread across 3 runs on an idle machine |

## Scenarios to Demonstrate

- Status page with per-demo step, encode and frame times
- A deliberately slowed engine tripping its ratio budget
- SIMD vs scalar columns per demo