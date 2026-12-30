---
title: "Partial local browser-bench output breaks full-catalog coverage tests"
mode: backend
createdAt: "2026-12-30T17:15:01Z"
source: proposed-plan
---

## Root cause
`scripts/browser-bench/args.js` defaults `--out` to `site/status/bench.json` even when `--demo` selects a subset of demos, so a single-demo local benchmark merges partial `browser-demo` rows into the gitignored `site/status/bench.json`. Both `browser_bench_covers_every_demo` tests treat any non-empty `browser-demo` list in `site/status/bench.json` as a full-catalog run and assert that every demo in `site/demos/manifest.json` has both scalar and SIMD rows.

## Evidence
fnd-e1d641b48cbc; `scripts/browser-bench/args.js:6` defaults `out` to `site/status/bench.json` and `scripts/browser-bench-runner.js:280` merges partial rows into it; `site/integration/browser-bench.test.js:173` and `xtask/src/browser_bench_tests.rs:206` fail on every missing demo whenever `site/status/bench.json` exists with partial `browser-demo` rows.

## Smallest fix
Update `scripts/browser-bench/args.js` and `scripts/browser-bench-runner.js` so partial `--demo` runs do not write incomplete snapshots to the default `site/status/bench.json` (or mark them as partial), and update `site/integration/browser-bench.test.js` and `xtask/src/browser_bench_tests.rs` so partial local outputs do not trip full-catalog coverage checks.

## Cost of leaving it
Any session or developer that benchmarks a single demo locally leaves `site/status/bench.json` in a state that blocks `browser-bench` and `xtask` test runs across unrelated work until the local rows are manually removed.