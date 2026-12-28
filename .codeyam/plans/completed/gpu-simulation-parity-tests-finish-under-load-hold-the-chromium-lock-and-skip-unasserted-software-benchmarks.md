---
title: "GPU simulation parity tests finish under load: hold the Chromium lock and skip unasserted software benchmarks"
mode: backend
createdAt: "2026-12-27T18:43:53Z"
source: manual
---

## Summary

The GPU simulation parity suite (`site/integration/gpu-sim-parity.test.js`) timed out after eight minutes whenever other browser or build work shared the machine. When run alone it passed in 256–371 s. The 2026-12-25 fast-sim-9 merge (66f76f22) raised the test's own timeout to 960 s (with a 1,080 s `before` hook), so a contended run now waits up to 18 minutes before failing. It does not finish any sooner. The underlying causes are unchanged. The whole suite is one ~6-minute `page.evaluate` that holds only a *shared* Chromium lock, so timing-heavy Chromium suites from other runners are not kept off it. On a software adapter it also spends much of that time on two benchmarks (ocean 1024² and smoke 128×213×128) whose timings no software run asserts. This plan makes the suite finish well inside its budget under load. On a software adapter it skips the benchmark work it never checks, and the three benchmark tests report *skipped* rather than passing. It holds an exclusive Chromium lock for the Dawn run. And a timeout now names the stage it stopped in. The CLI's 480 s default is brought into line.

## Investigation

- **The pending proposal** `software-webgpu-compute-parity-suite-times-out-under-concurrent-test-runner-load` (evidence fnd-f4350cb1ef05, fnd-90aa97b805c1, proposed 2026-12-23). Two sessions hit `480000ms` `page.evaluate` timeouts at `site/integration/gpu-sim-parity.test.js:125` while `node-browser` ran beside other runners. Both passed in about 256–371 s with `--max-concurrent-runners 1`. The proposal is still `pending`.
- **What changed since.** `git log -S"960_000"` on the test file points to 66f76f22 (2026-12-25). The `before` hook now passes `timeoutMs: 960_000` and runs under `{ timeout: 1_080_000 }`. `scripts/gpu-sim-parity/runner.js:50` still defaults `timeoutMs = 480_000`, and that default is what `node scripts/gpu-sim-parity/runner.js` and `cargo run -p xtask -- gpu-sim-parity` (`xtask/src/gpu_sim_parity.rs:330`) use. So the timeout was raised only for the test, and the run under contention got no faster.
- **One monolithic browser call.** `runGpuSimParityInBrowser` sends one page function through `runInWebGPUBrowser`. That function calls `runAllGpuSimChecks` (`scripts/gpu-sim-parity/browser-checks.js:252`), which runs ocean, shallow-water, reaction-diffusion, wildfire and caustics parity, then `benchOcean1024` when `includeBench1024` is set, then `runSmoke3dChecks` (`scripts/gpu-sim-parity/smoke3d-check.js`) with its 128-wide bench. A timeout reports only `page.evaluate` and the deadline, never which stage was running.
- **The benchmarks are unasserted on software.** In the test file, `gpu_ocean_1024_step_cost` asserts `gpuTimestampMs <= 1.0` only `if (!bench.software && ...)`. `gpu_smoke3d_128_step_ms` asserts `<= 6.0` and `fluids_gpu_frame_ms_p95` asserts `<= 16.7` under the same kind of guard. On SwiftShader all three pass after checking only that a wall time is finite and positive. The bench code already shrinks itself on software (`benchOcean1024` uses 2 iterations instead of 8, and the smoke divergence pass uses 4 steps instead of 300), but it still builds and runs the 1024² ocean and the 128×213×128 smoke volume on the CPU rasteriser.
- **Locking.** `scripts/webgpu-prototype/webgpu-harness.js` wraps every run in `withChromiumLock("shared", …)`. `scripts/browser-bench/chromium-lock.js` documents the convention: parity suites take `shared`, and timing-sensitive runs take `exclusive`. `site/integration/webgpu-photo-parity.test.js`, `photo-mode.test.js` and `browser-bench.test.js` already take `exclusive`. A shared holder still runs beside other shared holders from other runners (on a fleet VM, a refresh runs several runners at once). Cargo builds are not covered by the lock at all. That includes this suite's own `cargo run -p xtask -- gpu-sim-parity --export-only` in the `before` hook.
- **CI shape.** In CI the suite is in browser shard 4 (`scripts/check-all.sh` `BROWSER_TESTS`), run under `node --test --test-concurrency=1`, so CI contention is mostly one slow runner. The eight-minute failures came from local and fleet refreshes with several runners. The `node-browser` runner in `.codeyam/editor.json` has no `timingSensitive` flag.
- **Overlap with queued and completed plans.** `timing-ratio-tests-run-serially-in-the-realtime-budget-runner-not-in-the-default-cargo-run` sets `timingSensitive: true` on "the runner that executes `site/integration/browser-bench.test.js`", which is `node-browser`. That flag would make the whole runner run last and alone, which helps this suite too. This plan does not depend on it and does not touch `.codeyam/editor.json`. It makes the suite itself fast and diagnosable, so it holds even when runner scheduling does not. `gpu-budget-tests-skip-on-a-software-adapter-instead-of-passing-unchecked` (completed) added `requireHardwareAdapter` and a guard scanner that matches only `isFallbackAdapter`, so it did not touch these three `.software` guards.

