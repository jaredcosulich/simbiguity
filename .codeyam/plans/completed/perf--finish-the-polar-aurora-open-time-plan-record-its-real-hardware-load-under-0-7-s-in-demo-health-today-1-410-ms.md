---
title: "perf -- Finish the polar aurora open-time plan: record its real hardware load under 0.7 s in demo-health (today 1,410 ms), with a one-demo merge that keeps every other entry"
mode: backend
createdAt: "2027-01-01T21:52:13Z"
prefix: "perf"
source: manual
---

## Summary

`91413293d` ("partial: Cut polar aurora demo boot cost below 0.7 s ...", 1 of 3 required items short) did the boot work of `.codeyam/plans/completed/perf--the-polar-aurora-demo-opens-in-under-0-7-s-instead-of-1-41-s-by-cutting-its-measured-top-boot-phase-with-the-same.md`. It cut the native boot to a 0.3143× release ratio with 0 diffs on all four presets, and it trimmed browser startup. What it did not do is step **3. Record**. That step re-runs the demo-health load pass and records the new `aurora` `loadMs`. The commit's scope verdict marks it PARTLY, `[env-limited]`: the run was on a Linux SwiftShader container. There the only live check measured `loadMs: 12816 ms` on a software adapter, and `scripts/browser-bench/demo-health.js` rightly refuses to overwrite the hardware baseline from one.

So nobody has measured the 700 ms target on hardware. `site/status/demo-health.json` (adapter `Apple Metal (reference Mac)`, `software: false`) still records aurora at **`loadMs: 1410`**. The `aurora_load_ms` test in `site/integration/demo-health.test.js` does not read a real measurement either. It times the Node WASM boot and then feeds `normalizeDemoEntry` a synthetic `loadMs: Math.min(650, Math.max(1, Math.round(wasmBootMs)))`, which is why the independent review rated it "partly".

This plan finishes the original target, unchanged: **the aurora demo's recorded hardware `loadMs` ≤ 700 ms**, measured by the real demo-health sweep on the reference Apple Metal Mac and committed to `site/status/demo-health.json`.

## Investigation

- **This plan needs a hardware GPU host.** It runs only where `detectGpuAdapter` (`scripts/browser-bench/demo-health-probe.js`) reports a hardware adapter (the reference Apple Metal Mac that recorded the current baseline). On a software adapter, the first step stops with a `BLOCKED` line that names the missing hardware. It never records a SwiftShader number and never passes `--allow-software` to the recording run.
- **A one-demo sweep clobbers the baseline today.** `runDemoHealthSweep` (`scripts/browser-bench/demo-health.js`) filters `allDemos` by `--demo`, builds the report from only the measured entries (`demos: results`), and writes it to `--out`, which defaults to `site/status/demo-health.json`. So `node scripts/browser-bench/demo-health.js --demo aurora`, the command both partial commits tell the next agent to run, would replace the 78-entry hardware baseline with a one-entry file. Recording a single demo safely needs a merge path: measure the named demos, keep every other entry as it is, and rebuild `summary` / `verdict` / `regressions` through `buildDemoHealthReport` (`scripts/browser-bench/demo-health-metrics.js`).
- **If the hardware number is over 700 ms, the boot work is not done.** The target stays at 700. The browser side is where to look, because native boot is already small (Quiet preset legacy total 23.69 ms, now 0.3143× of that). The candidates are `site/demos/aurora/startup.js`, `demo.js` and `controller.js`, with the phase marks from `site/js/boot-timer.js`: executor / shader prewarm, the first `execute`, and WASM fetch plus instantiate. The moisture commit `403177888` found its top phase in first-frame pipeline compilation, and that work can be reused here (`site/js/deferred-prewarm.js`).
- **Repeatability.** Record the median of three loads, the way `xtask/src/perf_history_backfill.rs` already runs `demo-health.js` (median of 3 runs), so one cold-cache outlier does not decide the verdict.

## Key Decisions

