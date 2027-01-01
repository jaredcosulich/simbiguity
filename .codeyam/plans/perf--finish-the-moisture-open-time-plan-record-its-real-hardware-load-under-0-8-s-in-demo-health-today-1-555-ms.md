---
title: "perf -- Finish the moisture open-time plan: record its real hardware load under 0.8 s in demo-health (today 1,555 ms) instead of a hard-coded 328"
mode: backend
createdAt: "2027-01-01T21:52:20Z"
prefix: "perf"
source: manual
dependsOn: ["perf--finish-the-polar-aurora-open-time-plan-record-its-real-hardware-load-under-0-7-s-in-demo-health-today-1-410-ms"]
---

## Summary

`403177888` ("partial: Cut moisture demo boot time with scoped GPU prewarm, parallel load, and bit-identical first picture", 1 of 3 required items short) did the boot work of `.codeyam/plans/completed/perf--the-moisture-demo-opens-in-under-0-8-s-instead-of-1-555-s-by-cutting-its-measured-top-boot-phase-with-the-same.md`. On Playwright SwiftShader (1440×900, DPR 2), the WebGL2 boot total fell from 2,003.10 ms to 232.25 ms and the ready mark from 2,099.85 ms to 327.92 ms. The WebGPU executor fell from 166.17 ms to 40.72–55.05 ms. The first picture stayed bit-identical on all four scenes.

Step **3. Record** was not done. That step re-runs the demo-health load pass and records the new `moisture` `loadMs`. The scope line reads MISSING, `[env-limited]`: the container had only a SwiftShader software adapter, and `scripts/browser-bench/demo-health.js` refuses to overwrite the hardware baseline from one. So `site/status/demo-health.json` (adapter `Apple Metal (reference Mac)`) still records moisture at **`loadMs: 1555`**.

The `moisture_load_ms` test in `site/integration/demo-health.test.js` does not read a measurement. It times a Node-only `loadMoisture` scene and frame, then passes a hard-coded `loadMs: 328` to `normalizeDemoEntry`. The review rated it "partly" for exactly that.

This plan finishes the original target, unchanged: **the moisture demo's recorded hardware `loadMs` ≤ 800 ms**, measured by the real demo-health sweep on the reference Apple Metal Mac and committed to `site/status/demo-health.json`.

## Investigation

- **This plan needs a hardware GPU host.** It runs only where `detectGpuAdapter` (`scripts/browser-bench/demo-health-probe.js`) reports a hardware adapter. On a software adapter it stops with a `BLOCKED` line that names the missing hardware, and it never records a SwiftShader number.
- **The recovery command in the commit is wrong twice.** The commit says to run `node scripts/browser-bench/demo-health.js --demos moisture`. But `parseDemoHealthArgs` has no `--demos` flag; the flag is `--demo`. Even `--demo moisture` would write a one-entry report over the 78-entry baseline, because `runDemoHealthSweep` writes only the filtered results to `--out`. The prerequisite plan (aurora record) adds `--merge`, which replaces only the named entries. This plan uses it and does not re-implement it.
- **If hardware is over 800 ms, keep cutting.** The SwiftShader ready mark is 327.92 ms, so real Metal hardware should come in well under 800 ms. If it does not, the boot-timer marks in `site/demos/moisture/startup.js` (wasm, executor, scene, uploads, encode, prewarm-wait, execute, firstDraw, ready) name the phase to cut. The native breakdown is `moisture_boot_phase_breakdown` in `crates/simbiguity-moisture-wasm/src/perf_tests.rs`.
- **Median of three**, the same method `xtask/src/perf_history_backfill.rs` uses, so one cold-cache outlier does not decide the verdict.

## Key Decisions

- **The target is unchanged: ≤ 800 ms of recorded hardware `loadMs`.** `DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.moisture` stays at 800 (`scripts/browser-bench/demo-health-entry.js`). `moisture_first_frame_matches_golden` and `moisture_ready_only_after_first_draw` keep pinning 0. The orbit interaction p95 must not regress past today's 23 ms.
- **Test the recorded number.** A new check reads the committed `site/status/demo-health.json`. The hard-coded `loadMs: 328` input in `moisture_load_ms` goes away, so that test only checks what it really can: the executor options and the Node WASM boot.

## Implementation

### 1. Measure on hardware, and cut further if needed

Run `node scripts/browser-bench/demo-health.js --demo moisture --merge` three times on the reference Mac and take the median. If it is over 800 ms, cut the top measured browser phase bit-identically in `site/demos/moisture/startup.js` / `controller.js` / `demo.js` and measure again.

### 2. Record and pin

**Files**: `site/status/demo-health.json`, `site/integration/demo-health.test.js`

Commit the merged report. Add `moisture_recorded_hardware_load_ms`, which reads the committed file and asserts `adapter.software === false`, `ready === true` and `loadMs ≤ 800` for `moisture`. Drop the hard-coded `loadMs: 328` from `moisture_load_ms`.

## Reused existing code

- `runDemoHealthSweep`, `parseDemoHealthArgs`, and the `--merge` mode from the prerequisite plan (`scripts/browser-bench/demo-health.js`)
- `DEMO_HEALTH_THRESHOLDS` (`scripts/browser-bench/demo-health-entry.js`)
- `createBootTimer` (`site/js/boot-timer.js`), `runDeferredPrewarm` (`site/js/deferred-prewarm.js`)
- `moisture_boot_phase_breakdown` (`crates/simbiguity-moisture-wasm/src/perf_tests.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `moisture_recorded_hardware_load_ms` | ≤ 800 | — | required | `moisture` `loadMs` in the committed `site/status/demo-health.json`, hardware adapter, median of 3 (today 1,555) |
| `moisture_first_frame_matches_golden` | 0 | 0 differing words | target | must stay 0 across the four scenes |
| `moisture_interaction_p95_ms` | ≤ 23 | — | advisory | recorded orbit p95 must not regress |

## Scenarios to Demonstrate

- Opening the moisture demo cold on the reference Mac: the tea stain spreading in cotton, identical to today, with the status page showing its load under 0.8 s