## Key Decisions

- **Skip, don't shrink, the software benchmarks.** When the adapter is software, `runAllGpuSimChecks` does not run `benchOcean1024` or the 128-wide smoke bench. The parity checks, which are what the suite exists for, run in full. The three bench tests call `requireHardwareAdapter(t, dawnResult.value.software)` and report *skipped*, so their hardware budgets never pass unchecked. Everything else in the smoke checks (laminar parity, bit-identical replay, closed-box conservation, plume rise at 64) is kept. Only the step cost of the 128-wide run is dropped. The 128-wide divergence-after-projection check runs on software, as it does today, unless the build measures it as the dominant cost. In that case it moves to the smaller grid, and the journal records the before and after times.
- **Exclusive lock for the Dawn run.** Wrap the browser part of the `before` hook in `withChromiumLock("exclusive", …)`, the same way `webgpu-photo-parity.test.js` does, so it never shares CPU with another SwiftShader suite from a sibling runner. Run the fixture export (`cargo run … --export-only`) before taking the lock, so the lock is held only while Chromium runs. Do not put the harness's own `shared` acquisition inside the exclusive scope if that would deadlock. Check this against `withChromiumLock`'s re-entrancy (`lockContext` in `chromium-lock.js`) at build time.
- **A timeout names its stage.** Split the single page function into per-stage evaluations (ocean, shallow-water, reaction-diffusion, wildfire, caustics, smoke, and the hardware-only benches) that share one page and device. Each stage gets its own deadline, and an expired deadline throws `gpu-sim-parity stage <name> exceeded <ms> ms`. The suite total is the sum of the stage budgets.
- **Budgets come from measurement.** At build time, time each stage alone and under a parallel `refresh-tests` on this machine, and record both in the journal. Set each stage's deadline to about 2× its contended time, and the hook timeout to the sum plus the fixture export. If the software total under load is at or below 240 s, the 960 s and 1,080 s values in the test come down to match. The CLI default in `runner.js` becomes the same total, so the test, the CLI and `xtask gpu-sim-parity` agree.
- **Out of scope:** the `node-browser` runner's `timingSensitive` flag (owned by the queued timing-ratio plan) and the hardware benchmark budgets themselves (1.0 / 6.0 / 16.7 ms stay unchanged).

## Implementation

### 1. Stage the browser checks and skip software benches