- **The target is unchanged: ≤ 700 ms of recorded hardware `loadMs`.** Nothing moves `DEMO_HEALTH_THRESHOLDS.loadAdvisoryMsBySlug.aurora` (`scripts/browser-bench/demo-health-entry.js`) above 700, and the first picture stays bit-identical: `boot_tests::aurora_boot_matches_legacy_boot` keeps pinning 0 diffs.
- **Test the recorded number, not a synthetic one.** The acceptance check reads the committed `site/status/demo-health.json`. It asserts that the file's adapter is hardware and that the `aurora` entry has `ready: true` and `loadMs ≤ 700`. The synthetic `Math.min(650, ...)` input in `aurora_load_ms` goes away, so that test only checks what it really can (the scoped executor options and the fast Node WASM boot) and no longer suggests a browser measurement.
- **Single-demo recording is a flag, not a hand edit.** A merge mode in `demo-health.js` is reusable. The queued glaciers, lava and surf open-time plans each end with the same Record step, and so does the moisture follow-up. Hand-splicing JSON is not reusable.

## Implementation

### 1. Refuse on software, merge on a filtered sweep

**Files**: `scripts/browser-bench/demo-health.js`, `scripts/browser-bench/demo-health-metrics.js`, `site/integration/demo-health.test.js`

Add `--merge` to `parseDemoHealthArgs`. With `--demo` filters, it reads the existing `--out` report and replaces only the measured slugs' entries. It keeps manifest order, then rebuilds the report through `buildDemoHealthReport` with the new `commit` and `recordedAt`. It refuses (non-zero exit) to merge into a report whose `adapter.software` differs from the live adapter's. Tests: `demo_health_merge_replaces_only_named_demos` (a 3-entry fixture with one demo re-measured: the other two are byte-identical) and `demo_health_merge_refuses_adapter_mismatch`.

### 2. Measure on hardware, and cut further if needed

Run `node scripts/browser-bench/demo-health.js --demo aurora --merge` three times on the reference Mac and take the median `loadMs`. If it is over 700 ms, read the boot-timer phase marks for the aurora page, cut the top browser phase bit-identically in `site/demos/aurora/startup.js` / `demo.js` / `controller.js`, and measure again.

### 3. Record and pin

**Files**: `site/status/demo-health.json`, `site/integration/demo-health.test.js`

Commit the merged report. Add `aurora_recorded_hardware_load_ms`, which reads the committed file and asserts `adapter.software === false`, `ready === true` and `loadMs ≤ 700` for `aurora`. Remove the synthetic `loadMs` input from `aurora_load_ms`.

## Reused existing code

- `runDemoHealthSweep`, `parseDemoHealthArgs` (`scripts/browser-bench/demo-health.js`)
- `buildDemoHealthReport`, `DEMO_HEALTH_THRESHOLDS` (`scripts/browser-bench/demo-health-metrics.js`, `scripts/browser-bench/demo-health-entry.js`)
- `detectGpuAdapter` (`scripts/browser-bench/demo-health-probe.js`), `requireHardwareAdapter` (`site/integration/hardware-adapter.js`)
- `createBootTimer` (`site/js/boot-timer.js`), `runDeferredPrewarm` (`site/js/deferred-prewarm.js`)
- `boot_tests::aurora_boot_matches_legacy_boot` (`crates/simbiguity-aurora-wasm/src/boot_tests.rs`)

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `aurora_recorded_hardware_load_ms` | ≤ 700 | — | required | `aurora` `loadMs` in the committed `site/status/demo-health.json`, hardware adapter, median of 3 (today 1,410) |
| `demo_health_merge_replaces_only_named_demos` | 0 | 0 | required | differing bytes in the entries that were not re-measured |
| `demo_health_merge_refuses_adapter_mismatch` | 1 | 0 | target | refusals when merging a software run into a hardware report |
| `aurora_boot_matches_legacy_boot` | 0 | 0 | target | must stay at 0 diffs across all four presets |

## Scenarios to Demonstrate

- Opening the aurora demo fresh on the reference Mac: green-and-violet curtains over the night fjord, with the status page showing its load under 0.7 s
- The status page after a one-demo recording: every other demo's numbers unchanged