**File**: `scripts/gpu-sim-parity/browser-checks.js`

Export each parity check as its own stage function (the five grid checks already exist as separate functions inside `runAllGpuSimChecks`). Make `runAllGpuSimChecks` skip `benchOcean1024` and pass `includeBench: false` to the smoke checks when `software` is true. Record `benchSkipped: "software adapter"` on the result.

**File**: `scripts/gpu-sim-parity/smoke3d-check.js`

Honour `includeBench: false` by skipping the timed 128-wide step loop. Return `smoke3d128: null` in that case.

### 2. Per-stage deadlines in the runner

**File**: `scripts/gpu-sim-parity/runner.js`

Run the stages in sequence on one page and device, each with its own deadline, and throw an error that names the stage on expiry. Replace the `timeoutMs = 480_000` default with the measured suite total (Key Decisions), and use it for the CLI path that `xtask/src/gpu_sim_parity.rs` spawns.

### 3. Exclusive lock and skip-not-pass in the test

**File**: `site/integration/gpu-sim-parity.test.js`

In the `before` hook, run the fixture export first, then call `runGpuSimParityInBrowser` inside `withChromiumLock("exclusive", …)`. Set the hook timeout from the measured total. In `gpu_ocean_1024_step_cost`, `gpu_smoke3d_128_step_ms` and `fluids_gpu_frame_ms_p95`, call `requireHardwareAdapter` before reading the bench, and drop the inner `if (!bench.software …)` guard. Update each test's `//` description comment so it says the test skips on software.

### 4. Pin the staging and skip behaviour without a browser

**File**: `site/integration/gpu-sim-parity.test.js`

In the `gpu-sim-parity harness helpers` describe block, add fast tests:
- `runAllGpuSimChecks` with a stub `mod`/`host` and `software: true` never calls the bench functions.
- A stage that never resolves is reported by name when its deadline expires (use a stub stage and a deadline of a few ms).

## Reused existing code

- `withChromiumLock` in `scripts/browser-bench/chromium-lock.js` (the `exclusive` mode, as used in `site/integration/webgpu-photo-parity.test.js`)
- `requireHardwareAdapter` in `site/integration/hardware-adapter.js`
- `runInWebGPUBrowser` and `evaluateWebGpuWithPlaywright` in `scripts/webgpu-prototype/webgpu-harness.js`
- `runAllGpuSimChecks` and `benchOcean1024` in `scripts/gpu-sim-parity/browser-checks.js`
- `buildGpuSimServerOptions` and `runGpuSimParityInBrowser` in `scripts/gpu-sim-parity/runner.js`
- Nothing in the repo already gives per-stage deadlines inside a WebGPU harness run (surveyed `scripts/webgpu-prototype/`, `scripts/shader-parity/` and `scripts/gpu-sim-parity/`: each uses one deadline for the whole call).

## Reproduction Test

Contention-dependent timeout: no deterministic red-first repro of the eight-minute failure can be written. The two pieces that can be pinned without a browser are the software bench skip and the stage naming on expiry (step 4). Contention behaviour is shown by the measured runs recorded in the journal.

## Acceptance Values

| Test | Expected | Tolerance | Level | Note |
|---|---|---|---|---|
| `gpu_smoke3d_128_step_ms` | 0 | — | required | software runs that report pass instead of skip |

## Scenarios to Demonstrate

- On SwiftShader, the suite's three bench tests show as skipped, and the parity tests pass.
- With a parallel `refresh-tests` running other runners, the suite finishes, and its stage timings are printed. The goal is the whole Dawn `before` hook in 240 s or less on SwiftShader under that load. Before this change it took 256–371 s alone and more than 480 s under load.
- A stage forced to hang (local only) fails with `gpu-sim-parity stage smoke exceeded … ms` well before the old 16-minute deadline.
- On a hardware adapter, the benches run, and the existing 1.0 / 6.0 / 16.7 ms budgets are asserted.